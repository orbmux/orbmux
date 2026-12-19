//! All callback handles stay beside their owning VM on the worker.
use super::{
    MAX_TEXT, Navigation, Node, PickerRow, StatusCounts, Summary, Team, TeamMember, buffers,
    config, lua, plain, source,
};
use anyhow::{Context, Result, ensure};
use mlua::{FromLua, Function, Lua, LuaSerdeExt, SerializeOptions, Table, Value};
use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

pub(super) enum Request {
    Open(View),
    Navigate(Navigation),
}

pub(super) struct Callback {
    pub function: Function,
    pub registration: Option<String>,
}

impl FromLua for Callback {
    fn from_lua(value: Value, lua: &Lua) -> mlua::Result<Self> {
        let function = Function::from_lua(value, lua)?;
        // Native functions passed directly to the API have no Lua definition.
        // The script's call site is only available during registration.
        let registration = if function.info().what == "C" {
            lua.inspect_stack(1, |frame| {
                let source = frame.source();
                let file = source.source.as_deref()?.strip_prefix('@')?;
                Some(format!("{file}:{} (registration)", frame.current_line()?))
            })
            .flatten()
        } else {
            None
        };
        Ok(Self {
            function,
            registration,
        })
    }
}

pub(super) enum View {
    Buffer(buffers::Declaration),
    Threads {
        title: String,
        filter: Callback,
    },
    Picker {
        title: String,
        prompt: String,
        query: String,
        items: Callback,
    },
}

pub(super) enum Action {
    Call(Callback),
    Command(String),
}

#[derive(Default)]
pub(super) struct Registrations {
    pub commands: BTreeMap<String, (Callback, String)>,
    pub keys: BTreeMap<String, (Action, String)>,
    pub statusline: Option<Callback>,
    pub events: Vec<(String, Callback)>,
}

pub(super) struct Plugin {
    pub(super) lua: Lua,
    pub name: String,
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
        + usize::from(regs.statusline.is_some())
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

pub(super) fn request(lua: &Lua, action: Request) -> mlua::Result<()> {
    let mut pending = lua
        .app_data_mut::<Option<Request>>()
        .ok_or_else(|| mlua::Error::runtime("only commands and keys can change the view"))?;
    *pending = Some(action);
    Ok(())
}

pub(super) const MAX_STRING_BYTES: usize = 64 * 1024;

// Lua also accepts numbers as strings. Require actual UTF-8 strings before
// copying plugin text into the client, including optional fields when present.
pub(super) fn text(value: &Value) -> Result<mlua::BorrowedStr<'_>> {
    let s = value.as_string().context("expected a string")?;
    ensure!(s.as_bytes().len() <= MAX_STRING_BYTES, "string too large");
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

fn team_proposal(lua: &Lua, options: &Table) -> Result<Team> {
    config::fields(options, &["developer", "reviewer"], 0)?;
    let member = |role: &str| -> Result<TeamMember> {
        let t = options
            .raw_get::<Table>(role)
            .with_context(|| format!("{role} must be a table"))?;
        config::fields(&t, &["work", "host", "provider"], 0).context(role.to_owned())?;
        let value = t.raw_get::<Value>("work")?;
        let work = text(&value).with_context(|| format!("{role}.work"))?;
        ensure!(
            !work.trim().is_empty()
                && work.chars().count() <= MAX_TEXT
                && !work.contains(char::is_control),
            "{role}.work must be a nonblank line of at most {MAX_TEXT} characters"
        );
        let host = match t.raw_get::<Value>("host")? {
            Value::Nil => None,
            value => {
                let host = text(&value).with_context(|| format!("{role}.host"))?;
                ensure!(crate::config::valid_id(&host), "invalid {role}.host");
                Some(host.to_string())
            }
        };
        let provider = match t.raw_get::<Value>("provider")? {
            Value::Nil => None,
            value => {
                text(&value).with_context(|| format!("{role}.provider"))?;
                Some(
                    lua.from_value(value)
                        .with_context(|| format!("invalid {role}.provider"))?,
                )
            }
        };
        Ok(TeamMember {
            work: work.to_string(),
            host,
            provider,
        })
    };
    Ok(Team {
        developer: member("developer")?,
        reviewer: member("reviewer")?,
    })
}

fn install_api(lua: &Lua) -> Result<()> {
    let orb = lua.create_table()?;
    orb.set("api_version", 1)?;
    buffers::install(lua, &orb)?;
    lua.set_app_data(Registrations::default());
    let command = lua.create_function(
        |lua, (name, callback, options): (String, Callback, Option<Table>)| {
            // Resolve conflicts when merging registrations, so one shadowed
            // name cannot disable the rest of the script.
            config::command_name(&name).map_err(mlua::Error::external)?;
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
            if let Some(opts) = &options
                && !opts.raw_get::<Value>("buffer")?.is_nil()
            {
                let desc = description(options.clone())?;
                return buffers::map(lua, opts, &lhs, rhs, desc).map_err(mlua::Error::external);
            }
            config::key(&lhs).map_err(mlua::Error::external)?;
            let action = match rhs {
                Value::String(s) => Action::Command(
                    config::rhs(&s.to_str()?)
                        .map_err(mlua::Error::external)?
                        .to_owned(),
                ),
                Value::Function(_) => Action::Call(Callback::from_lua(rhs, lua)?),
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
        lua.create_function(|lua, (event, f): (String, Callback)| {
            config::event(&event).map_err(mlua::Error::external)?;
            register(lua, |regs| regs.events.push((event, f)))
        })?,
    )?;
    let thread = lua.create_table()?;
    thread.set(
        "next",
        lua.create_function(|lua, options: Table| {
            let value = options.raw_get::<Value>("status")?;
            text(&value)
                .map_err(|_| mlua::Error::runtime("orb.thread.next: status must be a string"))?;
            let status = lua
                .from_value(value)
                .map_err(|_| mlua::Error::runtime("orb.thread.next: unknown status"))?;
            request(lua, Request::Navigate(Navigation::NextThread(status)))
        })?,
    )?;
    thread.set(
        "compose",
        lua.create_function(|lua, args: mlua::MultiValue| {
            if !args.is_empty() {
                return Err(mlua::Error::runtime(
                    "orb.thread.compose takes no arguments",
                ));
            }
            request(lua, Request::Navigate(Navigation::Compose))
        })?,
    )?;
    orb.set("thread", thread)?;
    let team = lua.create_table()?;
    team.set(
        "preview",
        lua.create_function(|lua, options: Table| {
            let proposal = team_proposal(lua, &options)
                .map_err(|e| mlua::Error::runtime(format!("orb.team.preview: {e:#}")))?;
            request(
                lua,
                Request::Navigate(Navigation::PreviewTeam(Box::new(proposal))),
            )
        })?,
    )?;
    orb.set("team", team)?;
    let ui = lua.create_table()?;
    ui.set(
        "statusline",
        lua.create_function(|lua, callback: Callback| {
            register(lua, |regs| {
                regs.statusline.get_or_insert(callback);
            })
        })?,
    )?;
    ui.set(
        "threads",
        lua.create_function(|lua, options: Table| {
            let title = plain(&options.get::<String>("title")?);
            let filter = options.get::<Callback>("filter")?;
            request(lua, Request::Open(View::Threads { title, filter }))
        })?,
    )?;
    ui.set(
        "thread_picker",
        lua.create_function(|lua, options: Table| {
            let view = picker(&options)
                .map_err(|e| mlua::Error::runtime(format!("thread_picker: {e:#}")))?;
            request(lua, Request::Open(view))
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
            name: node.name.clone(),
            registrations,
            elapsed: started.elapsed(),
            order,
        })
    }

    pub fn invoke(&self, callback: &Callback) -> Result<Option<Request>> {
        lua::reset_budget(&self.lua)?;
        self.lua.set_app_data(None::<Request>);
        self.lua.set_app_data(buffers::Declarations::default());
        let result = callback.function.call::<()>(());
        self.lua.remove_app_data::<buffers::Declarations>();
        let request = self.lua.remove_app_data::<Option<Request>>().flatten();
        result?;
        lua::check_budget(&self.lua)?;
        Ok(request)
    }

    pub fn event(&self, callback: &Callback, row: Option<&Summary>) -> Result<()> {
        lua::reset_budget(&self.lua)?;
        callback.function.call::<()>(self.summary(row)?)?;
        lua::check_budget(&self.lua)
    }

    pub fn statusline(
        &self,
        render: &Callback,
        counts: StatusCounts,
        width: usize,
    ) -> Result<String> {
        lua::reset_budget(&self.lua)?;
        let result = render
            .function
            .call::<Value>((self.lua.to_value(&counts)?, width))?;
        lua::check_budget(&self.lua)?;
        Ok(plain(&text(&result)?))
    }

    pub fn filter(&self, filter: &Callback, rows: &[Summary]) -> Result<Vec<String>> {
        lua::reset_budget(&self.lua)?;
        let mut seen = HashSet::new();
        let mut matched = Vec::new();
        for row in rows {
            if seen.insert((&row.execution_host, &row.thread_id))
                && filter.function.call::<bool>(self.summary(Some(row))?)?
            {
                matched.push(row.address());
            }
            // All rows share a single deadline, including short callbacks that
            // never trip the Lua instruction hook.
            lua::check_budget(&self.lua)?;
        }
        Ok(matched)
    }

    pub fn pick(&self, items: &Callback, rows: &[Summary], query: &str) -> Result<Vec<PickerRow>> {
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
        let result = items.function.call::<Value>((threads, plain(query)))?;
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
