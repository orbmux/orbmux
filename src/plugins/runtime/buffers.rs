//! Lua declares a view during one invocation. Rust keeps the actual document
//! in the client. A retained userdata never owns text or a callback.
use super::dashboard::panels::Panels;
use super::{
    Callbacks, Source,
    api::{self, Callback, Request, View},
    config, lua,
};
use anyhow::{Context, Result, ensure};
use mlua::{AnyUserData, FromLua, Lua, LuaSerdeExt, Table, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

#[cfg(test)]
mod named_tests;

#[derive(Debug)]
pub struct BufferSpec {
    pub owner: String,
    pub source: Source,
    pub name: String,
    pub editable: bool,
    pub render: bool,
    pub regions: bool,
    pub threads: bool,
    pub filter: bool,
    pub panels: Option<Box<Panels>>,
    pub text: String,
    pub mappings: BTreeMap<char, String>,
}

#[derive(serde::Serialize)]
pub struct BufferKey {
    #[serde(skip)]
    pub key: char,
    #[serde(skip)]
    pub revision: u64,
    pub row: usize,
    pub column: usize,
    pub line: String,
}

impl BufferKey {
    pub const MAX_LINE: usize = api::MAX_STRING_BYTES;
}

pub(super) struct Declaration {
    pub name: String,
    // Names and local descriptions can be computed from a previous private read.
    pub public_labels: bool,
    pub factory: Option<String>,
    pub view_id: Option<Uuid>,
    pub editable: bool,
    pub text: String,
    pub render: Option<Callback>,
    pub regions: Option<Callback>,
    pub threads: bool,
    pub filter: bool,
    pub panels: Option<Box<Panels>>,
    pub exports: super::connections::Exports,
    mappings: BTreeMap<char, (Callback, String)>,
}

impl Declaration {
    /// Resolve against the original table in one pass so swaps and aliases
    /// are independent of Lua iteration order. Only replace local mappings.
    pub(super) fn styled(mut self, styles: &config::Styles, slot: Option<&str>) -> Result<Self> {
        let Some(style) = styles.home(slot).filter(|s| !s.keys.is_empty()) else {
            return Ok(self);
        };
        let origin = || format!("init.lua plug.style {} keys", slot.unwrap_or("dashboard"));
        if let Some(panels) = &mut self.panels {
            panels.remap(&style.keys).with_context(origin)?;
        } else {
            let original = self.mappings.clone();
            for (&key, &binding) in &style.keys {
                ensure!(
                    !(self.filter && key == '/'),
                    "{}: reserved filter key /",
                    origin()
                );
                let target = binding.unwrap_or(key);
                let callback = original
                    .get(&target)
                    .with_context(|| format!("{}: unknown mapping {target} for {key}", origin()))?;
                if binding.is_some() {
                    self.mappings.insert(key, callback.clone());
                } else {
                    self.mappings.remove(&key);
                }
            }
            ensure!(
                self.mappings.len() <= 64,
                "{}: too many buffer mappings",
                origin()
            );
        }
        Ok(self)
    }

    pub fn mapping(&self, key: char) -> Result<&Callback> {
        self.mappings
            .get(&key)
            .map(|(callback, _)| callback)
            .context("unmapped buffer key")
    }

    pub fn descriptions(&self) -> BTreeMap<char, String> {
        self.mappings
            .iter()
            .map(|(&key, (_, desc))| (key, desc.clone()))
            .collect()
    }
}

#[derive(Default)]
pub(super) struct Declarations(Vec<(Uuid, Option<Declaration>)>);

struct Handle(Uuid);
impl mlua::UserData for Handle {}

fn with_handle<T>(
    lua: &Lua,
    handle: AnyUserData,
    f: impl FnOnce(&mut Option<Declaration>) -> Result<T>,
) -> Result<T> {
    let id = handle
        .borrow::<Handle>()
        .context("expected a buffer handle")?
        .0;
    let mut pending = lua
        .app_data_mut::<Declarations>()
        .context("only commands, keys or view factories can declare buffers")?;
    let (_, slot) = pending
        .0
        .iter_mut()
        .find(|(key, _)| *key == id)
        .context("expired buffer handle")?;
    ensure!(slot.is_some(), "buffer already opened");
    f(slot)
}

fn declare(lua: &Lua, name: Value, opts: Option<Table>) -> Result<Handle> {
    let name = api::text(&name)?;
    ensure!(
        !name.trim().is_empty() && name.len() <= 128 && !name.contains(char::is_control),
        "invalid buffer name"
    );
    let (text, editable) = if let Some(opts) = opts {
        config::fields(&opts, &["editable", "text"], 0)?;
        let editable = match opts.raw_get("editable")? {
            Value::Nil => true,
            Value::Boolean(value) => value,
            _ => anyhow::bail!("editable must be a boolean"),
        };
        let text = match opts.raw_get("text")? {
            Value::Nil => String::new(),
            value => api::text(&value)?.replace("\r\n", "\n").replace('\r', "\n"),
        };
        (text, editable)
    } else {
        (String::new(), true)
    };
    let mut pending = lua
        .app_data_mut::<Declarations>()
        .context("only commands, keys or view factories can declare buffers")?;
    if let Some((id, _)) = pending
        .0
        .iter()
        .find(|(_, d)| d.as_ref().is_some_and(|d| d.name == *name))
    {
        return Ok(Handle(*id));
    }
    ensure!(pending.0.len() < 8, "too many buffer declarations");
    let id = Uuid::new_v4();
    pending.0.push((
        id,
        Some(Declaration {
            name: name.to_string(),
            public_labels: !super::diagnostics::restricted(lua),
            factory: None,
            view_id: None,
            text,
            editable,
            render: None,
            regions: None,
            threads: false,
            filter: false,
            panels: None,
            exports: Default::default(),
            mappings: BTreeMap::new(),
        }),
    ));
    Ok(Handle(id))
}

pub(super) fn map(lua: &Lua, opts: &Table, lhs: &str, rhs: Value, desc: String) -> Result<()> {
    config::fields(opts, &["buffer", "desc"], 0)?;
    let key = lhs
        .parse::<char>()
        .context("expected one Normal mode character")?;
    ensure!(
        !key.is_control() && !matches!(key, 'q' | ':'),
        "reserved buffer key"
    );
    let callback = Callback::from_lua(rhs, lua).context("expected a buffer callback")?;
    with_handle(lua, opts.raw_get("buffer")?, |slot| {
        let d = slot.as_mut().unwrap();
        // The view mode is chosen later, when the handle is opened.
        ensure!(d.mappings.len() < 64, "too many buffer mappings");
        ensure!(!d.mappings.contains_key(&key), "duplicate buffer mapping");
        d.mappings.insert(key, (callback, desc));
        Ok(())
    })
}

// A mount survives a named reload and a placement move. Pane and panel IDs
// can change in either case and must never become Lua routing handles.
pub(super) struct ViewId(pub(super) Uuid);

pub(super) fn install(lua: &Lua, orb: &Table) -> mlua::Result<()> {
    let buf = lua.create_table()?;
    buf.set(
        "get_or_create",
        lua.create_function(|lua, (name, opts): (Value, Option<Table>)| {
            super::deny_debug(lua)?;
            declare(lua, name, opts).map_err(mlua::Error::external)
        })?,
    )?;
    orb.set("buf", buf)?;
    let view = lua.create_table()?;
    view.set(
        "id",
        lua.create_function(|lua, ()| {
            super::deny_debug(lua)?;
            lua.app_data_ref::<ViewId>()
                .map(|id| id.0.to_string())
                .ok_or_else(|| mlua::Error::runtime("orb.view.id() requires a view factory"))
        })?,
    )?;
    view.set(
        "open",
        lua.create_function(|lua, (handle, opts): (AnyUserData, Option<Table>)| {
            super::deny_debug(lua)?;
            let declaration = describe(lua, handle, opts, false)?;
            api::request(lua, Request::Open(View::Buffer(Box::new(declaration))))
        })?,
    )?;
    orb.set("view", view)
}

fn describe(
    lua: &Lua,
    handle: AnyUserData,
    opts: Option<Table>,
    home: bool,
) -> mlua::Result<Declaration> {
    let mut declaration =
        with_handle(lua, handle, |slot| Ok(slot.take().unwrap())).map_err(mlua::Error::external)?;
    if let Some(opts) = opts {
        config::fields(
            &opts,
            &["render", "regions", "threads", "filter", "panels"],
            0,
        )
        .map_err(mlua::Error::external)?;
        declaration.render = opts.raw_get("render")?;
        declaration.regions = opts.raw_get("regions")?;
        declaration.threads = match opts.raw_get("threads")? {
            Value::Nil => false,
            Value::Boolean(enabled) if declaration.regions.is_some() => enabled,
            Value::Boolean(_) => {
                return Err(mlua::Error::runtime("threads require regions"));
            }
            _ => return Err(mlua::Error::runtime("threads must be a boolean")),
        };
        declaration.filter = match opts.raw_get("filter")? {
            Value::Nil => false,
            Value::Boolean(enabled) if declaration.threads => enabled,
            Value::Boolean(_) => {
                return Err(mlua::Error::runtime("filter requires threads = true"));
            }
            _ => return Err(mlua::Error::runtime("filter must be a boolean")),
        };
        if let Some(factory) = opts.raw_get("panels")? {
            if !home || declaration.editable {
                return Err(mlua::Error::runtime("panels require a read-only dashboard"));
            }
            if declaration.render.is_some()
                || declaration.regions.is_some()
                || !declaration.mappings.is_empty()
                || !declaration.text.is_empty()
            {
                return Err(mlua::Error::runtime(
                    "cannot combine panels with other buffer content",
                ));
            }
            declaration.panels =
                Some(Panels::compile(lua, factory).map_err(mlua::Error::external)?);
        }
        if declaration.filter && declaration.mappings.contains_key(&'/') {
            return Err(mlua::Error::runtime("filter reserves /"));
        }
    }
    if declaration.regions.is_some() {
        if declaration.editable {
            return Err(mlua::Error::runtime("regions require a read-only buffer"));
        }
        if declaration.render.is_some() {
            return Err(mlua::Error::runtime("cannot combine render and regions"));
        }
    } else if !declaration.editable && !declaration.mappings.is_empty() {
        return Err(mlua::Error::runtime(
            "read-only buffer mappings require regions",
        ));
    }
    Ok(declaration)
}

impl Callbacks<'_> {
    pub fn named_view(&self, name: &str) -> Result<Declaration> {
        self.named_view_for(name, None)
    }

    pub(super) fn named_view_for(&self, name: &str, id: Option<Uuid>) -> Result<Declaration> {
        let p = self.plugin;
        let callback = p.registrations.views.get(name).with_context(|| {
            format!(
                "{} · close the view and retry or restore factory {name}",
                p.name
            )
        })?;
        let mut decl = self.factory(callback, false, id).map_err(|error| {
            self.errors
                .capture(p, &format!("view {name}"), callback, error, None)
        })?;
        decl.factory = Some(name.to_owned());
        Ok(decl)
    }

    pub fn dashboard(&self, name: &str) -> Result<Declaration> {
        self.dashboard_factory(name, false, None)
    }

    pub fn attachment_dashboard(&self, name: &str) -> Result<Declaration> {
        self.dashboard_factory(name, true, None)
    }

    pub(super) fn dashboard_factory(
        &self,
        name: &str,
        attachment: bool,
        id: Option<Uuid>,
    ) -> Result<Declaration> {
        let p = self.plugin;
        let callback = p
            .registrations
            .dashboards
            .get(name)
            .with_context(|| format!("{} did not register dashboard {name}", p.name))?;
        self.factory(callback, true, id).map_err(|error| {
            let error = if attachment {
                anyhow::anyhow!("OrbAttached factory failed")
            } else {
                error
            };
            self.errors
                .capture(p, &format!("dashboard {name}"), callback, error, None)
        })
    }

    fn factory(&self, callback: &Callback, home: bool, id: Option<Uuid>) -> Result<Declaration> {
        let lua = &self.plugin.lua;
        // A factory can declare a buffer and its local mappings, but has no
        // pending Request slot. Only the host decides where to mount it.
        lua::reset_budget(lua)?;
        let id = id.unwrap_or_else(Uuid::new_v4);
        lua.set_app_data(ViewId(id));
        lua.set_app_data(Declarations::default());
        if home {
            lua.set_app_data(super::connections::Exports::default());
        }
        let result = callback
            .function
            .call::<(AnyUserData, Option<Table>)>(())
            .and_then(|(handle, options)| describe(lua, handle, options, home));
        lua.remove_app_data::<ViewId>();
        lua.remove_app_data::<Declarations>();
        let exports = lua.remove_app_data::<super::connections::Exports>();
        let mut decl = result?;
        decl.view_id = Some(id);
        lua::check_budget(lua)?;
        if let Some(exports) = exports {
            decl.exports = exports;
        }
        Ok(decl)
    }

    pub fn buffer_key(&self, decl: &Declaration, input: &BufferKey) -> Result<Option<String>> {
        ensure!(decl.editable, "read-only buffer");
        ensure!(
            input.line.len() <= BufferKey::MAX_LINE,
            "line too large for Lua"
        );
        let callback = decl.mapping(input.key)?;
        let lua = &self.plugin.lua;
        let run = || -> Result<Option<String>> {
            lua::reset_budget(lua)?;
            if !input.line.is_empty() {
                super::diagnostics::mark_input(lua);
            }
            let input = lua.to_value(input)?;
            let result =
                super::storage::run(lua, decl.view_id, || callback.function.call::<Value>(input))?;
            lua::check_budget(lua)?;
            match result {
                Value::Nil => Ok(None),
                Value::Boolean(true) if super::dashboard::requested(lua) => Ok(None),
                value => Ok(Some(api::text(&value)?.to_string())),
            }
        };
        run().map_err(|error| {
            self.errors.capture(
                self.plugin,
                &format!("buffer key {}", input.key),
                callback,
                error,
                Some(&input.line),
            )
        })
    }
}
