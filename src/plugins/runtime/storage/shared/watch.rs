//! Only this view's worker touches its subscriptions. No Lua reference, key
//! or payload enters a process-wide event stream or survives the owning VM.
use super::super::{INVALID_KEY, Invocation, MAX_WATCH_KEYS, buffers, key, lua};
use super::{DENIED, Scope, cache::Local};
use mlua::{Function, Lua, MultiValue, Value};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use uuid::Uuid;

struct Watch {
    key: String,
    callback: Function,
    last: Option<(u64, Local)>,
    view: Uuid,
}

#[derive(Default)]
pub(super) struct Subscriptions {
    entries: BTreeMap<u64, Watch>,
    next: u64,
    previous: u64,
    added: bool,
}

impl Subscriptions {
    // A mapping can see a pending edit via get() before the next poll.
    // If discard restores the old revision meanwhile, a revision comparison
    // alone would strand the pending value in the mapping's Lua closure.
    pub(super) fn invalidate(&mut self, key: &str) {
        for watch in self.entries.values_mut().filter(|w| w.key == key) {
            watch.last = None;
        }
    }
}

pub(super) fn register(
    lua: &Lua,
    mut args: MultiValue,
    workspace: bool,
) -> mlua::Result<(Option<Function>, Option<&'static str>)> {
    let Some(mut scope) = lua.app_data_mut::<Scope>() else {
        return Ok((None, Some(DENIED)));
    };
    if !scope.accepts(workspace) {
        return Ok((None, Some(DENIED)));
    }
    let Some(view) = lua
        .app_data_ref::<buffers::ViewId>()
        .map(|v| v.0)
        .or_else(|| lua.app_data_ref::<Invocation>().and_then(|call| call.view))
    else {
        return Ok((None, Some("Watch from a view factory or local mapping")));
    };
    let [input, Value::Function(callback)] = args.make_contiguous() else {
        return Ok((None, Some("Expected a storage key and callback")));
    };
    let Some(key) = key(input) else {
        return Ok((None, Some(INVALID_KEY)));
    };
    if scope.watches.entries.len() >= MAX_WATCH_KEYS {
        return Ok((None, Some("At most 8 watches per shared view")));
    }
    if let Err(message) = scope.reserve(&key) {
        return Ok((None, Some(message)));
    }
    scope.watches.next += 1;
    let id = scope.watches.next;
    let stop = lua.create_function(move |lua, ()| {
        if let Some(mut scope) = lua.app_data_mut::<Scope>()
            && let Some(watch) = scope.watches.entries.remove(&id)
            && scope.cache[&watch.key].loading()
            && !scope.watches.entries.values().any(|w| w.key == watch.key)
        {
            scope.cache.remove(&watch.key);
        }
        Ok(())
    })?;
    scope.cache.entry(key.clone()).or_default();
    scope.watches.entries.insert(
        id,
        Watch {
            key,
            callback: callback.clone(),
            last: None,
            view,
        },
    );
    scope.watches.added = true;
    Ok((Some(stop), None))
}

impl Scope {
    pub fn has_new_watches(&self) -> bool {
        self.watches.added
    }

    pub fn sync_status(&self) -> String {
        let mut status = Vec::new();
        if self.offline {
            status.push("offline".to_owned());
        }
        if self.pending > 0 {
            status.push(format!("pending {}", self.pending));
        }
        if self.blocked > 0 {
            status.push(format!("blocked {}", self.blocked));
        }
        if let Some(base) = self.base {
            status.push(format!("base r{base}"));
        }
        if !self.offline {
            for watch in self.watches.entries.values() {
                let slot = &self.cache[&watch.key];
                if slot.cursor().is_none() {
                    status.push(if slot.loading() { "loading" } else { "stale" }.to_owned());
                    break;
                }
            }
        }
        status.join(" · ")
    }

    fn refresh_watches(&mut self, lua: &Lua, view: Uuid) -> Result<bool, &'static str> {
        self.watches.added = false;
        self.watches.entries.retain(|_, watch| watch.view == view);
        // Reconcile all uncertain heads before ever comparing revisions.
        // A pending sequence owns its original base until recovery finishes.
        self.synchronize(lua)?;
        let mut redraw = std::mem::take(&mut self.dirty);
        if self.offline {
            return Ok(redraw);
        }
        let cursors: BTreeMap<_, _> = self
            .watches
            .entries
            .values()
            .filter(|w| !self.cache[&w.key].queued())
            .map(|w| (w.key.clone(), self.cache[&w.key].cursor()))
            .collect();
        if cursors.is_empty() {
            return Ok(redraw);
        }
        let updates = match self.client.watch(&cursors) {
            Ok(updates) => updates,
            Err(error) => {
                self.lost_watch(error)?;
                return Ok(true);
            }
        };
        if !self.lease.active() {
            return Err(DENIED);
        }
        let writable = self.client.review().writable;
        if !writable && self.remote_write {
            self.downgrade()?;
        }
        self.lease.refresh(writable);
        let mut confirmed = Vec::new();
        for (key, update) in updates {
            let after = cursors[&key];
            let slot = self.cache.get_mut(&key).expect("registered key");
            redraw |= slot.apply(after, update);
            if slot.cursor().is_some() && slot.cursor() != after {
                confirmed.push((key, slot.record.clone()));
            }
        }
        if let Some(journal) = &self.journal {
            journal.remember(&confirmed)?;
        }
        Ok(redraw)
    }

    // This runs between invocations, with no request slot, mapping rights,
    // draft, debugger or renderer. A callback can read cached values and
    // cancel itself or a sibling. Never hold a Lua app-data borrow over it.
    pub fn poll(lua: &Lua, view: Uuid) -> Result<bool, &'static str> {
        let (mut redraw, ids) = {
            let mut scope = lua.app_data_mut::<Scope>().ok_or(DENIED)?;
            let redraw = scope.refresh_watches(lua, view)?;
            let mut ids = scope.watches.entries.keys().copied().collect::<Vec<_>>();
            // Resume after the last callback when a slow subscriber exhausted
            // the prior turn. New revisions coalesce in the corresponding slot.
            let offset = ids.partition_point(|id| *id <= scope.watches.previous);
            ids.rotate_left(offset);
            (redraw, ids)
        };
        let started = Instant::now();
        let mut first = true;
        for id in ids {
            if started.elapsed() >= Duration::from_millis(100) {
                break;
            }
            let (callback, args) = {
                let mut scope = lua.app_data_mut::<Scope>().ok_or(DENIED)?;
                let Some(watch) = scope.watches.entries.get(&id) else {
                    continue;
                };
                let slot = &scope.cache[&watch.key];
                if slot.version().is_none() || slot.version() == watch.last {
                    continue;
                }
                let version = slot.version();
                let key = watch.key.clone();
                let callback = watch.callback.clone();
                // The watch response just passed its postflight check. Use
                // that decision for the first callback so a slow authority
                // cannot age every snapshot out before delivery. Revalidate
                // between callbacks and again before publishing the frame.
                if !first {
                    scope.check()?;
                }
                first = false;
                if !scope.lease.active() {
                    return Err(DENIED);
                }
                if scope.cache[&key].version() != version
                    || (!scope.offline && !scope.cache[&key].queued() && scope.cache[&key].stale())
                {
                    break;
                }
                scope.watches.previous = id;
                scope.watches.entries.get_mut(&id).unwrap().last = version;
                (callback, scope.cached(lua, &key))
            };
            let delivered = lua::reset_budget(lua)
                .and_then(|_| Ok(callback.call::<()>(args?)?))
                .and_then(|_| lua::check_budget(lua));
            if delivered.is_err() {
                lua.app_data_mut::<Scope>()
                    .ok_or(DENIED)?
                    .watches
                    .entries
                    .remove(&id);
            }
            redraw = true;
        }
        Ok(redraw)
    }
}
