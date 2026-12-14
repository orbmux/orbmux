//! Shared restrictions for configuration and each isolated plugin VM.
use anyhow::{Result, ensure};
use mlua::{Chunk, ChunkMode, HookTriggers, Lua, LuaOptions, StdLib, Table, Value, VmState};
use std::path::Path;
use std::time::{Duration, Instant};

struct Deadline(Instant);

pub fn reset_budget(lua: &Lua) -> Result<()> {
    lua.set_app_data(Deadline(Instant::now() + Duration::from_millis(100)));
    Ok(())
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
    reset_budget(&lua)?;
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(10_000),
        |lua, _| {
            check_budget(lua).map_err(mlua::Error::external)?;
            Ok(VmState::Continue)
        },
    )?;
    Ok(lua)
}

pub fn load<'a>(lua: &Lua, source: &'a [u8], path: &Path) -> Chunk<'a> {
    lua.load(source)
        .set_name(format!("@{}", path.display()))
        .set_mode(ChunkMode::Text)
}
