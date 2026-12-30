//! Lua handles stay in their owner's VM. The plugin worker owns all I/O.
//! Reads during drawing and watch callbacks see only the last snapshot.
pub(crate) mod backend;
mod direct;
pub(crate) mod identity;
pub(crate) mod offline;
mod resolver;
mod shared;
#[cfg(test)]
mod tests;
pub(crate) mod view;

use super::{
    Access, Graph, Identity, Plugin, Roots, Source, Worker, buffers, diagnostics, exposed,
    instances::Instance, lua, payload, trust,
};
use backend::{Backend, Commit, Record, Snapshot};
use mlua::{Function, Lua, LuaSerdeExt, MultiValue, SerializeOptions, Table, Value};
use sha2::Digest;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

const MAX_WATCHES: usize = 32;
pub(crate) const MAX_WATCH_KEYS: usize = 8;
const MAX_WRITES: usize = 8;
pub(super) const INTERVAL: Duration = Duration::from_millis(200);
const UNAVAILABLE: &str = "Storage unavailable in this context";
const INVALID_KEY: &str = "Use a UTF-8 key of 1–128 bytes without control characters";
const INVALID_VALUE: &str = "Use plain non-nil data within the size and nesting limits";

#[derive(Clone)]
pub(super) struct Store {
    backend: Backend,
    review: Option<(Roots, Arc<BTreeSet<Identity>>)>,
}

impl Store {
    pub fn memory() -> Self {
        Self {
            backend: Backend::memory(),
            review: None,
        }
    }

    // Watches may run between worker jobs. Keep the complete set of owners
    // that authorized this instance, including any importing configurations.
    pub fn profile(roots: &Roots, entry: &Instance, graph: &Graph) -> Self {
        let mut approvals = BTreeSet::new();
        for source in graph
            .distributions
            .get(&entry.node.name)
            .into_iter()
            .flatten()
        {
            approvals.insert(graph.reviewed[source].clone());
        }
        if let Some(identity) = entry.distribution_identity() {
            approvals.insert(identity.clone());
        }
        Self::for_source(roots, entry.buffer_source(), entry.commit(), approvals)
    }

    // The configuration and consent roots distinguish profiles that share
    // XDG_DATA_HOME. Neither a display alias nor a Git revision is an owner.
    fn for_source(
        roots: &Roots,
        source: Source,
        commit: Option<&str>,
        mut approvals: BTreeSet<Identity>,
    ) -> Self {
        let mut id = identity::profile(roots);
        match source {
            Source::Local(path) => {
                id.update(b"local\0");
                id.update(path.as_os_str().as_encoded_bytes());
                approvals.insert(Identity::Local(path));
            }
            Source::Git(source) => {
                id.update(b"git\0");
                id.update(source.as_bytes());
                approvals.insert(Identity::Git {
                    source,
                    commit: commit.expect("loaded Git snapshot").into(),
                });
            }
            Source::Script { source, path } => {
                identity::script(&mut id, &source, &path);
            }
            Source::Personal(path) => {
                id.update(b"personal\0");
                id.update(path.as_os_str().as_encoded_bytes());
            }
            Source::Bundled => return Self::memory(),
        };
        let path = roots.plugin_data().join(format!("{:x}", id.finalize()));
        Self {
            backend: Backend::disk(path),
            review: (!approvals.is_empty()).then(|| (roots.clone(), Arc::new(approvals))),
        }
    }

    pub fn approved_by(&self, current: &BTreeSet<Identity>) -> bool {
        self.review
            .as_ref()
            .is_none_or(|(_, required)| required.is_subset(current))
    }

    fn approved(&self) -> bool {
        self.review.as_ref().is_none_or(|(roots, _)| {
            trust::read(roots).is_ok_and(|current| self.approved_by(&current))
        })
    }
}

struct Watch {
    key: String,
    view: Option<Uuid>,
    callback: Function,
    last: Option<Result<u64, &'static str>>,
}

// A VM may observe a key without subscribing, or subscribe while a snapshot
// already contains the key. Only values delivered to Lua advance its base.
struct Handle {
    store: Store,
    access: Option<Access>,
    cache: Result<Snapshot, &'static str>,
    refreshed: Instant,
    observed: BTreeMap<String, u64>,
    watches: BTreeMap<u64, Watch>,
    next_id: u64,
    retired: bool,
}

impl Handle {
    fn refresh(&mut self) {
        if self.store.approved() {
            self.cache = self.store.backend.snapshot();
            self.refreshed = Instant::now();
        } else {
            self.retire();
        }
    }

    fn retire(&mut self) {
        self.retired = true;
        self.watches.clear();
        self.observed.clear();
        self.cache = Err(UNAVAILABLE);
    }

    fn record(&self, key: &str) -> Result<Option<&Record>, &'static str> {
        self.cache
            .as_ref()
            .map(|records| records.get(key))
            .map_err(|error| *error)
    }

    fn get(&mut self, lua: &Lua, key: &str) -> mlua::Result<(Value, Table)> {
        let fresh = self.refreshed.elapsed() < INTERVAL;
        let record = match self.record(key) {
            Ok(Some(record)) => record,
            Ok(None) => {
                let metadata = meta(lua, "missing", 0, None)?;
                metadata.raw_set("fresh", fresh)?;
                self.observed.remove(key);
                return Ok((Value::Nil, metadata));
            }
            Err(error) => return unavailable(lua, error),
        };
        let revision = record.revision;
        let (value, status) = match &record.value {
            None => (Value::Nil, "deleted"),
            Some(data) => (
                lua.to_value_with(data, SerializeOptions::new().set_array_metatable(false))?,
                "present",
            ),
        };
        let metadata = meta(lua, status, revision, None)?;
        metadata.raw_set("fresh", fresh)?;
        self.observed.insert(key.into(), revision);
        Ok((value, metadata))
    }
}

pub(super) fn attach(lua: &Lua, store: Store) {
    let mut handle = Handle {
        store,
        access: None,
        cache: Err(UNAVAILABLE),
        refreshed: Instant::now(),
        observed: BTreeMap::new(),
        watches: BTreeMap::new(),
        next_id: 0,
        retired: false,
    };
    handle.refresh();
    lua.set_app_data(handle);
}

pub(super) fn bind(plugin: &Plugin) {
    if let Some(mut handle) = plugin.lua.app_data_mut::<Handle>() {
        handle.access = Some(plugin.previews.clone());
    }
}

fn allowed(lua: &Lua) -> bool {
    if exposed::active(lua) || diagnostics::restricted(lua) {
        return false;
    }
    lua.app_data_ref::<Handle>()
        .is_some_and(|h| !h.retired && !h.access.as_ref().is_some_and(Access::retired))
}

// The worker grants mutation only to actual invocations. A candidate VM
// cannot change preferences during validation, staging or a failed reload.
struct Invocation {
    writes: usize,
    refreshed: bool,
    view: Option<Uuid>,
}

pub(super) fn run<T>(lua: &Lua, view: Option<Uuid>, callback: impl FnOnce() -> T) -> T {
    lua.set_app_data(Invocation {
        writes: 0,
        refreshed: false,
        view,
    });
    let result = callback();
    lua.remove_app_data::<Invocation>();
    result
}

fn meta(lua: &Lua, status: &str, revision: u64, error: Option<&str>) -> mlua::Result<Table> {
    let table = lua.create_table_with_capacity(0, 4)?;
    table.raw_set("status", status)?;
    table.raw_set("fresh", error.is_none())?;
    table.raw_set("revision", revision)?;
    table.raw_set("error", error)?;
    Ok(table)
}

fn unavailable(lua: &Lua, error: &str) -> mlua::Result<(Value, Table)> {
    Ok((Value::Nil, meta(lua, "unavailable", 0, Some(error))?))
}

fn key(input: &Value) -> Option<String> {
    let Value::String(input) = input else {
        return None;
    };
    if input.as_bytes().len() > 128 {
        return None;
    }
    let s = input.to_str().ok()?;
    backend::valid_key(&s).then(|| s.to_owned())
}

fn read(lua: &Lua, mut args: MultiValue) -> mlua::Result<(Value, Table)> {
    if !allowed(lua) {
        return unavailable(lua, UNAVAILABLE);
    }
    let [input] = args.make_contiguous() else {
        return unavailable(lua, INVALID_KEY);
    };
    let Some(key) = key(input) else {
        return unavailable(lua, INVALID_KEY);
    };
    let refresh = lua
        .app_data_mut::<Invocation>()
        .is_some_and(|mut call| !std::mem::replace(&mut call.refreshed, true));
    let mut handle = lua.app_data_mut::<Handle>().unwrap();
    let stale = handle.refreshed.elapsed() >= INTERVAL;
    if refresh || (stale && lua.app_data_ref::<buffers::ViewId>().is_some()) {
        handle.refresh();
    } else if stale && handle.store.review.is_some() {
        // Drawing cannot open the approval store. Don't keep exposing a
        // cache indefinitely if a review changes between invocations.
        return unavailable(
            lua,
            "Approval needs refresh · read from a command or watch this key",
        );
    }
    handle.get(lua, &key)
}

fn write(lua: &Lua, mut args: MultiValue, delete: bool) -> mlua::Result<Table> {
    let reject = |message: &str| meta(lua, "rejected", 0, Some(message));
    if !allowed(lua) {
        return reject(UNAVAILABLE);
    }
    {
        let Some(mut call) = lua.app_data_mut::<Invocation>() else {
            return reject("Write from a command, mapping or event handler");
        };
        if call.writes >= MAX_WRITES {
            return reject("At most 8 writes per callback");
        }
        call.writes += 1;
    }
    let Some(name) = args.pop_front().as_ref().and_then(key) else {
        return reject(INVALID_KEY);
    };
    let data = if delete {
        None
    } else {
        let Some(value) = args.pop_front() else {
            return reject(INVALID_VALUE);
        };
        let Ok(value) = payload::copy(value) else {
            return reject(INVALID_VALUE);
        };
        if value.is_null() {
            return reject(INVALID_VALUE);
        }
        Some(value)
    };
    let mut h = lua.app_data_mut::<Handle>().unwrap();
    let expected = match args.make_contiguous() {
        [] | [Value::Nil] => h.observed.get(&name).copied().unwrap_or(0),
        [Value::Integer(n)] if (0..=9_007_199_254_740_991).contains(n) => *n as u64,
        _ => return reject("Expected a non-negative integer revision"),
    };
    if !h.store.approved() {
        h.retire();
        return reject("Approval changed · review with :Plug install");
    }
    // A queued write can wait for another client holding the data lock.
    // Check the original approval again immediately before publication.
    let result = if h.store.review.is_some() {
        h.store.backend.commit_checked(&name, data, expected, || {
            !h.access.as_ref().is_some_and(Access::retired) && h.store.approved()
        })
    } else {
        h.store.backend.commit(&name, data, expected)
    };
    let (status, record) = match result {
        Ok(Commit::Committed(record)) => {
            h.observed.insert(name.clone(), record.revision);
            ("committed", Some(record))
        }
        Ok(Commit::Conflict(current)) => ("conflict", current),
        Err(error) => {
            // A sync failure can leave a newly published revision visible.
            // A retrying caller must read the authoritative snapshot.
            lua.app_data_mut::<Invocation>().unwrap().refreshed = false;
            return reject(error);
        }
    };
    let revision = record.as_ref().map_or(0, |r| r.revision);
    if let Ok(cache) = &mut h.cache {
        if let Some(record) = record {
            cache.insert(name, record);
        } else {
            cache.remove(&name);
        }
    } else {
        h.refresh();
    }
    meta(lua, status, revision, None)
}

fn watch(
    lua: &Lua,
    mut args: MultiValue,
) -> mlua::Result<(Option<Function>, Option<&'static str>)> {
    if !allowed(lua) {
        return Ok((None, Some(UNAVAILABLE)));
    }
    let [input, Value::Function(callback)] = args.make_contiguous() else {
        return Ok((None, Some("Expected a storage key and callback")));
    };
    let Some(key) = key(input) else {
        return Ok((None, Some(INVALID_KEY)));
    };
    let view = lua
        .app_data_ref::<buffers::ViewId>()
        .map(|v| v.0)
        .or_else(|| lua.app_data_ref::<Invocation>().and_then(|call| call.view));
    let mut h = lua.app_data_mut::<Handle>().unwrap();
    if h.access.is_some() && view.is_none() && lua.app_data_ref::<Invocation>().is_none() {
        return Ok((
            None,
            Some("Subscribe during load, in a view factory or in an action"),
        ));
    }
    if h.watches.len() >= MAX_WATCHES {
        return Ok((None, Some("At most 32 watches per plugin")));
    }
    h.next_id += 1;
    let id = h.next_id;
    let stop = lua.create_function(move |lua, ()| {
        if let Some(mut h) = lua.app_data_mut::<Handle>() {
            h.watches.remove(&id);
        }
        Ok(())
    })?;
    h.watches.insert(
        id,
        Watch {
            key,
            callback: callback.clone(),
            last: None,
            view,
        },
    );
    Ok((Some(stop), None))
}

pub(super) fn install(lua: &Lua, orb: &Table) -> mlua::Result<()> {
    let storage = lua.create_table()?;
    storage.set("get", lua.create_function(read)?)?;
    storage.set(
        "set",
        lua.create_function(|lua, args| write(lua, args, false))?,
    )?;
    storage.set(
        "delete",
        lua.create_function(|lua, args| write(lua, args, true))?,
    )?;
    storage.set("watch", lua.create_function(watch)?)?;
    shared::install(lua, &storage)?;
    orb.set("storage", storage)
}

#[derive(Default)]
pub(super) struct Delivery {
    pub changed: bool,
    pub failed: bool,
}

// Keep only IDs between deliveries. A callback can cancel itself or a later
// subscription, and must be able to read its own snapshot without a borrow.
pub(super) fn notify(
    plugin: &Plugin,
    views: &BTreeSet<Uuid>,
    refresh: bool,
    history: &diagnostics::History,
) -> Delivery {
    let mut delivery = Delivery::default();
    let lua = &plugin.lua;
    if !allowed(lua) {
        if let Some(mut handle) = lua.app_data_mut::<Handle>() {
            handle.retire();
        }
        return delivery;
    }
    let ids = {
        let Some(mut handle) = lua.app_data_mut::<Handle>() else {
            return delivery;
        };
        handle
            .watches
            .retain(|_, watch| watch.view.is_none_or(|id| views.contains(&id)));
        if handle.watches.is_empty() {
            return delivery;
        }
        if refresh
            || handle.refreshed.elapsed() >= INTERVAL
            || handle.watches.values().any(|w| w.last.is_none())
        {
            handle.refresh();
        }
        handle.watches.keys().copied().collect::<Vec<_>>()
    };
    let started = Instant::now();
    for id in ids {
        // Leave undelivered revisions pending for the next turn. A plugin
        // with many slow callbacks shouldn't monopolize the worker.
        if started.elapsed() >= Duration::from_millis(100) {
            break;
        }
        if !allowed(lua) {
            lua.app_data_mut::<Handle>().unwrap().retire();
            break;
        }
        let (callback, args) = {
            let mut handle = lua.app_data_mut::<Handle>().unwrap();
            let Some(watch) = handle.watches.get(&id) else {
                continue;
            };
            let version = handle
                .record(&watch.key)
                .map(|r| r.map_or(0, |r| r.revision));
            if watch.last == Some(version) {
                continue;
            }
            let key = watch.key.clone();
            let callback = watch.callback.clone();
            handle.watches.get_mut(&id).unwrap().last = Some(version);
            (callback, handle.get(lua, &key))
        };
        let delivered = lua::reset_budget(lua)
            .and_then(|_| Ok(callback.call::<()>(args?)?))
            .and_then(|_| lua::check_budget(lua));
        if delivered.is_err() {
            lua.app_data_mut::<Handle>().unwrap().watches.remove(&id);
            delivery.failed = true;
            history.failure(&plugin.name, "storage", "Storage watch failed");
        } else {
            delivery.changed = true;
        }
    }
    delivery
}

impl Worker {
    // None allows the worker to sleep until the next job, with no idle
    // timer for profiles that have no active subscriptions.
    pub(super) fn storage_updates(&self, refresh: bool) -> Option<Vec<String>> {
        let mut views = None;
        let mut changed = Vec::new();
        for plugin in self
            .instances
            .entries
            .values()
            .filter_map(|entry| entry.plugin.as_ref())
        {
            if !plugin
                .lua
                .app_data_ref::<Handle>()
                .is_some_and(|h| !h.watches.is_empty())
            {
                continue;
            }
            let views = views.get_or_insert_with(|| {
                self.panels
                    .values()
                    .filter_map(|p| match &p.view {
                        super::View::Buffer(decl) => decl.view_id,
                        _ => None,
                    })
                    .chain(self.prepared.values().filter_map(|decl| decl.view_id))
                    .collect()
            });
            if notify(plugin, views, refresh, &self.errors.messages).changed {
                changed.push(plugin.name.clone());
            }
        }
        views.map(|_| changed)
    }
}
