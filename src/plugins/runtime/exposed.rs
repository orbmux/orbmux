//! An operator's chunk runs in a fresh restricted VM, never in the plugin's
//! global environment. Only named, bounded data and explicit calls cross over.
mod mirror;
#[cfg(test)]
mod tests;

use super::{api::Registrations, deny_debug, lua, payload};
use crate::plugins::console::{Evaluator, Output, failure};
use anyhow::{Result, ensure};
use mirror::Mirror;
use mlua::{Error, Function, Lua, MultiValue, Table, Value};
use std::cell::RefCell;

#[derive(Clone)]
struct Exports {
    state: Table,
    functions: Vec<(String, Function)>,
}

struct Switch(Table);

pub(super) fn prepare(lua: &Lua) -> Result<()> {
    let switch = lua.create_table_with_capacity(1, 0)?;
    switch.raw_set(1, false)?;
    crate::plugins::console::guard_natives(lua, Some(&switch))?;
    lua.set_app_data(Switch(switch));
    Ok(())
}

pub(super) fn active(lua: &Lua) -> bool {
    lua.app_data_ref::<Switch>()
        .is_some_and(|switch| switch.0.raw_get(1).unwrap_or(true))
}

pub(super) fn available(lua: &Lua) -> bool {
    lua.app_data_ref::<Exports>().is_some()
}

pub(super) fn install(lua: &Lua, orb: &Table) -> Result<()> {
    let dev = lua.create_table()?;
    dev.set(
        "expose",
        lua.create_function(|lua, (table, extra): (Table, MultiValue)| {
            deny_debug(lua)?;
            if !extra.is_empty() || lua.app_data_ref::<Registrations>().is_none() {
                return Err(Error::runtime(
                    "expected orb.dev.expose(exports) during registration",
                ));
            }
            if available(lua) {
                return Err(Error::runtime("duplicate orb.dev.expose declaration"));
            }
            let exports = declare(lua, table).map_err(Error::external)?;
            lua.set_app_data(exports);
            Ok(())
        })?,
    )?;
    orb.set("dev", dev)?;
    Ok(())
}

fn identifier(name: &str) -> bool {
    const RESERVED: &str = "
        and break do else elseif end false for function if in local nil not or repeat return then true until while
        _G _VERSION assert error ipairs next pairs select tonumber tostring type unpack math table string print
        require debug orb";
    name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && !RESERVED
            .split_ascii_whitespace()
            .any(|reserved| reserved == name)
}

fn declare(lua: &Lua, values: Table) -> Result<Exports> {
    let mut exports = Exports {
        state: lua.create_table()?,
        functions: vec![],
    };
    ensure!(
        values.metatable().is_none() && !values.is_empty(),
        "expected a nonempty plain export table"
    );
    for (i, pair) in values.pairs::<Value, Value>().enumerate() {
        ensure!(i < 32, "at most 32 live exports");
        let (key, value) = pair?;
        let Value::String(key) = key else {
            anyhow::bail!("expected an export name")
        };
        ensure!(
            key.as_bytes().len() <= 64 && identifier(&key.to_str()?),
            "invalid or reserved export name"
        );
        match value {
            Value::Table(t) => exports.state.raw_set(key, t)?,
            Value::Function(f) if f.info().what == "Lua" => {
                exports.functions.push((key.to_str()?.to_owned(), f))
            }
            _ => anyhow::bail!("expected a plain table or a Lua function"),
        }
    }
    // Snapshot the names, not the table contents. Revalidate live contents
    // on every crossing because plugin code can replace a field at any time.
    payload::copy(Value::Table(exports.state.clone()))?;
    Ok(exports)
}

pub(super) fn evaluate(lua: &Lua, source: &str) -> Output {
    let Some(exports) = lua.app_data_ref::<Exports>().map(|exports| exports.clone()) else {
        return failure("No live exports");
    };
    let Some(switch) = lua.app_data_ref::<Switch>().map(|switch| switch.0.clone()) else {
        return failure("Live evaluation disabled");
    };
    if switch.raw_set(1, true).is_err() {
        return failure("Live evaluation unavailable");
    }
    let result = crate::plugins::console::console_hook(lua)
        .map_err(anyhow::Error::from)
        .and_then(|_| run(lua, &exports, source));
    // Installing a hook can itself invoke a protected C call in mlua.
    // Preserve the expired result but allow the host to leave debug mode.
    let expired = lua::check_budget(lua).is_err();
    lua::budget_from(lua, std::time::Instant::now());
    let restore = lua::restore_hook(lua);
    if switch.raw_set(1, false).is_err() || restore.is_err() {
        return failure("Live evaluation unavailable");
    }
    if expired {
        return failure("Lua execution exceeded 100 ms");
    }
    match result {
        Ok(out) => out,
        Err(_) => failure("Live evaluation requires bounded plain data"),
    }
}

// The worker also revalidates the full source approval and generation on
// return. Stop between operations if a concurrent grant change is visible.
fn check_target(lua: &Lua) -> mlua::Result<()> {
    if lua
        .app_data_ref::<super::debug::Target>()
        .is_some_and(|target| !target.valid())
    {
        return Err(Error::runtime("Live console expired"));
    }
    Ok(())
}

fn run(live: &Lua, exports: &Exports, source: &str) -> Result<Output> {
    lua::reset_budget(live)?;
    let mut evaluator = Evaluator::new()?;
    let vm = evaluator.vm().clone();
    let mirror = RefCell::new(Mirror::new(&vm, &exports.state)?);
    let names = vm.globals();
    names.raw_set("_G", Value::Nil)?;
    names.raw_set("orb", Value::Nil)?;
    for item in mirror.borrow().tables().pairs::<Value, Value>() {
        let (key, value) = item?;
        names.raw_set(key, value)?;
    }
    // A read-only global namespace avoids silently shadowing the live name
    // when an operator meant to change a field. Locals last for one chunk.
    let env = vm.create_table()?;
    let meta = vm.create_table()?;
    meta.set("__index", names.clone())?;
    meta.set(
        "__newindex",
        vm.create_function(|_, (): ()| -> mlua::Result<()> {
            Err(Error::runtime(
                "change an exported field or use a local variable",
            ))
        })?,
    )?;
    env.set_metatable(Some(meta))?;
    vm.set_globals(env)?;
    let out = vm.scope(|scope| {
        for (name, function) in &exports.functions {
            let mirror = &mirror;
            let wrapper = scope.create_function(move |vm, args: MultiValue| {
                let args = mirror::arguments(live, args)?;
                mirror.borrow_mut().commit(live)?;
                check_target(live)?;
                let result = function.call::<MultiValue>(args).map_err(|_| {
                    Error::runtime("Live function failed or requested a protected action")
                })?;
                check_target(live)?;
                mirror.borrow_mut().refresh(vm)?;
                mirror::arguments(vm, result)
            })?;
            names.raw_set(name.as_str(), wrapper)?;
        }
        Ok(evaluator.evaluate(source, Default::default()))
    })?;
    lua::check_budget(live)?;
    if !out.failed {
        mirror.borrow_mut().commit(live)?;
    }
    Ok(out)
}
