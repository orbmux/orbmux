//! Policies belong to a single client VM. Loading the same plugin elsewhere
//! never installs a resolver on the authority or on a different client.
mod sandbox;
#[cfg(test)]
mod tests;

use super::{INVALID_KEY, Record, buffers, key};
use crate::plugins::runtime::api::Registrations;
use mlua::{Function, Lua, MultiValue, Table, Value};
use serde_json::Value as Json;
use std::collections::BTreeMap;

#[derive(Debug, PartialEq)]
pub(super) enum Decision {
    Manual,
    Remote,
    Replace(Option<Json>),
}

#[derive(Clone, Copy, Default)]
enum Policy {
    #[default]
    Manual,
    Local,
    Remote,
    Custom,
}

#[derive(Default)]
struct Rules {
    default: Policy,
    keys: BTreeMap<String, Policy>,
    resolver: Option<Function>,
}

#[derive(Default)]
struct Policies([Rules; 2]);

impl Policies {
    fn rules(&self, workspace: bool) -> &Rules {
        &self.0[usize::from(workspace)]
    }
}

impl Rules {
    fn policy(&self, key: &str) -> Policy {
        match self.keys.get(key).copied().unwrap_or(self.default) {
            Policy::Custom if self.resolver.is_none() => Policy::Manual,
            policy => policy,
        }
    }

    fn set(&mut self, args: &[Value]) -> Result<(), &'static str> {
        const INVALID_POLICY: &str = "Expected manual, local, remote or custom";
        let Some(Value::String(name)) = args.first() else {
            return Err(INVALID_POLICY);
        };
        let policy = match name.as_bytes().as_ref() {
            b"manual" => Policy::Manual,
            b"local" => Policy::Local,
            b"remote" => Policy::Remote,
            b"custom" => Policy::Custom,
            _ => return Err(INVALID_POLICY),
        };
        match args {
            [_] | [_, Value::Nil] => self.default = policy,
            [_, value] => {
                let key = key(value).ok_or(INVALID_KEY)?;
                if self.keys.len() >= 256 && !self.keys.contains_key(&key) {
                    return Err("At most 256 conflict overrides per namespace");
                }
                self.keys.insert(key, policy);
            }
            _ => return Err("Expected a policy and optional storage key"),
        }
        Ok(())
    }

    fn register(&mut self, args: &[Value]) -> Result<(), &'static str> {
        // Never run an older callback if its replacement was invalid. Lua 5.1
        // does not preserve upvalues when serializing a function.
        self.resolver = None;
        self.default = Policy::Custom;
        if let [Value::Function(callback)] = args {
            let info = callback.info();
            if info.what == "Lua" && info.num_upvalues == 0 {
                self.resolver = Some(callback.clone());
                return Ok(());
            }
        }
        Err("Expected one Lua function without captured variables")
    }
}

pub(super) fn install(lua: &Lua, handle: &Table, workspace: bool) -> mlua::Result<()> {
    if lua.app_data_ref::<Policies>().is_none() {
        lua.set_app_data(Policies::default());
    }
    // A light userdata cannot be forged from plain data or nested in JSON.
    handle.set("DELETE", Value::NULL)?;
    for method in ["conflict_policy", "on_conflict"] {
        handle.set(
            method,
            lua.create_function(move |lua, mut args: MultiValue| {
                if lua.app_data_ref::<Registrations>().is_none()
                    && lua.app_data_ref::<buffers::ViewId>().is_none()
                {
                    return Ok((
                        None,
                        Some("Set policies during plugin registration or in a view factory"),
                    ));
                }
                let mut policies = lua.app_data_mut::<Policies>().unwrap();
                let rules = &mut policies.0[usize::from(workspace)];
                let result = if method == "conflict_policy" {
                    rules.set(args.make_contiguous())
                } else {
                    rules.register(args.make_contiguous())
                };
                Ok(match result {
                    Ok(()) => (Some(true), None),
                    Err(message) => (None, Some(message)),
                })
            })?,
        )?;
    }
    Ok(())
}

pub(super) fn automatic(lua: &Lua, workspace: bool, key: &str) -> bool {
    lua.app_data_ref::<Policies>()
        .is_some_and(|policies| !matches!(policies.rules(workspace).policy(key), Policy::Manual))
}

pub(super) fn decide(
    lua: &Lua,
    workspace: bool,
    key: &str,
    base: Option<&Record>,
    local: Option<&Json>,
    remote: Option<&Record>,
    pending: usize,
) -> Decision {
    let Some(policies) = lua.app_data_ref::<Policies>() else {
        return Decision::Manual;
    };
    let rules = policies.rules(workspace);
    match rules.policy(key) {
        Policy::Manual => Decision::Manual,
        Policy::Remote => Decision::Remote,
        Policy::Local => Decision::Replace(local.cloned()),
        Policy::Custom => sandbox::run(
            rules.resolver.as_ref().unwrap(),
            key,
            base,
            local,
            remote,
            pending,
        )
        .unwrap_or(Decision::Manual),
    }
}
