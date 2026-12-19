//! Lua declares a view during one invocation. Rust keeps the actual document
//! in the client. A retained userdata never owns text or a callback.
use super::{
    Callbacks, Source,
    api::{self, Callback, Request, View},
    config, lua,
};
use anyhow::{Context, Result, ensure};
use mlua::{AnyUserData, FromLua, Lua, LuaSerdeExt, Table, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug)]
pub struct BufferSpec {
    pub owner: String,
    pub source: Source,
    pub name: String,
    pub editable: bool,
    pub render: bool,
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
    pub editable: bool,
    pub text: String,
    pub render: Option<Callback>,
    mappings: BTreeMap<char, (Callback, String)>,
}

impl Declaration {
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
        .context("only commands and keys can declare buffers")?;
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
        .context("only commands and keys can declare buffers")?;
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
            text,
            editable,
            render: None,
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
        ensure!(d.editable, "read-only buffer");
        ensure!(d.mappings.len() < 64, "too many buffer mappings");
        ensure!(!d.mappings.contains_key(&key), "duplicate buffer mapping");
        d.mappings.insert(key, (callback, desc));
        Ok(())
    })
}

pub(super) fn install(lua: &Lua, orb: &Table) -> mlua::Result<()> {
    let buf = lua.create_table()?;
    buf.set(
        "get_or_create",
        lua.create_function(|lua, (name, opts): (Value, Option<Table>)| {
            declare(lua, name, opts).map_err(mlua::Error::external)
        })?,
    )?;
    orb.set("buf", buf)?;
    let view = lua.create_table()?;
    view.set(
        "open",
        lua.create_function(|lua, (handle, opts): (AnyUserData, Option<Table>)| {
            let mut declaration = with_handle(lua, handle, |slot| Ok(slot.take().unwrap()))
                .map_err(mlua::Error::external)?;
            if let Some(opts) = opts {
                config::fields(&opts, &["render"], 0).map_err(mlua::Error::external)?;
                declaration.render = opts.raw_get("render")?;
            }
            api::request(lua, Request::Open(View::Buffer(declaration)))
        })?,
    )?;
    orb.set("view", view)
}

impl Callbacks<'_> {
    pub fn buffer_key(&self, decl: &Declaration, input: &BufferKey) -> Result<Option<String>> {
        ensure!(
            input.line.len() <= BufferKey::MAX_LINE,
            "line too large for Lua"
        );
        let (callback, _) = decl
            .mappings
            .get(&input.key)
            .context("unmapped buffer key")?;
        let lua = &self.plugin.lua;
        let run = || -> Result<Option<String>> {
            lua::reset_budget(lua)?;
            let result = callback.function.call::<Value>(lua.to_value(input)?)?;
            lua::check_budget(lua)?;
            match result {
                Value::Nil => Ok(None),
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
