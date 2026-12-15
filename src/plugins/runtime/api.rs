//! All callback handles stay beside their owning VM on the worker.
use super::{Node, StatusRight, Summary, config, lua, plain, source};
use anyhow::{Context, Result, ensure};
use mlua::{Function, Lua, LuaSerdeExt, SerializeOptions, StdLib, Table, Value};
use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

pub(super) struct View {
    pub title: String,
    pub filter: Function,
}

#[derive(Clone)]
pub(super) enum Action {
    Call(Function),
    Command(String),
}

#[derive(Default)]
pub(super) struct Registrations {
    pub commands: BTreeMap<String, (Function, String)>,
    pub keys: BTreeMap<String, (Action, String)>,
    pub events: Vec<(String, Function)>,
    status_right: Option<StatusProvider>,
}

struct StatusProvider {
    render: Function,
    value: StatusRight,
    interval: Option<Duration>,
    next: Option<Instant>,
}

impl StatusProvider {
    fn update(&mut self, lua: &Lua) -> Result<bool> {
        let Value::String(output) = self.render.call::<Value>(())? else {
            anyhow::bail!("status_right must return a string");
        };
        lua::check_budget(lua)?;
        let text = output.to_str()?;
        ensure!(
            text.len() <= 128 && !text.trim().is_empty() && !text.chars().any(char::is_control),
            "expected single-line status text of 1–128 bytes"
        );
        self.next = self.interval.map(|interval| Instant::now() + interval);
        if self.value.text == text.as_ref() {
            return Ok(false);
        }
        self.value.text = text.to_owned();
        Ok(true)
    }
}

pub(super) struct Plugin {
    lua: Lua,
    pub registrations: Registrations,
    pub elapsed: Duration,
    pub order: usize,
}

// Limit Rust allocations held on behalf of a script, outside Lua's allocator.
fn register(lua: &Lua, add: impl FnOnce(&mut Registrations)) -> mlua::Result<()> {
    let mut regs = lua
        .app_data_mut::<Registrations>()
        .ok_or_else(|| mlua::Error::runtime("registrations are closed"))?;
    if regs.commands.len()
        + regs.keys.len()
        + regs.events.len()
        + usize::from(regs.status_right.is_some())
        >= 256
    {
        return Err(mlua::Error::runtime("too many plugin registrations"));
    }
    add(&mut regs);
    Ok(())
}

fn description(options: Option<Table>) -> mlua::Result<String> {
    let desc = options
        .map(|opts| opts.get::<Option<String>>("desc"))
        .transpose()?
        .flatten();
    Ok(plain(&desc.unwrap_or_default()))
}

fn install_api(lua: &Lua) -> Result<()> {
    // Keep only date from the standard OS library, before any user code runs.
    // Bound the native formatting loop, which cannot be interrupted by a Lua hook.
    lua.load_std_libs(StdLib::OS)?;
    let os = lua.globals().get::<Table>("os")?;
    let date = os.get::<Function>("date")?;
    os.clear()?;
    os.set(
        "date",
        lua.create_function(move |_, format: Option<mlua::String>| {
            if format.as_ref().is_some_and(|s| s.as_bytes().len() > 128) {
                return Err(mlua::Error::runtime("date format exceeds 128 bytes"));
            }
            date.call::<Value>(format)
        })?,
    )?;
    let orb = lua.create_table()?;
    orb.set("api_version", 1)?;
    lua.set_app_data(Registrations::default());
    let command = lua.create_function(
        |lua, (name, callback, options): (String, Function, Option<Table>)| {
            config::command(&name).map_err(mlua::Error::external)?;
            let desc = description(options)?;
            register(lua, |regs| {
                regs.commands.entry(name).or_insert((callback, desc));
            })
        },
    )?;
    orb.set("command", command)?;
    let keymap = lua.create_table()?;
    keymap.set(
        "set",
        lua.create_function(|lua, (lhs, rhs, options): (String, Value, Option<Table>)| {
            config::key(&lhs).map_err(mlua::Error::external)?;
            let action = match rhs {
                Value::String(s) => Action::Command(
                    config::rhs(&s.to_str()?)
                        .map_err(mlua::Error::external)?
                        .to_owned(),
                ),
                Value::Function(f) => Action::Call(f),
                _ => return Err(mlua::Error::runtime("expected a command or callback")),
            };
            let desc = description(options)?;
            register(lua, |regs| {
                regs.keys.entry(lhs).or_insert((action, desc));
            })
        })?,
    )?;
    orb.set("keymap", keymap)?;
    orb.set(
        "on",
        lua.create_function(|lua, (event, f): (String, Function)| {
            config::event(&event).map_err(mlua::Error::external)?;
            register(lua, |regs| regs.events.push((event, f)))
        })?,
    )?;
    let ui = lua.create_table()?;
    ui.set(
        "status_right",
        lua.create_function(|lua, options: Table| {
            let top = match options.get::<Option<String>>("position")?.as_deref() {
                Some("top") => true,
                Some("bottom") | None => false,
                _ => {
                    return Err(mlua::Error::runtime(
                        "status position must be top or bottom",
                    ));
                }
            };
            let interval = options.get::<Option<u64>>("interval_ms")?;
            if interval.is_some_and(|ms| !(250..=86_400_000).contains(&ms)) {
                return Err(mlua::Error::runtime(
                    "status interval_ms must be between 250 and 86400000",
                ));
            }
            let status = StatusProvider {
                render: options.get("render")?,
                value: StatusRight {
                    text: String::new(),
                    top,
                },
                interval: interval.map(Duration::from_millis),
                next: None,
            };
            register(lua, |regs| regs.status_right = Some(status))
        })?,
    )?;
    ui.set(
        "threads",
        lua.create_function(|lua, options: Table| {
            let title = plain(&options.get::<String>("title")?);
            let filter = options.get::<Function>("filter")?;
            let mut view = lua.app_data_mut::<Option<View>>().ok_or_else(|| {
                mlua::Error::runtime("only commands and keys can open thread panels")
            })?;
            *view = Some(View { title, filter });
            Ok(())
        })?,
    )?;
    orb.set("ui", ui)?;
    lua.globals().set("orb", orb)?;
    Ok(())
}

impl Plugin {
    fn summary(&self, row: Option<&Summary>) -> mlua::Result<Value> {
        self.lua
            .to_value_with(&row, SerializeOptions::new().serialize_none_to_null(false))
    }

    pub fn load(node: &Node, roots: Vec<source::SourceRoot>, order: usize) -> Result<Self> {
        let started = Instant::now();
        let lua = lua::restricted()?;
        install_api(&lua)?;
        let root = roots[0].clone();
        let require = source::require(&lua, roots)?;
        lua.globals().set("require", require.clone())?;
        root.scripts(&lua, node, false)?;
        if let Some(opts) = &node.opts {
            let module = require.call::<Table>(node.main.as_str())?;
            module
                .get::<Function>("setup")?
                .call::<()>(lua.to_value(opts)?)?;
        }
        lua::check_budget(&lua)?;
        let mut registrations = lua
            .remove_app_data::<Registrations>()
            .context("missing registrations")?;
        if let Some(status) = &mut registrations.status_right {
            status.update(&lua).context("status_right")?;
        }
        for name in &node.cmd {
            ensure!(
                registrations.commands.contains_key(name),
                "missing promised command :{name}"
            );
        }
        Ok(Self {
            lua,
            registrations,
            elapsed: started.elapsed(),
            order,
        })
    }

    pub fn status_right(&self) -> Option<&StatusRight> {
        self.registrations.status_right.as_ref().map(|s| &s.value)
    }

    pub fn next_status(&self) -> Option<Instant> {
        self.registrations.status_right.as_ref()?.next
    }

    pub fn refresh_status(&mut self) -> Result<Option<StatusRight>> {
        lua::reset_budget(&self.lua)?;
        let Some(status) = &mut self.registrations.status_right else {
            return Ok(None);
        };
        match status.update(&self.lua) {
            Ok(changed) => Ok(changed.then(|| status.value.clone())),
            Err(error) => {
                // A failed background callback must not run again every tick.
                self.registrations.status_right = None;
                Err(error)
            }
        }
    }

    pub fn invoke(&self, callback: &Function) -> Result<Option<View>> {
        lua::reset_budget(&self.lua)?;
        self.lua.set_app_data(None::<View>);
        let result = callback.call::<()>(());
        let view = self.lua.remove_app_data::<Option<View>>().flatten();
        result?;
        lua::check_budget(&self.lua)?;
        Ok(view)
    }

    pub fn event(&self, event: &str, row: Option<&Summary>) -> Result<()> {
        for (name, callback) in &self.registrations.events {
            if name == event {
                lua::reset_budget(&self.lua)?;
                callback.call::<()>(self.summary(row)?)?;
                lua::check_budget(&self.lua)?;
            }
        }
        Ok(())
    }

    pub fn filter(&self, filter: &Function, rows: &[Summary]) -> Result<Vec<String>> {
        lua::reset_budget(&self.lua)?;
        let mut seen = HashSet::new();
        let mut matched = Vec::new();
        for row in rows {
            if seen.insert((&row.execution_host, &row.thread_id))
                && filter.call::<bool>(self.summary(Some(row))?)?
            {
                matched.push(row.address());
            }
            // All rows share a single deadline, including short callbacks that
            // never trip the Lua instruction hook.
            lua::check_budget(&self.lua)?;
        }
        Ok(matched)
    }
}
