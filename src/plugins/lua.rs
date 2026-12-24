//! Shared restrictions for configuration and each isolated plugin VM.
use anyhow::{Result, ensure};
use mlua::{Chunk, ChunkMode, HookTriggers, Lua, LuaOptions, StdLib, Table, Value, VmState};
use std::path::Path;
use std::time::{Duration, Instant};

struct Deadline(Instant);

pub fn reset_budget(lua: &Lua) -> Result<()> {
    budget_from(lua, Instant::now());
    Ok(())
}

// Connected callbacks share the start time of their originating UI event.
pub(super) fn budget_from(lua: &Lua, start: Instant) {
    lua.set_app_data(Deadline(start + Duration::from_millis(100)));
}

// Only bounded host I/O may pause the script clock. Keep all Lua time
// already consumed, even across a sequence of reads in one callback.
pub(super) fn host_call<T>(lua: &Lua, call: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = call();
    if let Some(mut deadline) = lua.app_data_mut::<Deadline>() {
        deadline.0 += start.elapsed();
    }
    result
}

pub fn check_budget(lua: &Lua) -> Result<()> {
    ensure!(
        lua.app_data_ref::<Deadline>()
            .is_some_and(|end| Instant::now() < end.0),
        "Lua execution exceeded 100 ms"
    );
    Ok(())
}

pub fn restricted() -> Result<Lua> {
    let lua = Lua::new_with(
        StdLib::TABLE | StdLib::STRING | StdLib::MATH,
        LuaOptions::default(),
    )?;
    lua.set_memory_limit(16 * 1024 * 1024)?;
    // Lua 5.1's base library includes file loaders, coroutines and protected
    // calls. A script must not be able to catch a timeout and keep running.
    let globals = lua.globals();
    for pair in globals.clone().pairs::<String, Value>() {
        let (name, _) = pair?;
        if !matches!(
            name.as_str(),
            "_G" | "_VERSION"
                | "assert"
                | "error"
                | "ipairs"
                | "next"
                | "pairs"
                | "select"
                | "tonumber"
                | "tostring"
                | "type"
                | "unpack"
                | "math"
                | "string"
                | "table"
        ) {
            globals.raw_set(name, Value::Nil)?;
        }
    }
    // Pattern matching can backtrack in C without ever reaching a Lua hook.
    let string = globals.get::<Table>("string")?;
    for name in ["dump", "find", "gfind", "gmatch", "gsub", "match"] {
        string.raw_set(name, Value::Nil)?;
    }
    // Both helpers loop in C. Bound their work even for an empty table or
    // string, which can otherwise bypass both the memory and instruction limits.
    lua.load(
        r#"
        local insert, rep = table.insert, string.rep
        local select, assert, type = select, assert, type
        table.insert = function(t, ...)
            if select('#', ...) == 2 then
                local i = ...
                assert(type(i) == "number" and i >= 1 and i <= #t + 1, "invalid position")
            end
            return insert(t, ...)
        end
        string.rep = function(s, n)
            assert(type(n) == "number" and n >= 0 and n <= 1048576, "invalid repeat count")
            return rep(s, n)
        end
    "#,
    )
    .set_mode(ChunkMode::Text)
    .exec()?;
    reset_budget(&lua)?;
    restore_hook(&lua)?;
    Ok(lua)
}

pub(super) fn restore_hook(lua: &Lua) -> mlua::Result<()> {
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(10_000),
        |lua, _| {
            check_budget(lua).map_err(mlua::Error::external)?;
            Ok(VmState::Continue)
        },
    )
}

pub fn load<'a>(lua: &Lua, source: &'a [u8], path: &Path) -> Chunk<'a> {
    lua.load(source)
        .set_name(format!("@{}", path.display()))
        .set_mode(ChunkMode::Text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_operations_reject_unbounded_loop_arguments() -> Result<()> {
        let lua = restricted()?;
        // Even a tiny table can make Lua 5.1's native insert loop arbitrarily
        // far before the head. Instruction hooks cannot preempt native code.
        assert!(lua.load("table.insert({}, -10, 'x')").exec().is_err());
        lua.load("local t = {}; table.insert(t, 'x'); table.insert(t, 1, 'y'); assert(table.concat(t) == 'yx' and string.rep(t[1], 2) == 'yy')").exec()?;
        Ok(())
    }

    #[test]
    fn empty_repeated_strings_still_have_a_count_limit() -> Result<()> {
        let lua = restricted()?;
        assert!(lua.load("string.rep('', 20000000)").exec().is_err());
        Ok(())
    }
}
