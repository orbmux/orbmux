//! Lua handles carry only a nonce. The host lends the authorized snapshot to
//! one foreground callback and checks the result again before committing it.
use super::{
    api::MAX_STRING_BYTES,
    config,
    drafts::{Input, Output},
};
use crate::editor::composer::valid_range;
use anyhow::{Result, ensure};
use mlua::{
    AppDataRefMut, Error, IntoLuaMulti, Lua, MultiValue, Table, UserData, UserDataMethods, Value,
};
use std::{ops::Range, sync::atomic::Ordering};
use uuid::Uuid;

#[cfg(test)]
mod tests;

const MAX_EDITS: usize = 64;

struct Invocation {
    id: Uuid,
    input: Input,
    output: Output,
    remaining_bytes: usize,
}

struct Handle(Uuid);

pub(super) fn install(lua: &Lua, orb: &Table) -> Result<()> {
    let draft = lua.create_table()?;
    draft.set(
        "current",
        lua.create_function(|lua, args: MultiValue| {
            super::deny_debug(lua)?;
            let Some(call) = lua.app_data_ref::<Invocation>() else {
                return denied(lua);
            };
            if !call.input.valid.load(Ordering::Acquire) {
                return Err(stale());
            }
            if call.input.text.is_none() && !call.input.edit && !call.input.submit {
                return denied(lua);
            }
            no_args(&args)?;
            Handle(call.id).into_lua_multi(lua)
        })?,
    )?;
    orb.set("draft", draft)?;
    Ok(())
}

pub(super) fn run(
    lua: &Lua,
    input: Input,
    callback: impl FnOnce() -> Result<()>,
) -> Result<Output> {
    struct EndInvocation<'a>(&'a Lua);
    impl Drop for EndInvocation<'_> {
        fn drop(&mut self) {
            self.0.remove_app_data::<Invocation>();
        }
    }

    ensure!(input.valid.load(Ordering::Acquire), "stale draft handle");
    ensure!(
        lua.app_data_ref::<Invocation>().is_none(),
        "nested draft invocation"
    );
    lua.set_app_data(Invocation {
        id: Uuid::new_v4(),
        input,
        output: Output::default(),
        remaining_bytes: MAX_STRING_BYTES,
    });
    let _end = EndInvocation(lua);
    // Lua can put the entire draft in an error or traceback.
    ensure!(callback().is_ok(), "draft callback failed");
    let mut call = lua
        .app_data_mut::<Invocation>()
        .expect("active draft invocation");
    ensure!(
        call.input.valid.load(Ordering::Acquire),
        "stale draft handle"
    );
    Ok(std::mem::take(&mut call.output))
}

fn denied(lua: &Lua) -> mlua::Result<MultiValue> {
    (Value::Nil, "draft access denied").into_lua_multi(lua)
}

fn stale() -> Error {
    Error::runtime("stale draft handle")
}

fn invalid() -> Error {
    Error::runtime("invalid draft operation")
}

fn no_args(args: &MultiValue) -> mlua::Result<()> {
    if !args.is_empty() {
        return Err(invalid());
    }
    Ok(())
}

fn offset(value: &Value) -> mlua::Result<usize> {
    value
        .as_integer()
        .and_then(|i| usize::try_from(i).ok())
        .ok_or_else(invalid)
}

impl Handle {
    fn active<'a>(&self, lua: &'a Lua) -> mlua::Result<AppDataRefMut<'a, Invocation>> {
        super::deny_debug(lua)?;
        lua.app_data_mut::<Invocation>()
            .filter(|call| call.id == self.0 && call.input.valid.load(Ordering::Acquire))
            .ok_or_else(stale)
    }
}

impl Invocation {
    fn range(&self, first: &Value, last: &Value) -> mlua::Result<Range<usize>> {
        let range = offset(first)?..offset(last)?;
        // Write-only callers have no snapshot. The editor will validate all
        // boundaries against the original revision after the callback returns.
        if range.start > range.end
            || self
                .input
                .text
                .as_deref()
                .is_some_and(|s| !valid_range(s, &range))
        {
            return Err(invalid());
        }
        Ok(range)
    }

    fn replace(&mut self, first: &Value, last: &Value, text: &Value) -> mlua::Result<()> {
        let range = self.range(first, last)?;
        let text = text.as_string().ok_or_else(invalid)?;
        let edits = &mut self.output.edits;
        if self.output.submit
            || self.output.selection.is_some()
            || edits.len() >= MAX_EDITS
            || text.as_bytes().len() > self.remaining_bytes
        {
            return Err(invalid());
        }
        let index = edits.partition_point(|(previous, _)| previous.start < range.start);
        if index > 0 && edits[index - 1].0.end > range.start
            || edits
                .get(index)
                .is_some_and(|(next, _)| next.start == range.start || next.start < range.end)
        {
            return Err(invalid());
        }
        let text = text.to_str().map_err(|_| invalid())?;
        self.remaining_bytes -= text.len();
        edits.insert(
            index,
            (range, text.replace("\r\n", "\n").replace('\r', "\n")),
        );
        Ok(())
    }

    fn batch(&mut self, table: &Table) -> mlua::Result<()> {
        let len = table.raw_len();
        // Lua's length operator does not detect holes or non-array keys.
        if len == 0
            || len > MAX_EDITS - self.output.edits.len()
            || config::fields(table, &[], len as i64).ok() != Some(len)
        {
            return Err(invalid());
        }
        // A caught argument or overlap failure must leave the preceding
        // operations and the byte budget exactly as they were.
        let before = self.output.edits.clone();
        let remaining = self.remaining_bytes;
        let result = (1..=len).try_for_each(|i| {
            let entry: Table = table.raw_get(i)?;
            config::fields(&entry, &["start", "finish", "text"], 0).map_err(|_| invalid())?;
            self.replace(
                &entry.raw_get("start")?,
                &entry.raw_get("finish")?,
                &entry.raw_get("text")?,
            )
        });
        if result.is_err() {
            self.output.edits = before;
            self.remaining_bytes = remaining;
        }
        result
    }
}

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("read", |lua, this, mut args: MultiValue| {
            let call = this.active(lua)?;
            let Some(text) = &call.input.text else {
                return denied(lua);
            };
            let range = match args.make_contiguous() {
                [] => 0..text.len(),
                [first, last] => call.range(first, last)?,
                _ => return Err(invalid()),
            };
            if range.len() > MAX_STRING_BYTES {
                return Err(invalid());
            }
            lua.create_string(&text[range])?.into_lua_multi(lua)
        });
        methods.add_method("selection", |lua, this, args: MultiValue| {
            let call = this.active(lua)?;
            let (Some(_), Some(range)) = (&call.input.text, &call.input.selection) else {
                return denied(lua);
            };
            no_args(&args)?;
            (range.start, range.end).into_lua_multi(lua)
        });
        methods.add_method("select", |lua, this, mut args: MultiValue| {
            let mut call = this.active(lua)?;
            if !call.input.edit {
                return denied(lua);
            }
            let [first, last] = args.make_contiguous() else {
                return Err(invalid());
            };
            if call.output.submit || !call.output.edits.is_empty() {
                return Err(invalid());
            }
            call.output.selection = Some(call.range(first, last)?);
            true.into_lua_multi(lua)
        });
        for name in ["replace", "insert", "edit"] {
            methods.add_method(name, move |lua, this, mut args: MultiValue| {
                let mut call = this.active(lua)?;
                if !call.input.edit {
                    return denied(lua);
                }
                match (name, args.make_contiguous()) {
                    ("replace", [first, last, text]) => call.replace(first, last, text)?,
                    ("insert", [at, text]) => call.replace(at, at, text)?,
                    ("edit", [Value::Table(batch)]) => call.batch(batch)?,
                    _ => return Err(invalid()),
                }
                true.into_lua_multi(lua)
            });
        }
        methods.add_method("submit", |lua, this, args: MultiValue| {
            let mut call = this.active(lua)?;
            if !call.input.submit {
                return denied(lua);
            }
            no_args(&args)?;
            if call.output.submit
                || call.output.selection.is_some()
                || !call.output.edits.is_empty()
            {
                return Err(invalid());
            }
            call.output.submit = true;
            true.into_lua_multi(lua)
        });
    }
}
