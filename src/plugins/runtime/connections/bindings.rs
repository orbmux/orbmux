//! Lua declarations stay in their owner VM. Calls enqueue copies of plain data.
use super::{Callback, Exports, Message, Outbox, config, payload};
use anyhow::{Context, Result, ensure};
use mlua::{Lua, Table, Value};

pub(in crate::plugins::runtime) fn event_name(name: &str) -> Result<()> {
    if config::event(name).is_ok()
        || matches!(
            name,
            "ThreadSelected" | "WindowFocused" | "BufferChanged" | "OrbAttached"
        )
    {
        return Ok(());
    }
    let (owner, topic) = name.rsplit_once(':').context("unknown event")?;
    ensure!(
        !owner.is_empty() && owner.len() <= 255 && !owner.contains(char::is_control),
        "invalid namespace"
    );
    config::command_name(topic)
}

pub(in crate::plugins::runtime) fn install(lua: &Lua, orb: &Table) -> mlua::Result<()> {
    orb.set(
        "export",
        lua.create_function(|lua, (name, f): (String, Callback)| {
            super::super::deny_debug(lua)?;
            config::command_name(&name).map_err(mlua::Error::external)?;
            let mut exports = lua
                .app_data_mut::<Exports>()
                .ok_or_else(|| mlua::Error::runtime("export requires a dashboard factory"))?;
            if exports.len() >= 64 || exports.contains_key(&name) {
                return Err(mlua::Error::runtime("duplicate or excessive exports"));
            }
            exports.insert(name, f);
            Ok(())
        })?,
    )?;
    orb.set(
        "emit",
        lua.create_function(|lua, (name, data): (String, Value)| {
            super::super::deny_debug(lua)?;
            let mut out = lua
                .app_data_mut::<Outbox>()
                .ok_or_else(|| mlua::Error::runtime("emit requires a connected callback"))?;
            if name.rsplit_once(':').is_none_or(|(owner, topic)| {
                owner != out.owner || config::command_name(topic).is_err()
            }) {
                return Err(mlua::Error::runtime(
                    "emit requires the plugin's own namespace",
                ));
            }
            out.push(Message::Emit(
                name,
                payload::copy(data).map_err(mlua::Error::external)?,
            ))
        })?,
    )?;
    orb.set(
        "call",
        lua.create_function(
            |lua, (window, op, data, reply): (String, String, Value, Option<Callback>)| {
                super::super::deny_debug(lua)?;
                config::dashboard_name(&window).map_err(mlua::Error::external)?;
                config::command_name(&op).map_err(mlua::Error::external)?;
                let mut out = lua
                    .app_data_mut::<Outbox>()
                    .ok_or_else(|| mlua::Error::runtime("call requires a connected callback"))?;
                out.push(Message::Call(
                    window,
                    op,
                    payload::copy(data).map_err(mlua::Error::external)?,
                    reply,
                ))
            },
        )?,
    )?;
    Ok(())
}
