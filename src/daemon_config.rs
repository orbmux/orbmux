//! Only orbmuxd evaluates this profile. Configuration modules share a bounded
//! declaration VM. Scheduling plugins run in separate VMs without require.
use crate::{
    config::{self, Config},
    model::{Control, Provider},
};
use anyhow::{Context, Result, ensure};
use mlua::{Function, Lua, LuaSerdeExt, Table, Value};
use orbmux_protocol::{git_source::valid_component, lua, protocol::Connection};
use serde::Deserialize;
use std::{
    cell::RefCell,
    collections::HashSet,
    fs::{self, OpenOptions},
    io::{Read, Write},
    net::SocketAddr,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub fn default_path() -> Result<PathBuf> {
    Ok(config::root()?.join("orbmuxd/init.lua"))
}

fn write_private(path: &Path, content: &[u8]) -> Result<()> {
    let dir = path.parent().context("missing parent directory")?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("creating {} (will not overwrite)", path.display()))?;
    file.write_all(content)?;
    file.sync_all()?;
    Ok(())
}

pub fn init(path: &Path, host: &str, listen: SocketAddr) -> Result<()> {
    ensure!(
        path.extension().is_some_and(|ext| ext == "lua"),
        "use a .lua file for daemon setup"
    );
    ensure!(config::valid_id(host), "invalid host name");
    ensure!(
        listen.ip().is_loopback() && listen.port() != 0,
        "use a fixed loopback listener"
    );
    let token = Uuid::new_v4();
    let source = format!(
        r#"-- Keep this file private. The terminal only needs an operator profile.
local daemon = require("orbmuxd")
local workspace = "$HOME"

daemon.setup({{
    thread = "{host}/main",
    listen = "{listen}",
    control_token = "{token}",
    workspace = workspace,
    provider = "codex",
    -- limits = require("policies.limits"),
    -- plugins = {{ "interactive" }},  -- lua/plugins/interactive.lua
}})
"#
    );
    write_private(path, source.as_bytes())?;
    println!("Created {}", path.display());
    Ok(())
}

pub fn export(config: Config, output: &Path, address: Option<SocketAddr>) -> Result<()> {
    let profile = Connection {
        address: address.unwrap_or(config.listen),
        thread: config.thread,
        control_token: config.control_token,
    };
    profile.validate()?;
    let mut data = serde_json::to_vec_pretty(&profile)?;
    data.push(b'\n');
    write_private(output, &data)?;
    println!("Wrote private operator profile {}", output.display());
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Limits {
    concurrent_agents: Option<std::num::NonZeroUsize>,
    max_turns: Option<std::num::NonZeroU32>,
    min_interval_seconds: Option<std::num::NonZeroU64>,
}

#[derive(Default)]
pub struct Policy {
    limits: Limits,
    plugins: Vec<Plugin>,
}

struct Plugin {
    path: PathBuf,
    source: Vec<u8>,
}

pub struct Candidate {
    pub thread: String,
    pub provider: Provider,
    pub manual: bool,
    pub priority: i64,
}

impl Plugin {
    fn load(&self, vm: &Lua) -> Result<Function> {
        let plugin: Table = lua::load(vm, &self.source, &self.path).eval()?;
        let priority: Function = plugin
            .get("priority")
            .context("expected a priority function")?;
        lua::check_budget(vm)?;
        Ok(priority)
    }

    fn scores(&self, ready: &[Candidate]) -> Result<Vec<i32>> {
        let vm = lua::restricted()?;
        let priority = self.load(&vm)?;
        let mut scores = Vec::with_capacity(ready.len());
        for row in ready {
            let event = vm.create_table()?;
            event.set("thread", row.thread.as_str())?;
            event.set("provider", vm.to_value(&row.provider)?)?;
            event.set("manual", row.manual)?;
            let score = priority.call::<Value>(event)?;
            let Value::Integer(score) = score else {
                anyhow::bail!("priority must return an integer")
            };
            scores.push(i32::try_from(score)?);
            lua::check_budget(&vm)?;
        }
        Ok(scores)
    }
}

impl Policy {
    pub fn check(&self, action: &Control) -> Result<()> {
        if let Control::Autopilot {
            turns,
            every_seconds,
            ..
        } = action
        {
            if let Some(max) = self.limits.max_turns {
                ensure!(
                    *turns <= max.get(),
                    "this host allows at most {max} turns per Autopilot goal"
                );
            }
            if let Some(min) = self.limits.min_interval_seconds {
                ensure!(
                    *every_seconds >= min.get(),
                    "this host requires at least {min} seconds between scheduled turns"
                );
            }
        }
        Ok(())
    }

    pub fn slots(&self, active: usize) -> usize {
        self.limits
            .concurrent_agents
            .map_or(usize::MAX, |n| n.get().saturating_sub(active))
    }

    pub fn has_plugins(&self) -> bool {
        !self.plugins.is_empty()
    }

    /// The scheduler calls this without holding the store lock. A broken
    /// plugin cannot change the cap, stop the queue or partially reorder it.
    pub fn order(&self, ready: &mut [Candidate]) {
        for plugin in &self.plugins {
            match plugin.scores(ready) {
                Ok(scores) => {
                    for (row, score) in ready.iter_mut().zip(scores) {
                        row.priority += i64::from(score);
                    }
                }
                Err(error) => eprintln!(
                    "Ignoring {} for this batch: {error:#}",
                    plugin.path.display()
                ),
            }
        }
        ready.sort_by_key(|row| std::cmp::Reverse(row.priority));
    }
}

fn read_source(path: &Path) -> Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    ensure!(file.metadata()?.is_file(), "expected a Lua file");
    let mut bytes = Vec::new();
    file.take(256 * 1024 + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 256 * 1024,
        "{} exceeds 256 KiB",
        path.display()
    );
    Ok(bytes)
}

fn module(root: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        name.len() <= 192 && name.split('.').all(valid_component),
        "invalid daemon module name"
    );
    let path = root
        .join("lua")
        .join(name.replace('.', "/"))
        .with_extension("lua");
    let real = path
        .canonicalize()
        .with_context(|| format!("opening {}", path.display()))?;
    ensure!(
        real.starts_with(root.join("lua")),
        "daemon modules must stay inside lua/"
    );
    Ok(real)
}

fn declarations(vm: &Lua, root: &Path, path: &Path) -> Result<Table> {
    let cache = vm.create_table()?;
    let daemon = vm.create_table()?;
    let setup = vm.create_function(|lua, opts: Table| {
        if !lua.named_registry_value::<Value>("settings")?.is_nil() {
            return Err(mlua::Error::runtime("call daemon.setup only once"));
        }
        lua.set_named_registry_value("settings", opts)
    })?;
    daemon.set("setup", setup)?;
    cache.set("orbmuxd", daemon)?;
    let loading = RefCell::new(HashSet::new());
    let source = read_source(path)?;
    vm.scope(|scope| {
        let require = scope.create_function(|lua, name: String| {
            let cached: Value = cache.raw_get(name.as_str())?;
            if !cached.is_nil() {
                return Ok(cached);
            }
            if loading.borrow().len() >= 16 || !loading.borrow_mut().insert(name.clone()) {
                return Err(mlua::Error::runtime("recursive daemon module"));
            }
            let path = module(root, &name).map_err(mlua::Error::external)?;
            let bytes = read_source(&path).map_err(mlua::Error::external)?;
            let result: Value = lua::load(lua, &bytes, &path).eval()?;
            loading.borrow_mut().remove(&name);
            cache.raw_set(name, result.clone())?;
            Ok(result)
        })?;
        vm.globals().set("require", require)?;
        lua::load(vm, &source, path).exec()
    })?;
    lua::check_budget(vm)?;
    vm.named_registry_value("settings")
        .context("expected require('orbmuxd').setup({...})")
}

pub fn load(path: &Path) -> Result<(Config, Policy)> {
    if path.extension().is_none_or(|ext| ext != "lua") {
        return Ok((Config::load_identity(path)?, Policy::default()));
    }
    let path = path
        .canonicalize()
        .with_context(|| format!("locating {} (run orbmuxd init first)", path.display()))?;
    let root = path.parent().context("configuration needs a directory")?;
    let vm = lua::restricted()?;
    let table = declarations(&vm, root, &path)?;
    let limits = match table.raw_get::<Value>("limits")? {
        Value::Nil => Limits::default(),
        value => vm.from_value(value).context("invalid daemon limits")?,
    };
    let names: Vec<String> = match table.raw_get::<Value>("plugins")? {
        Value::Nil => vec![],
        value => vm
            .from_value(value)
            .context("expected a list of plugin names")?,
    };
    table.raw_remove("limits")?;
    table.raw_remove("plugins")?;
    let config: Config = vm
        .from_value(Value::Table(table))
        .context("invalid daemon setup")?;
    let config = config.validate(root.to_owned())?;
    ensure!(
        names.len() <= 16,
        "at most 16 scheduling plugins are supported"
    );
    let mut plugins = Vec::new();
    let mut seen = HashSet::new();
    for name in names {
        ensure!(
            valid_component(&name) && seen.insert(name.clone()),
            "invalid or duplicate plugin name"
        );
        let path = module(root, &format!("plugins.{name}"))?;
        let plugin = Plugin {
            source: read_source(&path)?,
            path,
        };
        plugin
            .load(&lua::restricted()?)
            .with_context(|| format!("loading {name}"))?;
        plugins.push(plugin);
    }
    Ok((config, Policy { limits, plugins }))
}
