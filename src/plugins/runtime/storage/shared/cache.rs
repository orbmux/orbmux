//! A cursor is the revision of the last complete snapshot for a key. Never
//! advance it from a conflict, gap or failed fetch.
use super::super::offline::{Block, Row};
use super::{INTERVAL, Record, WatchUpdate, meta};
use mlua::{Lua, LuaSerdeExt, SerializeOptions, Table, Value};
use std::time::Instant;
use uuid::Uuid;

// Offline edits intentionally keep the confirmed revision. Include their
// local identity in watch delivery without inventing daemon revisions.
#[derive(Clone, Copy, PartialEq, Default)]
pub(super) struct Local {
    offline: bool,
    last: Option<Uuid>,
    blocked: Option<Block>,
    pending: usize,
}

#[derive(Default)]
pub(super) struct Slot {
    pub(super) record: Option<Record>,
    checked: Option<Instant>,
    resync: bool,
    reported_stale: bool,
    local: Local,
}

impl Slot {
    pub fn revision(&self) -> u64 {
        self.record.as_ref().map_or(0, |row| row.revision)
    }

    pub fn cursor(&self) -> Option<u64> {
        (self.checked.is_some() && !self.resync).then(|| self.revision())
    }

    pub fn version(&self) -> Option<(u64, Local)> {
        self.cursor().map(|revision| (revision, self.local))
    }

    pub fn tail(&self) -> Option<Uuid> {
        self.local.last
    }

    pub fn queued(&self) -> bool {
        self.local.pending > 0
    }

    pub fn project(&mut self, row: Option<&Row>, offline: bool) -> bool {
        let local = Local {
            offline,
            last: row.and_then(Row::id),
            blocked: row.and_then(|r| r.blocked),
            pending: row.map_or(0, Row::pending),
        };
        if !offline && self.local == Local::default() && local == self.local {
            return false;
        }
        let old = self.version();
        if let Some(row) = row {
            self.record = row.projection();
            self.checked = Some(Instant::now());
            self.resync = false;
        } else if self.queued() || offline {
            self.record = None;
            self.checked = None;
            self.resync = false;
        }
        self.local = local;
        old != self.version()
    }

    pub fn loading(&self) -> bool {
        self.checked.is_none()
    }

    pub fn stale(&self) -> bool {
        self.local.offline
            || self.queued()
            || self.resync
            || self.checked.is_some_and(|at| at.elapsed() >= INTERVAL)
    }

    pub fn snapshot(&mut self, record: Option<Record>) {
        let revision = record.as_ref().map_or(0, |row| row.revision);
        if revision < self.revision() || revision == self.revision() && self.record != record {
            self.resync = true;
            return;
        }
        self.record = record;
        self.checked = Some(Instant::now());
        self.resync = false;
    }

    pub fn apply(&mut self, after: Option<u64>, update: WatchUpdate) -> bool {
        if self.cursor() != after {
            return false;
        }
        match update {
            WatchUpdate::Unchanged if after.is_some() => self.checked = Some(Instant::now()),
            WatchUpdate::Unchanged | WatchUpdate::Gap => self.resync = true,
            WatchUpdate::Snapshot(record) => {
                let revision = record.as_ref().map_or(0, |row| row.revision);
                if after.is_some_and(|base| revision > base + 1) {
                    self.resync = true;
                } else {
                    self.snapshot(record);
                }
            }
        }
        // Redraw if the renderer saw an aging snapshot while a refresh
        // was due. A normal unchanged heartbeat needs no redraw.
        let recovered = self.cursor().is_some() && std::mem::take(&mut self.reported_stale);
        recovered || self.cursor() != after
    }

    pub fn copy(&mut self, lua: &Lua) -> mlua::Result<(Value, Table)> {
        let (value, status) = match &self.record {
            None if self.loading() && self.local.offline => (Value::Nil, "unavailable"),
            None if self.loading() => (Value::Nil, "loading"),
            None => (Value::Nil, "missing"),
            Some(Record { value: None, .. }) => (Value::Nil, "deleted"),
            Some(Record {
                value: Some(data), ..
            }) => (
                lua.to_value_with(data, SerializeOptions::new().set_array_metatable(false))?,
                "present",
            ),
        };
        let info = meta(lua, status, self.revision(), None)?;
        let stale = self.stale();
        self.reported_stale |= stale;
        info.raw_set("fresh", !self.loading() && !stale)?;
        info.raw_set("stale", stale)?;
        info.raw_set("offline", self.local.offline)?;
        info.raw_set("pending", self.local.pending)?;
        info.raw_set("blocked", self.local.blocked.map(Block::label))?;
        Ok((value, info))
    }
}
