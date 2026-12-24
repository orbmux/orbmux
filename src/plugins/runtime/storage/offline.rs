//! Durable, grant-specific plugin edits. Only the head of a key's sequence
//! may have been sent. Its ID, first send time and base stay immutable until
//! a matching receipt is durable here, even across a process crash.
mod cli;
mod conflict;
mod disk;
#[cfg(test)]
mod tests;

use super::{
    Roots,
    backend::{self, Record},
    direct::{Change, Client},
};
use crate::{integrations::plugin_data::Binding, model::now};
use disk::Disk;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
};
use uuid::Uuid;

pub(crate) use cli::Command;
type Result<T> = std::result::Result<T, &'static str>;
const MAX_PENDING: usize = 128;
const MAX_GRANTS: usize = 32;
const MAX_KEYS: usize = 256;
const WINDOW: u64 = 7 * 86400;
pub(super) const NO_CACHE: &str = "No authorized offline snapshot · connect to the granting daemon";
const DENIED: &str = "Storage access ended";
const BLOCKED: &str = "Pending edits need review · orbmux plug storage-queue list";
const QUOTA: &str = "Offline storage full · synchronize or review pending edits";
const STALE: &str = "The pending sequence changed · review it again";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    id: Uuid,
    #[serde(deserialize_with = "Option::deserialize")]
    value: Option<Value>,
    issued_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Block {
    Access,
    Conflict,
    Uncertain,
    Rejected,
}
impl Block {
    pub fn label(self) -> &'static str {
        match self {
            Self::Access => "access",
            Self::Conflict => "conflict",
            Self::Uncertain => "uncertain",
            Self::Rejected => "rejected",
        }
    }
}

// Recovery data only. Superseded IDs never participate in delivery.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Original {
    #[serde(deserialize_with = "Option::deserialize")]
    base: Option<Record>,
    edits: VecDeque<Edit>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    #[serde(deserialize_with = "Option::deserialize")]
    pub base: Option<Record>,
    edits: VecDeque<Edit>,
    pub blocked: Option<Block>,
    // A claimed conflict belongs to the operator, including after a
    // resolver crash or deferral. Invalidate old reviews on access changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    review: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    replacing: Option<Original>,
}
impl Row {
    fn reserved(&self) -> usize {
        self.replacing
            .as_ref()
            .map_or_else(|| self.pending(), |old| old.edits.len())
    }

    pub fn revision(&self) -> u64 {
        self.base.as_ref().map_or(0, |r| r.revision)
    }
    pub fn pending(&self) -> usize {
        self.edits.len()
    }
    pub fn id(&self) -> Option<Uuid> {
        self.edits.back().map(|edit| edit.id)
    }
    pub fn projection(&self) -> Option<Record> {
        match self.edits.back() {
            Some(edit) => Some(Record {
                value: edit.value.clone(),
                revision: self.revision(),
            }),
            None => self.base.clone(),
        }
    }
    fn block(&mut self, reason: Block) {
        if !self.edits.is_empty() && self.blocked.is_none() {
            self.blocked = Some(reason);
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Saved {
    binding: Binding,
    profile: String,
    denied: bool,
    pub writable: bool,
    pub rows: BTreeMap<String, Row>,
}
impl Saved {
    fn restrict(&mut self, read: bool) {
        let changed = self.writable || !read;
        self.writable = false;
        if !read {
            self.denied = true;
            self.rows.retain(|_, r| r.pending() > 0);
        }
        for row in self.rows.values_mut() {
            row.block(Block::Access);
            if changed && row.blocked == Some(Block::Conflict) {
                row.review = Some(Uuid::new_v4());
            }
        }
    }
    pub fn pending(&self) -> usize {
        self.rows.values().map(Row::pending).sum()
    }
    pub fn blocked(&self) -> usize {
        self.rows
            .values()
            .filter(|r| r.blocked.is_some())
            .map(Row::pending)
            .sum()
    }
}

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    grants: BTreeMap<String, Saved>,
}

impl Ledger {
    fn reserved(&self) -> usize {
        self.grants
            .values()
            .flat_map(|g| g.rows.values())
            .map(Row::reserved)
            .sum()
    }

    fn valid(&self) -> bool {
        let valid_value = |data: &Option<Value>| {
            data.as_ref()
                .is_none_or(|v| backend::bounded_value(v).is_some())
        };
        let valid_sequence = |base: &Option<Record>, edits: &VecDeque<Edit>| {
            base.as_ref().is_none_or(|r| {
                (1..=backend::MAX_REVISION).contains(&r.revision) && valid_value(&r.value)
            }) && edits.iter().enumerate().all(|(i, e)| {
                !e.id.is_nil() && (i == 0 || e.issued_at.is_none()) && valid_value(&e.value)
            })
        };
        self.grants.len() <= MAX_GRANTS
            && self.reserved() <= MAX_PENDING
            && self.grants.values().all(|saved| {
                saved.rows.len() <= MAX_KEYS
                    && saved.rows.iter().all(|(key, row)| {
                        backend::valid_key(key)
                            && valid_sequence(&row.base, &row.edits)
                            && (row.blocked.is_none() || !row.edits.is_empty())
                            && (row.review.is_none() || row.blocked == Some(Block::Conflict))
                            && row.replacing.as_ref().is_none_or(|old| {
                                row.pending() == 1
                                    && row.blocked != Some(Block::Conflict)
                                    && !old.edits.is_empty()
                                    && valid_sequence(&old.base, &old.edits)
                            })
                    })
            })
    }
    fn expire(&mut self) {
        let at = now();
        for grant in self.grants.values_mut() {
            if !grant.denied && at >= grant.binding.expires_at {
                grant.restrict(false);
            }
            for row in grant.rows.values_mut() {
                if row
                    .edits
                    .front()
                    .and_then(|e| e.issued_at)
                    .is_some_and(|t| at >= t.saturating_add(WINDOW))
                {
                    row.block(Block::Uncertain);
                }
            }
        }
        self.grants
            .retain(|_, grant| !grant.denied || !grant.rows.is_empty());
    }
}

pub(super) struct Journal {
    disk: Disk,
    stamp: String,
    profile: String,
    binding: Binding,
    // The operator may review a single key with a live, exact grant even
    // when the plugin has been retired. Never restore plugin cache access.
    operator_key: Option<String>,
}

#[derive(Debug, PartialEq)]
struct Flight {
    key: String,
    expected: u64,
    edit: Edit,
}

impl Journal {
    pub fn new(roots: &Roots, profile: &Path, client: &Client) -> Self {
        Self {
            disk: Disk::new(roots),
            stamp: client.stamp(),
            profile: disk::digest(&profile.canonicalize().unwrap_or_else(|_| profile.into())),
            binding: client.binding().clone(),
            operator_key: None,
        }
    }

    pub fn inaccessible(roots: &Roots, profile: &Path, source: &str) -> Result<()> {
        let disk = Disk::new(roots);
        let path = disk::digest(&profile.canonicalize().unwrap_or_else(|_| profile.into()));
        disk.edit(|ledger| {
            for grant in ledger.grants.values_mut() {
                if grant.profile == path && grant.binding.source == source {
                    grant.restrict(false);
                }
            }
            Ok(())
        })
    }

    fn accepts(&self, grant: &Saved) -> bool {
        grant.binding == self.binding
            && (!grant.denied || self.operator_key.is_some())
            && self.binding.validate().is_ok()
    }
    fn grant<'a>(&self, data: &'a mut Ledger) -> Result<&'a mut Saved> {
        data.grants
            .get_mut(&self.stamp)
            .filter(|g| self.accepts(g))
            .ok_or(DENIED)
    }
    pub fn cached(&self) -> Result<Saved> {
        let mut data = self.disk.load()?;
        data.expire();
        data.grants
            .remove(&self.stamp)
            .filter(|g| self.accepts(g))
            .ok_or(NO_CACHE)
    }

    // Persist loss of rights even if the operator declines the review or
    // has only been reading through this pane.
    pub fn inspect(&self, remote_write: Option<bool>) -> Result<()> {
        self.disk.edit(|data| {
            for (id, old) in &mut data.grants {
                if !old.denied && old.profile == self.profile && *id != self.stamp {
                    old.restrict(false);
                } else if *id == self.stamp && remote_write == Some(false) {
                    old.restrict(true);
                }
            }
            Ok(())
        })
    }

    pub fn authorize(&self, writable: bool) -> Result<()> {
        self.disk.edit(|data| self.accept(data, writable, false))
    }

    // Only the explicit release command may restore a denied stamp, and
    // only its reviewed sequence can become eligible for delivery.
    fn accept(&self, data: &mut Ledger, writable: bool, release: bool) -> Result<()> {
        self.binding.validate().map_err(|_| DENIED)?;
        for (id, old) in &mut data.grants {
            if !old.denied && old.profile == self.profile && *id != self.stamp {
                old.restrict(false);
            }
        }
        data.expire();
        if !data.grants.contains_key(&self.stamp) && data.grants.len() >= MAX_GRANTS {
            return Err(QUOTA);
        }
        let saved = data
            .grants
            .entry(self.stamp.clone())
            .or_insert_with(|| Saved {
                binding: self.binding.clone(),
                profile: self.profile.clone(),
                denied: false,
                writable,
                rows: BTreeMap::new(),
            });
        if saved.binding != self.binding || saved.denied && !release {
            return Err(DENIED);
        }
        saved.denied = false;
        if !writable {
            saved.restrict(true);
        }
        saved.writable = writable;
        Ok(())
    }

    pub fn deny(&self) -> Result<()> {
        self.disk.edit(|data| {
            if let Some(old) = data.grants.get_mut(&self.stamp) {
                old.restrict(false);
            }
            Ok(())
        })
    }

    // Cache only complete confirmed results, including observed absence.
    // A watch must never replace a pending base before receipt recovery.
    pub fn remember(&self, records: &[(String, Option<Record>)]) -> Result<()> {
        if records.is_empty() {
            return Ok(());
        }
        self.disk.admit(|data| {
            let saved = self.grant(data)?;
            for (key, record) in records {
                if let Some(row) = saved.rows.get(key) {
                    if row.pending() != 0
                        || row.revision() >= record.as_ref().map_or(0, |r| r.revision)
                    {
                        continue;
                    }
                } else if saved.rows.len() >= MAX_KEYS {
                    return Err(QUOTA);
                }
                saved.rows.insert(
                    key.clone(),
                    Row {
                        base: record.clone(),
                        ..Row::default()
                    },
                );
            }
            Ok(())
        })
    }

    fn enqueue(
        &self,
        key: &str,
        expected: u64,
        tail: Option<Uuid>,
        value: Option<Value>,
    ) -> Result<Uuid> {
        if !backend::valid_key(key)
            || value
                .as_ref()
                .is_some_and(|v| backend::bounded_value(v).is_none())
        {
            return Err(super::INVALID_VALUE);
        }
        self.disk.admit(|data| {
            if data.reserved() >= MAX_PENDING {
                return Err(QUOTA);
            }
            let saved = self.grant(data)?;
            if !saved.writable {
                return Err(DENIED);
            }
            let row = saved.rows.get_mut(key).ok_or(NO_CACHE)?;
            if row.blocked.is_some() || row.replacing.is_some() {
                return Err(BLOCKED);
            }
            if expected != row.revision() || tail != row.id() {
                return Err(STALE);
            }
            if expected + row.pending() as u64 >= backend::MAX_REVISION {
                return Err(QUOTA);
            }
            let id = Uuid::new_v4();
            row.edits.push_back(Edit {
                id,
                value,
                issued_at: None,
            });
            Ok(id)
        })
    }

    fn begin(&self, key: &str) -> Result<Option<Flight>> {
        self.disk.edit(|data| {
            let saved = self.grant(data)?;
            if !saved.writable && self.operator_key.as_deref() != Some(key) {
                return Ok(None);
            }
            let Some(row) = saved.rows.get_mut(key).filter(|r| r.blocked.is_none()) else {
                return Ok(None);
            };
            let expected = row.revision();
            let Some(first) = row.edits.front_mut() else {
                return Ok(None);
            };
            first.issued_at.get_or_insert_with(now);
            Ok(Some(Flight {
                edit: first.clone(),
                expected,
                key: key.to_owned(),
            }))
        })
    }

    fn finish(&self, flight: &Flight, reply: &Change, immediate: bool) -> Result<()> {
        self.disk.edit(|data| {
            let row = self.grant(data)?.rows.get_mut(&flight.key).ok_or(STALE)?;
            if row.edits.front() != Some(&flight.edit) || row.revision() != flight.expected {
                return Err(STALE);
            }
            match reply {
                Change::Committed(record)
                    if record.revision == flight.expected + 1
                        && record.value == flight.edit.value =>
                {
                    row.base = Some(record.clone());
                    row.edits.pop_front();
                    row.replacing = None;
                    if row.edits.is_empty() {
                        row.blocked = None;
                    }
                }
                Change::Conflict(_) | Change::Rejected if row.replacing.is_some() => {
                    row.restore_conflict();
                }
                // A failed immediate conditional write has not been
                // acknowledged locally. Preserve normal conflict semantics.
                Change::Conflict(_) | Change::Rejected if immediate && row.edits.len() == 1 => {
                    row.edits.clear();
                    row.blocked = None;
                }
                Change::Conflict(_) => row.blocked = Some(Block::Conflict),
                Change::Rejected => row.block(Block::Rejected),
                _ => row.block(Block::Uncertain),
            }
            Ok(())
        })
    }
}

impl Journal {
    // All receipt-capable writes take this path, including a write begun
    // online. A dropped response is indistinguishable from a failed send.
    pub fn submit(
        &self,
        client: &Client,
        connected: bool,
        key: &str,
        value: Option<Value>,
        expected: u64,
        tail: Option<Uuid>,
    ) -> Result<Option<Change>> {
        client.validate_local()?;
        let guard = if connected {
            self.disk.delivery(&self.stamp)?
        } else {
            None
        };
        let id = self.enqueue(key, expected, tail, value)?;
        if guard.is_some()
            && let Some(first) = self.begin(key)?
        {
            let mine = first.edit.id == id;
            let response = self.deliver(client, &first, mine)?;
            if mine {
                return Ok(Some(response));
            }
        }
        Ok(None)
    }

    pub fn replay(&self, client: &Client, saved: &Saved) -> Result<()> {
        if saved.pending() == saved.blocked() || !saved.writable {
            return Ok(());
        }
        let Some(_guard) = self.disk.delivery(&self.stamp)? else {
            return Ok(());
        };
        // Give each key a turn. An unrelated conflict cannot stop a later key.
        for (key, _) in saved
            .rows
            .iter()
            .filter(|(_, r)| r.pending() > 0 && r.blocked.is_none())
            .take(super::MAX_WRITES)
        {
            client.validate_local()?;
            if let Some(first) = self.begin(key)? {
                self.deliver(client, &first, false)?;
            }
        }
        Ok(())
    }

    fn deliver(&self, client: &Client, flight: &Flight, immediate: bool) -> Result<Change> {
        let reply = client.apply(
            &flight.key,
            flight.edit.value.clone(),
            flight.expected,
            flight.edit.id,
            flight.edit.issued_at.expect("persisted attempt"),
        )?;
        self.finish(flight, &reply, immediate)?;
        Ok(reply)
    }
}
