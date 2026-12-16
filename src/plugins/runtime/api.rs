//! All callback handles stay beside their owning VM on the worker.
use super::{MAX_TEXT, Node, PickerRow, Summary, config, lua, plain, source};
use anyhow::{Context, Result, ensure};
use mlua::{Function, Lua, LuaSerdeExt, SerializeOptions, Table, Value};
use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

pub(super) enum View {
    Threads {
        title: String,
        filter: Function,
    },
    Picker {
        title: String,
        prompt: String,
        query: String,
        items: Function,
    },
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
    events: Vec<(String, Function)>,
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
    if regs.commands.len() + regs.keys.len() + regs.events.len() >= 256 {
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

fn open(lua: &Lua, view: View) -> mlua::Result<()> {
    let mut pending = lua
        .app_data_mut::<Option<View>>()
        .ok_or_else(|| mlua::Error::runtime("only commands and keys can open thread panels"))?;
    *pending = Some(view);
    Ok(())
}

// Lua also accepts numbers as strings. Require actual UTF-8 strings before
// copying plugin text into the client, including optional fields when present.
fn text(value: &Value) -> Result<mlua::BorrowedStr<'_>> {
    let s = value.as_string().context("expected a string")?;
    ensure!(s.as_bytes().len() <= 64 * 1024, "string too large");
    Ok(s.to_str()?)
}

fn picker(options: &Table) -> Result<View> {
    let field = |name: &str, default: Option<&str>| -> Result<String> {
        let value = options.raw_get::<Value>(name)?;
        if value.is_nil()
            && let Some(s) = default
        {
            return Ok(s.to_owned());
        }
        Ok(plain(&text(&value).with_context(|| name.to_owned())?))
    };
    Ok(View::Picker {
        title: field("title", None)?,
        prompt: field("prompt", Some("> "))?,
        query: field("query", Some(""))?,
        items: options
            .raw_get("items")
            .context("items must be a function")?,
    })
}

fn install_api(lua: &Lua) -> Result<()> {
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
        "threads",
        lua.create_function(|lua, options: Table| {
            let title = plain(&options.get::<String>("title")?);
            let filter = options.get::<Function>("filter")?;
            open(lua, View::Threads { title, filter })
        })?,
    )?;
    ui.set(
        "thread_picker",
        lua.create_function(|lua, options: Table| {
            let view = picker(&options)
                .map_err(|e| mlua::Error::runtime(format!("thread_picker: {e:#}")))?;
            open(lua, view)
        })?,
    )?;
    orb.set("ui", ui)?;
    lua.globals().set("orb", orb)?;
    Ok(())
}

fn position(value: &Value) -> Result<usize> {
    value
        .as_integer()
        .and_then(|i| usize::try_from(i).ok())
        .filter(|&i| i > 0)
        .context("expected a positive integer")
}

// Lua's length operator alone cannot detect sparse or mixed-key tables.
fn array(value: Value, limit: usize) -> Result<Vec<Value>> {
    let t = value.as_table().context("expected an array")?;
    let len = t.raw_len();
    ensure!(len <= limit, "expected at most {limit} entries");
    let mut values = vec![Value::Nil; len];
    for pair in t.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let index = position(&key).context("expected an array")?;
        ensure!(index <= len, "expected a dense array");
        values[index - 1] = value;
    }
    ensure!(!values.iter().any(Value::is_nil), "expected a dense array");
    Ok(values)
}

fn optional_array(item: &Table, field: &str, limit: usize) -> Result<Vec<Value>> {
    match item.raw_get(field)? {
        Value::Nil => Ok(vec![]),
        value => array(value, limit).with_context(|| field.to_owned()),
    }
}

fn picker_row(item: &Value, rows: &[Summary]) -> Result<PickerRow> {
    let item = item.as_table().context("expected a table")?;
    let index = position(&item.raw_get("index")?).context("index")?;
    // Resolve against the original snapshot, even if Lua changed its input.
    let row = rows.get(index - 1).context("thread index out of bounds")?;
    let raw = item.raw_get("label")?;
    let raw = text(&raw).context("label")?;
    let length = raw.chars().count();
    let mut marked = HashSet::new();
    for value in optional_array(item, "highlights", 4096)? {
        let index = position(&value).context("highlights")?;
        ensure!(index <= length, "highlight index out of bounds");
        marked.insert(index);
    }
    // Keep positions aligned when removing controls and clipping long labels.
    let mut highlights = Vec::new();
    let label = raw
        .chars()
        .enumerate()
        .filter(|(_, c)| !c.is_control())
        .take(MAX_TEXT)
        .enumerate()
        .map(|(display, (original, c))| {
            if marked.contains(&(original + 1)) {
                highlights.push(display + 1);
            }
            c
        })
        .collect();
    let mut preview = Vec::new();
    for line in optional_array(item, "preview", 32)? {
        preview.push(plain(&text(&line).context("preview")?));
    }
    Ok(PickerRow {
        address: row.address(),
        label,
        highlights,
        preview,
    })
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
        let registrations = lua
            .remove_app_data::<Registrations>()
            .context("missing registrations")?;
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

    pub fn pick(&self, items: &Function, rows: &[Summary], query: &str) -> Result<Vec<PickerRow>> {
        lua::reset_budget(&self.lua)?;
        let threads = self.lua.create_table()?;
        for (i, row) in rows.iter().enumerate() {
            let summary = self.summary(Some(row))?;
            summary
                .as_table()
                .context("missing thread summary")?
                .raw_set("workspace_name", row.workspace_name.as_str())?;
            threads.raw_set(i + 1, summary)?;
            lua::check_budget(&self.lua)?;
        }
        let result = items.call::<Value>((threads, plain(query)))?;
        lua::check_budget(&self.lua)?;
        let entries = array(result, rows.len())?;
        let mut seen = HashSet::new();
        let mut selected = Vec::new();
        // A Lua table can repeat references to the same strings and tables.
        // Bound the expanded result separately from the VM's memory limit.
        let mut remaining = 2 * 1024 * 1024usize;
        for (i, item) in entries.iter().enumerate() {
            let row = picker_row(item, rows).with_context(|| format!("item {}", i + 1))?;
            ensure!(
                seen.insert(row.address.clone()),
                "item {}: duplicate thread",
                i + 1
            );
            let bytes = size_of::<PickerRow>()
                + row.address.len()
                + row.label.len()
                + row.highlights.len() * size_of::<usize>()
                + row.preview.len() * size_of::<String>()
                + row.preview.iter().map(String::len).sum::<usize>();
            remaining = remaining
                .checked_sub(bytes)
                .context("picker result too large")?;
            selected.push(row);
            lua::check_budget(&self.lua)?;
        }
        Ok(selected)
    }
}
