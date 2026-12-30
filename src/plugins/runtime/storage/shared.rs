//! Shared handles only exist in the isolated VM for the approved pane.
//! The normal plugin, draft, reader, console and other scopes have no client.
mod cache;
mod sync;
#[cfg(test)]
mod tests;
mod watch;

use super::{
    INTERVAL, INVALID_KEY, INVALID_VALUE, Invocation, MAX_WRITES, Record,
    direct::{Change, Client, WatchUpdate},
    key, meta,
    offline::Journal,
    payload, unavailable,
    view::Lease,
};
use cache::Slot;
use mlua::{Lua, MultiValue, Table, Value};
use std::collections::BTreeMap;

const DENIED: &str = "Open a reviewed view with :Plug storage NAME VIEW PROFILE";
const LIMIT: &str = "At most 8 shared operations per callback";
const MAX_KEYS: usize = 256;

pub(super) struct Scope {
    client: Client,
    journal: Option<Journal>,
    offline: bool,
    pending: usize,
    blocked: usize,
    base: Option<u64>,
    dirty: bool,
    lease: Lease,
    remote_write: bool,
    workspace: bool,
    cache: BTreeMap<String, Slot>,
    watches: watch::Subscriptions,
    observed: BTreeMap<String, u64>,
    remaining: usize,
}

impl Scope {
    pub fn new(client: Client, lease: Lease, journal: Option<Journal>, offline: bool) -> Self {
        Self {
            remote_write: client.review().writable,
            workspace: client.review().workspace_id.is_some(),
            client,
            journal,
            offline,
            pending: 0,
            blocked: 0,
            base: None,
            dirty: false,
            lease,
            cache: BTreeMap::new(),
            watches: watch::Subscriptions::default(),
            observed: BTreeMap::new(),
            remaining: MAX_WRITES,
        }
    }

    fn cached(&mut self, lua: &Lua, name: &str) -> mlua::Result<(Value, Table)> {
        let Some(slot) = self.cache.get_mut(name) else {
            return unavailable(
                lua,
                "Read or watch this key in the view factory or a mapping first",
            );
        };
        let result = slot.copy(lua)?;
        if let Some(revision) = slot.cursor() {
            self.observed.insert(name.to_owned(), revision);
        }
        Ok(result)
    }

    fn accepts(&self, workspace: bool) -> bool {
        self.workspace == workspace && self.lease.active()
    }

    fn reserve(&mut self, name: &str) -> Result<(), &'static str> {
        if self.remaining == 0 {
            return Err(LIMIT);
        }
        if self.cache.len() >= MAX_KEYS && !self.cache.contains_key(name) {
            return Err("Shared snapshot full · reopen the view");
        }
        self.remaining -= 1;
        Ok(())
    }
}

fn read(lua: &Lua, mut args: MultiValue, workspace: bool) -> mlua::Result<(Value, Table)> {
    let Some(mut scope) = lua.app_data_mut::<Scope>() else {
        return unavailable(lua, DENIED);
    };
    if !scope.accepts(workspace) {
        return unavailable(lua, DENIED);
    }
    let [input] = args.make_contiguous() else {
        return unavailable(lua, INVALID_KEY);
    };
    let Some(name) = key(input) else {
        return unavailable(lua, INVALID_KEY);
    };
    // A renderer never calls out. Only an explicit factory or mapping may
    // refresh the cache during the authorization phase.
    if lua.app_data_ref::<super::buffers::ViewId>().is_some()
        || lua.app_data_ref::<Invocation>().is_some()
    {
        if let Err(message) = scope.reserve(&name) {
            return unavailable(lua, message);
        }
        if let Err(message) = super::lua::host_call(lua, || scope.fetch(&name)) {
            return unavailable(lua, message);
        }
    }
    scope.cached(lua, &name)
}

fn write(lua: &Lua, mut args: MultiValue, workspace: bool, delete: bool) -> mlua::Result<Table> {
    let reject = |message: &str| meta(lua, "rejected", 0, Some(message));
    let Some(mut scope) = lua.app_data_mut::<Scope>() else {
        return reject(DENIED);
    };
    if !scope.accepts(workspace)
        || !scope.lease.writable()
        || lua.app_data_ref::<Invocation>().is_none()
    {
        return reject("Shared writes require a read/write grant and a local mapping");
    }
    let Some(name) = args.pop_front().as_ref().and_then(key) else {
        return reject(INVALID_KEY);
    };
    let data = if delete {
        None
    } else {
        let Some(value) = args
            .pop_front()
            .and_then(|v| payload::copy(v).ok())
            .filter(|v| !v.is_null())
        else {
            return reject(INVALID_VALUE);
        };
        Some(value)
    };
    let expected = match args.make_contiguous() {
        [] | [Value::Nil] => scope.observed.get(&name).copied().unwrap_or(0),
        [Value::Integer(n)] if (0..=super::backend::MAX_REVISION as i64).contains(n) => *n as u64,
        _ => return reject("Expected a non-negative integer revision"),
    };
    if let Err(message) = scope.reserve(&name) {
        return reject(message);
    }
    let result = super::lua::host_call(lua, || scope.save(&name, data, expected));
    if !scope.lease.active() {
        return reject(DENIED);
    }
    match result {
        Ok(Some(Change::Committed(record))) => {
            let revision = record.revision;
            scope.observed.insert(name.clone(), revision);
            scope.cache.entry(name).or_default().snapshot(Some(record));
            meta(lua, "committed", revision, None)
        }
        Ok(Some(Change::Conflict(current))) => {
            // A conflict carries the winner's revision only. It does not
            // advance the base or imply the value has been deleted.
            meta(lua, "conflict", current, None)
        }
        Ok(None) => {
            let info = meta(lua, "pending", expected, None)?;
            info.raw_set("fresh", false)?;
            Ok(info)
        }
        Ok(Some(Change::Rejected)) => reject("Shared write rejected · check quota"),
        Ok(Some(Change::Uncertain)) => reject("Receipt uncertain · review blocked edits"),
        Err(message) => reject(message),
    }
}

pub(super) fn install(lua: &Lua, storage: &Table) -> mlua::Result<()> {
    for (name, workspace) in [("workspace", true), ("daemon", false)] {
        let handle = lua.create_table()?;
        super::resolver::install(lua, &handle, workspace)?;
        handle.set(
            "get",
            lua.create_function(move |lua, args| read(lua, args, workspace))?,
        )?;
        handle.set(
            "set",
            lua.create_function(move |lua, args| write(lua, args, workspace, false))?,
        )?;
        handle.set(
            "delete",
            lua.create_function(move |lua, args| write(lua, args, workspace, true))?,
        )?;
        handle.set(
            "watch",
            lua.create_function(move |lua, args| watch::register(lua, args, workspace))?,
        )?;
        storage.set(name, handle)?;
    }
    Ok(())
}
