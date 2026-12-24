//! Local grant administration. Public requests only read an atomic snapshot.
//! Names are for operators. A new grant under an old name gets a fresh secret.
use crate::{
    config::{Config, address_parts, valid_id},
    store::write_snapshot,
    workspaces::Projects,
};
use anyhow::{Context, Result, bail, ensure};
use clap::{Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashSet},
    fs,
    io::ErrorKind,
    path::Path,
};
use uuid::Uuid;

pub(crate) mod plugin_data;

const FILE: &str = "integrations.json";
const PREFIX: &str = "orbint_";

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Issue a token once as JSON. Save the output in a private file.
    Grant {
        /// Unique local integration name.
        name: String,
        /// thread:HOST/ID, session:HOST/ID, workspace:NAME, host:HOST, orb or daemon (plugin data only).
        #[arg(long)]
        scope: String,
        /// Observer and reader include events. Reader adds history. Editor adds composition and submission.
        #[arg(long, value_enum, default_value_t = Preset::Observer)]
        preset: Preset,
        /// Repeat to select operations for a custom grant. Discovery is implicit.
        #[arg(long, value_enum)]
        allow: Vec<Operation>,
        #[command(flatten)]
        plugin: plugin_data::Options,
    },
    /// Show grant metadata without any credentials.
    List,
    /// Invalidate a named grant for subsequent requests.
    Revoke { name: String },
    /// Remove write access from a plugin grant, retaining its read access.
    ReadOnly { name: String },
}

#[derive(Clone, Copy, PartialEq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Preset {
    Observer,
    Reader,
    Editor,
    Orchestrator,
    Custom,
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, ValueEnum, Serialize, Deserialize)]
pub(crate) enum Operation {
    #[value(name = "capabilities.read")]
    #[serde(rename = "capabilities.read")]
    Discovery,
    #[value(name = "threads.list")]
    #[serde(rename = "threads.list")]
    Threads,
    #[value(name = "conversations.read")]
    #[serde(rename = "conversations.read")]
    Conversation,
    #[value(name = "prompts.compose")]
    #[serde(rename = "prompts.compose")]
    Compose,
    #[value(name = "prompts.submit")]
    #[serde(rename = "prompts.submit")]
    Submit,
    #[value(name = "events.subscribe")]
    #[serde(rename = "events.subscribe")]
    Events,
    #[value(name = "routes.read")]
    #[serde(rename = "routes.read")]
    Routes,
    #[value(name = "queue.manage")]
    #[serde(rename = "queue.manage")]
    Queue,
    #[value(name = "bindings.resolve")]
    #[serde(rename = "bindings.resolve")]
    Bindings,
    #[value(name = "plugin-data.read")]
    #[serde(rename = "plugin-data.read")]
    PluginRead,
    #[value(name = "plugin-data.write")]
    #[serde(rename = "plugin-data.write")]
    PluginWrite,
}

impl Operation {
    pub(crate) fn plugin_data(&self) -> bool {
        matches!(self, Self::PluginRead | Self::PluginWrite)
    }
}

fn preset_operations(preset: Preset) -> BTreeSet<Operation> {
    let mut operations = BTreeSet::from([Operation::Discovery, Operation::Threads]);
    match preset {
        Preset::Observer => {
            operations.insert(Operation::Events);
        }
        Preset::Reader => operations.extend([Operation::Conversation, Operation::Events]),
        Preset::Editor => operations.extend([Operation::Compose, Operation::Submit]),
        Preset::Orchestrator => {}
        Preset::Custom => unreachable!("custom grants specify operations individually"),
    }
    operations
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(crate) enum Scope {
    Daemon,
    Orb,
    Thread(String),
    Session(String),
    Host(String),
    Workspace(String),
}

impl TryFrom<String> for Scope {
    type Error = anyhow::Error;
    fn try_from(raw: String) -> Result<Self> {
        if raw == "daemon" {
            return Ok(Self::Daemon);
        }
        if raw == "orb" {
            return Ok(Self::Orb);
        }
        let (kind, target) = raw
            .split_once(':')
            .context("expected a scope such as workspace:Release")?;
        match kind {
            "thread" | "session" => {
                address_parts(target)?;
                Ok(if kind == "thread" {
                    Self::Thread(target.into())
                } else {
                    Self::Session(target.into())
                })
            }
            "host" if valid_id(target) => Ok(Self::Host(target.into())),
            "workspace"
                if !target.trim().is_empty()
                    && !target.chars().any(char::is_control)
                    && !matches!(target, "All sessions" | "Unassigned") =>
            {
                Ok(Self::Workspace(target.into()))
            }
            _ => {
                bail!("expected thread:HOST/ID, session:HOST/ID, workspace:NAME, host:HOST or orb")
            }
        }
    }
}

impl From<Scope> for String {
    fn from(scope: Scope) -> Self {
        match scope {
            Scope::Daemon => "daemon".into(),
            Scope::Orb => "orb".into(),
            Scope::Thread(target) => format!("thread:{target}"),
            Scope::Session(target) => format!("session:{target}"),
            Scope::Host(target) => format!("host:{target}"),
            Scope::Workspace(target) => format!("workspace:{target}"),
        }
    }
}

impl Scope {
    /// Resolve membership once per request. A deleted workspace is an empty
    /// set, never an unrestricted view.
    pub(crate) fn filter(&self, config: &Config) -> Result<impl Fn(&str, &str, &str) -> bool + '_> {
        let sessions = match self {
            Self::Workspace(name) => Projects::load(config)?
                .granted_sessions(name)?
                .unwrap_or_default(),
            _ => BTreeSet::new(),
        };
        Ok(
            move |thread: &str, session: &str, execution_host: &str| match self {
                Self::Daemon => false,
                Self::Orb => true,
                Self::Thread(target) => target == thread,
                Self::Session(target) => target == session,
                Self::Host(target) => target == execution_host,
                Self::Workspace(_) => sessions.contains(session),
            },
        )
    }
}

// Store the actual operations, so extending a preset cannot upgrade old tokens.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Access {
    pub(crate) scope: Scope,
    pub(crate) operations: BTreeSet<Operation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) plugin_data: Option<plugin_data::Binding>,
}

impl Access {
    pub(crate) fn operator() -> Self {
        Self {
            scope: Scope::Orb,
            operations: Operation::value_variants()
                .iter()
                .copied()
                .filter(|op| !op.plugin_data())
                .collect(),
            plugin_data: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    preset: Preset,
    digest: String,
    access: Access,
}

impl Entry {
    fn metadata(&self) -> Value {
        let mut metadata = json!({
            "name": self.name, "preset": self.preset, "scope": self.access.scope,
            "operations": self.access.operations
        });
        if let Some(binding) = &self.access.plugin_data {
            metadata["plugin_data"] = json!(binding);
        }
        metadata
    }
}

fn hex_digest(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn is_token(token: &str) -> bool {
    token.strip_prefix(PREFIX).is_some_and(hex_digest)
}

/// Read a grant issued by an orb. Invalid files must not leak their contents
/// or paths through diagnostics on either a client or a relay.
pub(crate) fn read_token(path: &Path) -> Result<String> {
    #[derive(Deserialize)]
    struct Grant {
        token: String,
    }

    let bytes = fs::read(path).map_err(|_| anyhow::anyhow!("could not read integration grant"))?;
    let grant: Grant =
        serde_json::from_slice(&bytes).map_err(|_| anyhow::anyhow!("invalid integration grant"))?;
    ensure!(is_token(&grant.token), "invalid integration grant");
    Ok(grant.token)
}

pub(crate) fn digest(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

fn load(config: &Config) -> Result<Vec<Entry>> {
    let bytes = match fs::read(config.directory.join(FILE)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).context("reading integration grants"),
    };
    let entries: Vec<Entry> = serde_json::from_slice(&bytes)
        .map_err(|_| anyhow::anyhow!("invalid integration registry"))?;
    let mut names = HashSet::new();
    let mut digests = HashSet::new();
    for entry in &entries {
        ensure!(
            valid_id(&entry.name)
                && names.insert(&entry.name)
                && hex_digest(&entry.digest)
                && digests.insert(&entry.digest)
                && plugin_data::valid_access(&entry.access, entry.preset)
                && entry.access.operations.contains(&Operation::Discovery),
            "invalid integration registry"
        );
    }
    Ok(entries)
}

pub(crate) fn lookup(config: &Config, token: &str) -> Result<Option<Access>> {
    lookup_digest(config, &digest(token))
}

// A queued action retains only the original grant digest. It must still
// resolve to an active grant at delivery, even after reissuing a name.
pub(crate) fn lookup_digest(config: &Config, key: &str) -> Result<Option<Access>> {
    Ok(load(config)?
        .into_iter()
        .find(|e| e.digest == key)
        .map(|e| e.access))
}

pub(crate) fn run(config: &Config, command: Command) -> Result<()> {
    let output = apply(config, command)?;
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(())
}

pub(crate) fn apply(config: &Config, command: Command) -> Result<Value> {
    let lock = config.lock_navigation()?;
    let mut entries = load(config)?;
    let output = match command {
        Command::List => {
            let grants: Vec<_> = entries.iter().map(Entry::metadata).collect();
            return Ok(Value::Array(grants));
        }
        Command::Grant {
            name,
            scope,
            preset,
            allow,
            plugin,
        } => {
            ensure!(
                valid_id(&name),
                "expected an integration name using letters, digits, dot, underscore or hyphen"
            );
            ensure!(
                !entries.iter().any(|e| e.name == name),
                "integration already exists, revoke it before issuing a new credential"
            );
            let scope = Scope::try_from(scope)?;
            let operations = if preset == Preset::Custom {
                ensure!(!allow.is_empty(), "custom grants require --allow");
                let mut selected = BTreeSet::from([Operation::Discovery]);
                selected.extend(allow);
                selected
            } else {
                ensure!(allow.is_empty(), "--allow requires --preset custom");
                preset_operations(preset)
            };
            let plugin_data = plugin.issue(config, &lock, &scope, &operations)?;
            if plugin_data.is_none()
                && let Scope::Workspace(workspace) = &scope
            {
                ensure!(
                    Projects::load(config)?
                        .granted_sessions(workspace)?
                        .is_some(),
                    "unknown workspace"
                );
            }
            let token = format!(
                "{PREFIX}{}{}",
                Uuid::new_v4().simple(),
                Uuid::new_v4().simple()
            );
            let entry = Entry {
                name,
                preset,
                digest: digest(&token),
                access: Access {
                    scope,
                    operations,
                    plugin_data,
                },
            };
            let mut result = entry.metadata();
            result["token"] = Value::String(token);
            entries.push(entry);
            result
        }
        Command::Revoke { name } => {
            let index = entries
                .iter()
                .position(|e| e.name == name)
                .context("unknown integration")?;
            entries.remove(index);
            json!({"revoked":name})
        }
        Command::ReadOnly { name } => {
            let entry = entries
                .iter_mut()
                .find(|e| e.name == name)
                .context("unknown integration")?;
            ensure!(
                entry.access.plugin_data.is_some(),
                "expected a plugin data grant"
            );
            entry.access.operations.remove(&Operation::PluginWrite);
            entry.metadata()
        }
    };
    write_snapshot(&config.directory.join(FILE), &lock, &entries)?;
    Ok(output)
}
