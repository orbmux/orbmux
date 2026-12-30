//! All callback handles stay beside their owning VM on the worker.
use super::{
    MAX_TEXT, Navigation, Node, PickerKind, PickerRow, StatusCounts, Summary, Team, TeamMember,
    buffers, config, lua, pickers::Candidates, plain, source,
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

// Named factories run after the invoking command has relinquished its
// dashboard privileges and any buffer handles it created.
pub(super) enum Pending {
    Ready(Request),
    Show(String),
}

#[derive(Clone)]
pub(super) struct Callback {
    pub function: Function,
    pub registration: Option<String>,
}

// A callback can be defined in one module, then registered by several
// callers. Lua only exposes the caller's line during the registration.
fn registration(lua: &Lua) -> Option<String> {
    lua.inspect_stack(1, |frame| {
        let source = frame.source();
        let file = source.source.as_deref()?.strip_prefix('@')?;
        Some(format!("{file}:{}", frame.current_line()?))
    })
    .flatten()
}

impl FromLua for Callback {
    fn from_lua(value: Value, lua: &Lua) -> mlua::Result<Self> {
        let function = Function::from_lua(value, lua)?;
        Ok(Self {
            function,
            registration: registration(lua),
        })
    }
}

pub(super) enum View {
    Buffer(Box<buffers::Declaration>),
    Threads {
        title: String,
        filter: Callback,
    },
    Picker {
        title: String,
        prompt: String,
        query: String,
        items: Callback,
        kind: PickerKind,
        on_select: Option<Callback>,
    },
}

pub(super) enum Action {
    Call(Callback),
    Command(String, Option<String>),
}

impl Action {
    pub fn registration(&self) -> Option<&str> {
        match self {
            Self::Call(callback) => callback.registration.as_deref(),
            Self::Command(_, site) => site.as_deref(),
        }
    }
}

#[derive(Default)]
pub(super) struct Registrations {
    pub commands: BTreeMap<String, (Callback, String)>,
    pub views: BTreeMap<String, Callback>,
    pub dashboards: BTreeMap<String, Callback>,
    pub readers: BTreeMap<String, Callback>,
    pub composers: BTreeMap<String, Callback>,
    pub keys: BTreeMap<String, (Action, String)>,
    pub statusline: Option<Callback>,
    pub events: Vec<(String, Callback)>,
    pub lifecycle: Option<BTreeMap<String, Callback>>,
}

pub(super) struct Plugin {
    pub(super) lua: Lua,
    pub previews: super::Access,
    pub name: String,
    pub registrations: Registrations,
    pub elapsed: Duration,
    pub order: usize,
    pub(super) lifecycle_enabled: bool,
}

// Limit Rust allocations held on behalf of a script, outside Lua's allocator.
fn register<T>(
    lua: &Lua,
    count: usize,
    add: impl FnOnce(&mut Registrations) -> T,
) -> mlua::Result<T> {
    super::deny_debug(lua)?;
    let mut regs = lua
        .app_data_mut::<Registrations>()
        .ok_or_else(|| mlua::Error::runtime("registrations are closed"))?;
    if regs.commands.len()
        + regs.views.len()
        + regs.dashboards.len()
        + regs.readers.len()
        + regs.composers.len()
        + regs.keys.len()
        + regs.events.len()
        + usize::from(regs.statusline.is_some())
        + regs.lifecycle.as_ref().map_or(0, BTreeMap::len)
        + count
        > 256
    {
        return Err(mlua::Error::runtime("too many plugin registrations"));
    }
    Ok(add(&mut regs))
}

fn description(options: Option<Table>) -> mlua::Result<String> {
    let desc = options
        .map(|opts| opts.get::<Option<String>>("desc"))
        .transpose()?
        .flatten();
    Ok(plain(&desc.unwrap_or_default()))
}

pub(super) fn request(lua: &Lua, action: Request) -> mlua::Result<()> {
    stage(lua, Pending::Ready(action))
}

fn stage(lua: &Lua, action: Pending) -> mlua::Result<()> {
    super::deny_debug(lua)?;
    let mut pending = lua
        .app_data_mut::<Option<Pending>>()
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

fn picker(options: &Table, kind: PickerKind) -> Result<View> {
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
        kind,
        on_select: if kind == PickerKind::Custom {
            Some(
                options
                    .raw_get("on_select")
                    .context("on_select must be a function")?,
            )
        } else {
            None
        },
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
    orb.set("api_version", crate::plugins::API_VERSION)?;
    super::diagnostics::install(lua, &orb)?;
    super::storage::install(lua, &orb)?;
    super::exposed::install(lua, &orb)?;
    buffers::install(lua, &orb)?;
    super::dashboard::install(lua, &orb)?;
    super::draft_api::install(lua, &orb)?;
    super::connections::install(lua, &orb)?;
    lua.set_app_data(Registrations::default());
    orb.set(
        "lifecycle",
        lua.create_function(|lua, (table, extra): (Table, mlua::MultiValue)| {
            if !extra.is_empty() {
                return Err(mlua::Error::runtime("expected orb.lifecycle(hooks)"));
            }
            let count = config::fields(
                &table,
                &["on_load", "on_save", "on_restore", "on_unload"],
                0,
            )
            .map_err(mlua::Error::external)?;
            let hooks = table
                .pairs::<String, Callback>()
                .collect::<mlua::Result<_>>()?;
            register(lua, count, |regs| {
                if regs.lifecycle.is_some() {
                    return Err(mlua::Error::runtime("duplicate orb.lifecycle declaration"));
                }
                regs.lifecycle = Some(hooks);
                Ok(())
            })?
        })?,
    )?;
    let command = lua.create_function(
        |lua, (name, callback, options): (String, Callback, Option<Table>)| {
            // Resolve conflicts when merging registrations, so one shadowed
            // name cannot disable the rest of the script.
            config::command_name(&name).map_err(mlua::Error::external)?;
            let desc = description(options)?;
            register(lua, 1, |regs| {
                regs.commands.entry(name).or_insert((callback, desc));
            })
        },
    )?;
    orb.set("command", command)?;
    let keymap = lua.create_table()?;
    keymap.set(
        "set",
        lua.create_function(|lua, (lhs, rhs, options): (String, Value, Option<Table>)| {
            super::deny_debug(lua)?;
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
                    registration(lua),
                ),
                Value::Function(_) => Action::Call(Callback::from_lua(rhs, lua)?),
                _ => return Err(mlua::Error::runtime("expected a command or callback")),
            };
            let desc = description(options)?;
            register(lua, 1, |regs| {
                regs.keys.entry(lhs).or_insert((action, desc));
            })
        })?,
    )?;
    orb.set("keymap", keymap)?;
    orb.set(
        "on",
        lua.create_function(|lua, (event, f): (String, Callback)| {
            super::connections::event_name(&event).map_err(mlua::Error::external)?;
            register(lua, 1, |regs| regs.events.push((event, f)))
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
    let view = orb.raw_get::<Table>("view")?;
    for (table, method, role) in [
        (&ui, "dashboard", "dashboard"),
        (&ui, "reader", "reader"),
        (&ui, "composer", "composer"),
        (&view, "define", "named"),
    ] {
        table.set(
            method,
            lua.create_function(
                move |lua, (name, callback, extra): (Value, Callback, mlua::MultiValue)| {
                    let name = text(&name).map_err(mlua::Error::external)?;
                    config::view_name(&name, role).map_err(mlua::Error::external)?;
                    if !extra.is_empty() {
                        return Err(mlua::Error::runtime(format!(
                            "expected {method}(name, callback)"
                        )));
                    }
                    register(lua, 1, |regs| {
                        let views = match role {
                            "dashboard" => &mut regs.dashboards,
                            "reader" => &mut regs.readers,
                            "composer" => &mut regs.composers,
                            "named" => &mut regs.views,
                            _ => unreachable!(),
                        };
                        let std::collections::btree_map::Entry::Vacant(slot) =
                            views.entry(name.to_string())
                        else {
                            return Err(mlua::Error::runtime(format!("duplicate {role} view")));
                        };
                        slot.insert(callback);
                        Ok(())
                    })?
                },
            )?,
        )?;
    }
    view.set(
        "show",
        lua.create_function(|lua, (name, extra): (Value, mlua::MultiValue)| {
            let name = text(&name).map_err(mlua::Error::external)?;
            config::view_name(&name, "named").map_err(mlua::Error::external)?;
            if !extra.is_empty() {
                return Err(mlua::Error::runtime("expected show(name)"));
            }
            stage(lua, Pending::Show(name.to_string()))
        })?,
    )?;
    ui.set(
        "statusline",
        lua.create_function(|lua, callback: Callback| {
            register(lua, 1, |regs| {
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
    for kind in [PickerKind::Thread, PickerKind::Tab, PickerKind::Custom] {
        let name = kind.api();
        ui.set(
            name,
            lua.create_function(move |lua, options: Table| {
                let view = picker(&options, kind)
                    .map_err(|e| mlua::Error::runtime(format!("{name}: {e:#}")))?;
                request(lua, Request::Open(view))
            })?,
        )?;
    }
    orb.set("ui", ui)?;
    lua.globals().set("orb", orb)?;
    Ok(())
}

pub(super) fn position(value: &Value) -> Option<usize> {
    value
        .as_integer()
        .and_then(|i| usize::try_from(i).ok())
        .filter(|&i| i > 0)
}

// Lua's length operator alone cannot detect sparse or mixed-key tables.
pub(super) fn array(value: Value, limit: usize) -> Result<Vec<Value>> {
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

// Resolve against the original snapshot, even if Lua changed its input.
pub(super) fn thread_at<'a>(rows: &'a [Summary], value: &Value) -> Result<(usize, &'a Summary)> {
    let index = position(value).context("thread index must be a positive integer")?;
    let row = rows.get(index - 1).context("thread index out of bounds")?;
    Ok((index, row))
}

fn picker_row(item: &Value, rows: Candidates) -> Result<PickerRow> {
    let item = item.as_table().context("expected a table")?;
    let address = rows.identity(item)?;
    let raw = item.raw_get("label")?;
    let raw = text(&raw).context("label")?;
    let length = raw.chars().count();
    let mut marked = HashSet::new();
    for value in optional_array(item, "highlights", 4096)? {
        let index = position(&value).context("highlights must contain positive integers")?;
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
        address,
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
        Self::load_recording(node, roots, order, None)
    }

    pub(super) fn load_recording(
        node: &Node,
        roots: Vec<source::SourceRoot>,
        order: usize,
        history: Option<&super::diagnostics::History>,
    ) -> Result<Self> {
        Self::load_stored(node, roots, order, history, super::storage::Store::memory())
    }

    pub(super) fn load_stored(
        node: &Node,
        roots: Vec<source::SourceRoot>,
        order: usize,
        history: Option<&super::diagnostics::History>,
        storage: super::storage::Store,
    ) -> Result<Self> {
        let started = Instant::now();
        let mut plugin = Self::load_with(node, roots, order, || {
            let vm = lua::restricted()?;
            super::storage::attach(&vm, storage);
            lua::reset_budget(&vm)?;
            if matches!(node.source, super::Source::Local(_)) {
                super::exposed::prepare(&vm)?;
            }
            if let Some(history) = history {
                history.attach(&vm, &node.name);
            }
            Ok(vm)
        })?;
        // Draft and reader VMs use load_with directly. They parse the same
        // declarations but never activate hooks or participate in transfers.
        plugin.lifecycle_enabled = true;
        plugin.lifecycle_load()?;
        super::storage::bind(&plugin);
        plugin.elapsed = started.elapsed();
        Ok(plugin)
    }

    pub(super) fn load_with(
        node: &Node,
        roots: Vec<source::SourceRoot>,
        order: usize,
        create_vm: impl FnOnce() -> Result<Lua>,
    ) -> Result<Self> {
        let started = Instant::now();
        let lua = create_vm()?;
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
            previews: super::Access::new(node, &root),
            name: node.name.clone(),
            registrations,
            elapsed: started.elapsed(),
            order,
            lifecycle_enabled: false,
        })
    }

    #[cfg(test)]
    pub fn invoke(&self, callback: &Callback) -> Result<Option<Pending>> {
        self.invoke_with(callback, ())
    }

    pub(super) fn invoke_with(
        &self,
        callback: &Callback,
        args: impl mlua::IntoLuaMulti,
    ) -> Result<Option<Pending>> {
        lua::reset_budget(&self.lua)?;
        self.lua.set_app_data(None::<Pending>);
        self.lua.set_app_data(buffers::Declarations::default());
        let result = super::storage::run(&self.lua, None, || callback.function.call::<()>(args));
        self.lua.remove_app_data::<buffers::Declarations>();
        let request = self.lua.remove_app_data::<Option<Pending>>().flatten();
        result?;
        lua::check_budget(&self.lua)?;
        ensure!(
            request.is_none() || !super::dashboard::requested(&self.lua),
            "cannot combine a dashboard action with another view request"
        );
        if let Some(Pending::Show(name)) = &request {
            // Validate while failures still use the invoking command's
            // diagnostic policy. Even the requested name can be private.
            ensure!(
                self.registrations.views.contains_key(name),
                "unknown view {name}"
            );
        }
        Ok(request)
    }

    pub fn event(&self, callback: &Callback, row: Option<&Summary>) -> Result<()> {
        lua::reset_budget(&self.lua)?;
        let summary = self.summary(row)?;
        super::storage::run(&self.lua, None, || callback.function.call::<()>(summary))?;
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

    pub(super) fn pane_threads(&self, rows: &[Summary]) -> Result<Table> {
        let threads = self.lua.create_table()?;
        for (i, row) in rows.iter().enumerate() {
            let summary = self.summary(Some(row))?;
            let table = summary.as_table().context("missing thread summary")?;
            table.raw_set("workspace_name", row.workspace_name.as_str())?;
            if row.online && self.previews.granted() {
                super::payload::observe(self, row);
                table.raw_set("last_user_message", row.last_user_message.as_deref())?;
                table.raw_set("last_agent_message", row.last_agent_message.as_deref())?;
            }
            threads.raw_set(i + 1, summary)?;
            lua::check_budget(&self.lua)?;
        }
        Ok(threads)
    }

    pub fn pick(&self, items: &Callback, rows: Candidates, query: &str) -> Result<Vec<PickerRow>> {
        lua::reset_budget(&self.lua)?;
        if !query.is_empty() {
            super::diagnostics::mark_input(&self.lua);
        }
        let input = match rows {
            Candidates::Tabs(tabs) => self.lua.to_value(tabs)?,
            Candidates::Threads(rows) | Candidates::Custom(rows) => {
                Value::Table(self.pane_threads(rows)?)
            }
        };
        let result = items.function.call::<Value>((input, plain(query)))?;
        lua::check_budget(&self.lua)?;
        let entries = array(result, rows.limit())?;
        let mut seen = HashSet::new();
        let mut selected = Vec::new();
        // A Lua table can repeat references to the same strings and tables.
        // Bound the expanded result separately from the VM's memory limit.
        let mut remaining = 2 * 1024 * 1024usize;
        for (i, item) in entries.iter().enumerate() {
            let row = picker_row(item, rows).with_context(|| format!("item {}", i + 1))?;
            ensure!(
                seen.insert(row.address.clone()),
                "item {}: duplicate {}",
                i + 1,
                rows.identity_kind()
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
