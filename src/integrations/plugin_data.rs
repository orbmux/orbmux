//! A plugin grant names one immutable storage destination. The authority
//! retains namespace ownership independently of revocable bearer tokens.
use super::{Access, Config, Operation, Preset, Scope, valid_id};
use crate::{model::now, plugins::config::git_source, store::write_snapshot, workspaces};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::{BufReader, ErrorKind},
    os::unix::fs::OpenOptionsExt,
};
use uuid::Uuid;

const AUTHORITY: &str = "plugin-authority.json";
const DAY: u64 = 86_400;
const YEAR: u64 = 365 * DAY;

#[derive(Default, clap::Args)]
pub(crate) struct Options {
    /// Plugin data only. Reviewed local:UUID, personal:UUID or git:URL source.
    #[arg(long)]
    pub(crate) source: Option<String>,
    /// Plugin data only. Storage namespace on this daemon or workspace.
    #[arg(long)]
    pub(crate) namespace: Option<String>,
    /// Also allow this source to use an existing source's namespace.
    #[arg(long)]
    pub(crate) share: bool,
    /// Plugin grant lifetime in seconds (default 86400, maximum 31536000).
    #[arg(long)]
    pub(crate) ttl: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Binding {
    pub daemon_id: Uuid,
    pub scope: String,
    pub workspace_id: Option<Uuid>,
    pub source: String,
    pub namespace: String,
    pub epoch: Uuid,
    pub expires_at: u64,
}

fn valid_source(source: &str) -> bool {
    match source.split_once(':') {
        Some(("local" | "personal", value)) => {
            Uuid::parse_str(value).is_ok_and(|id| !id.is_nil() && id.to_string() == value)
        }
        Some(("git", url)) => git_source(url).is_ok_and(|canonical| canonical == url),
        _ => false,
    }
}

pub(crate) fn plugin_only(operations: &BTreeSet<Operation>) -> bool {
    operations.contains(&Operation::Discovery)
        && operations.contains(&Operation::PluginRead)
        && operations
            .iter()
            .all(|op| *op == Operation::Discovery || op.plugin_data())
}

// Expired credentials must stay listable and revocable. Check expiration
// separately when accessing a destination.
pub(super) fn valid_access(access: &Access, preset: Preset) -> bool {
    match &access.plugin_data {
        None => {
            !matches!(access.scope, Scope::Daemon)
                && !access.operations.iter().any(Operation::plugin_data)
        }
        Some(binding) => {
            preset == Preset::Custom
                && plugin_only(&access.operations)
                && String::from(access.scope.clone()) == binding.scope
                && binding.well_formed()
        }
    }
}

impl Binding {
    fn well_formed(&self) -> bool {
        !self.daemon_id.is_nil()
            && !self.epoch.is_nil()
            && valid_id(&self.namespace)
            && valid_source(&self.source)
            && self.scope.len() <= 266
            && match (Scope::try_from(self.scope.clone()), self.workspace_id) {
                (Ok(Scope::Daemon), None) => true,
                (Ok(Scope::Workspace(_)), Some(id)) => !id.is_nil(),
                _ => false,
            }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(self.well_formed(), "Invalid plugin storage destination");
        ensure!(now() < self.expires_at, "Plugin data grant expired");
        Ok(())
    }

    pub(crate) fn current(&self, config: &Config) -> Result<()> {
        self.validate()?;
        let authority = Authority::load(config)?.context("Plugin authority unavailable")?;
        ensure!(
            authority.daemon_id == self.daemon_id && authority.members.contains(&self.member()),
            "Plugin destination changed"
        );
        if let Some(name) = self.scope.strip_prefix("workspace:") {
            ensure!(
                Some(workspaces::current_workspace_id(config, name)?) == self.workspace_id,
                "Workspace changed"
            );
        }
        Ok(())
    }

    fn member(&self) -> Member {
        Member {
            scope: self.scope.clone(),
            workspace_id: self.workspace_id,
            namespace: self.namespace.clone(),
            source: self.source.clone(),
        }
    }

    // Only the daemon and scope identities plus the explicitly reviewed
    // namespace select the data. A token rotation keeps access to that store.
    pub(crate) fn directory(&self, config: &Config) -> std::path::PathBuf {
        let target = format!(
            "{}\0{}\0{}\0{}",
            self.daemon_id,
            self.scope,
            self.workspace_id.unwrap_or_default(),
            self.namespace
        );
        config
            .directory
            .join("shared-plugin-data")
            .join(super::digest(&target))
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
struct Member {
    scope: String,
    workspace_id: Option<Uuid>,
    namespace: String,
    source: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Authority {
    daemon_id: Uuid,
    members: BTreeSet<Member>,
}

impl Authority {
    fn load(config: &Config) -> Result<Option<Self>> {
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(config.directory.join(AUTHORITY))
        {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context("Reading plugin authority"),
        };
        ensure!(file.metadata()?.is_file(), "Invalid plugin authority");
        let authority: Self = serde_json::from_reader(BufReader::new(file))
            .map_err(|_| anyhow::anyhow!("Invalid plugin authority"))?;
        ensure!(!authority.daemon_id.is_nil(), "Invalid plugin authority");
        Ok(Some(authority))
    }
}

impl Options {
    pub(super) fn issue(
        self,
        config: &Config,
        lock: &File,
        scope: &Scope,
        operations: &BTreeSet<Operation>,
    ) -> Result<Option<Binding>> {
        if !operations.iter().any(Operation::plugin_data) {
            ensure!(
                !matches!(scope, Scope::Daemon)
                    && self.source.is_none()
                    && self.namespace.is_none()
                    && self.ttl.is_none()
                    && !self.share,
                "Use --preset custom --allow plugin-data.read for plugin storage"
            );
            return Ok(None);
        }
        ensure!(
            plugin_only(operations),
            "Use a separate plugin-data.read grant, optionally with plugin-data.write"
        );
        let source = self.source.context("Specify --source for plugin storage")?;
        ensure!(
            valid_source(&source),
            "Expected local:UUID, personal:UUID or git:URL from the client"
        );
        let namespace = self
            .namespace
            .context("Specify --namespace for plugin storage")?;
        ensure!(
            valid_id(&namespace),
            "Expected a namespace of 1–100 letters, digits, dot, underscore or hyphen"
        );
        let ttl = self.ttl.unwrap_or(DAY);
        ensure!(
            (1..=YEAR).contains(&ttl),
            "Use a plugin grant lifetime of 1–31536000 seconds"
        );
        let mut authority = Authority::load(config)?.unwrap_or_else(|| Authority {
            daemon_id: Uuid::new_v4(),
            members: BTreeSet::new(),
        });
        let workspace_id = match scope {
            Scope::Daemon => None,
            Scope::Workspace(name) if name.len() <= 256 => {
                Some(workspaces::workspace_id_locked(config, name, lock)?)
            }
            _ => anyhow::bail!(
                "Choose daemon or workspace:NAME (up to 256 bytes) for plugin storage"
            ),
        };
        let binding = Binding {
            daemon_id: authority.daemon_id,
            scope: scope.clone().into(),
            workspace_id,
            source,
            namespace,
            epoch: Uuid::new_v4(),
            expires_at: now() + ttl,
        };
        let target = binding.member();
        if !authority.members.contains(&target) {
            ensure!(
                self.share
                    || !authority.members.iter().any(|m| m.scope == target.scope
                        && m.workspace_id == target.workspace_id
                        && m.namespace == target.namespace),
                "Another source owns this namespace. Review the shared data and pass --share to grant access or choose a separate namespace"
            );
            authority.members.insert(target);
            write_snapshot(&config.directory.join(AUTHORITY), lock, &authority)?;
        }
        Ok(Some(binding))
    }
}
