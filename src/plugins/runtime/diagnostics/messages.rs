//! A client snapshot is independent of the lifetime of the reporting VM.
//! Only host-generated failure metadata and deliberate public logs enter it.
use super::super::{Plugin, Runtime, api, payload, plain};
use mlua::{Lua, MultiValue, Table};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

const TOTAL: usize = 128;
const PER_OWNER: usize = 32;

#[derive(Clone, Debug)]
pub struct Message {
    pub owner: String,
    pub level: String,
    pub source: String,
    pub text: String,
}

#[derive(Default, Clone)]
pub(crate) struct History(Arc<Mutex<VecDeque<Message>>>);

impl Runtime {
    pub fn messages(&self) -> Vec<Message> {
        self.errors.messages.snapshot()
    }
}

impl History {
    pub fn snapshot(&self) -> Vec<Message> {
        self.0.lock().unwrap().iter().cloned().collect()
    }

    fn push(&self, owner: &str, level: &'static str, source: &str, text: &str) {
        let row = Message {
            owner: plain(owner),
            level: level.into(),
            source: plain(source),
            text: plain(text),
        };
        let mut history = self.0.lock().unwrap();
        // One noisy status line cannot displace every other plugin's errors.
        if let Some((index, _)) = history
            .iter()
            .enumerate()
            .filter(|(_, m)| m.owner == row.owner)
            .nth(PER_OWNER - 1)
        {
            history.remove(index);
        }
        history.push_front(row);
        history.truncate(TOTAL);
    }

    pub fn reload(&self, owner: &str, ok: bool) {
        if ok {
            self.push(owner, "info", "reload", "Reloaded");
        } else {
            self.push(owner, "error", "reload", "Reload failed");
        }
    }

    pub fn failure(&self, owner: &str, source: &'static str, text: &'static str) {
        self.push(owner, "error", source, text);
    }

    pub(super) fn callback(&self, plugin: &Plugin, label: &str, callback: &api::Callback) {
        if restricted(&plugin.lua) || plugin.previews.retired() {
            self.failure(&plugin.name, "callback", "Private callback failed");
            return;
        }
        // Never parse a location from the error. Lua can forge the entire traceback.
        let info = callback.function.info();
        let source = location(info.source.as_deref(), info.line_defined)
            .or_else(|| callback.registration.clone())
            .unwrap_or_else(|| "callback".into());
        self.push(
            &plugin.name,
            "error",
            &source,
            &format!("Callback failed · {label}"),
        );
    }

    // Only ordinary client instances receive this sink. Draft and reader VMs,
    // validation runs and fixtures still accept the API but have no output.
    pub fn attach(&self, lua: &Lua, owner: &str) {
        lua.set_app_data(Logger {
            history: self.clone(),
            owner: owner.to_owned(),
        });
    }
}

struct Logger {
    history: History,
    owner: String,
}

// The VM may retain text across callbacks, in module state or in a closure.
// This flag does not change ordinary editing or excerpt authorization.
struct ReceivedInput;

pub(crate) fn mark_input(lua: &Lua) {
    super::super::debug::invalidate(lua);
    lua.set_app_data(ReceivedInput);
}

pub(crate) fn private_input(lua: &Lua) -> bool {
    payload::private_lua(lua) || lua.app_data_ref::<ReceivedInput>().is_some()
}

// Unlike reading a draft or search query, evaluating live code must not
// revoke the operator's own console. Both can leave values in a closure.
pub(crate) fn restricted(lua: &Lua) -> bool {
    private_input(lua) || super::super::debug::evaluated(lua)
}

fn location(source: Option<&str>, line: Option<usize>) -> Option<String> {
    let path = source?.strip_prefix('@')?;
    Some(format!("{path}:{}", line?))
}

pub(crate) fn install(lua: &Lua, orb: &Table) -> mlua::Result<()> {
    let log = lua.create_table()?;
    for level in ["debug", "info", "warn", "error"] {
        log.set(
            level,
            lua.create_function(move |lua, mut args: MultiValue| {
                super::super::deny_debug(lua)?;
                let [value] = args.make_contiguous() else {
                    return Err(mlua::Error::runtime("orb.log expects one string"));
                };
                let text = api::text(value).map_err(mlua::Error::external)?;
                if !restricted(lua)
                    && let Some(sink) = lua.app_data_ref::<Logger>()
                {
                    let source = lua
                        .inspect_stack(1, |frame| {
                            location(frame.source().source.as_deref(), frame.current_line())
                        })
                        .flatten()
                        .unwrap_or_else(|| "lua".into());
                    sink.history.push(&sink.owner, level, &source, &text);
                }
                Ok(())
            })?,
        )?;
    }
    orb.set("log", log)
}
