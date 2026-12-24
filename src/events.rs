//! One public projection and continuation point per serving daemon.
//! Store, host cache and mesh discovery publish completed observations.
//! Nothing here calls back into a writer or performs I/O under the lock.
use crate::{
    catalog::{Catalog, operator_summary, public_request_kind, public_status, public_thread_name},
    hosts::HostPanel,
    mesh::Table,
    model::ThreadSummary,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet, VecDeque, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::{Arc, Mutex},
};
use tokio::sync::watch;
use uuid::Uuid;

const RETAINED: usize = 1024;

#[derive(Clone, PartialEq, Deserialize, Serialize)]
pub(crate) struct Thread {
    pub(crate) thread: String,
    pub(crate) session: String,
    pub(crate) thread_name: String,
    pub(crate) status: String,
    pub(crate) provider: Option<String>,
    pub(crate) pending_request: Option<String>,
    pub(crate) online: bool,
}

impl Thread {
    pub(crate) fn visible(&self, allows: &impl Fn(&str, &str, &str) -> bool) -> bool {
        let (host, _) = self.thread.split_once('/').expect("validated thread");
        allows(&self.thread, &self.session, host)
    }
}

// Compare lifecycle markers even when successive requests or results have
// identical public summaries. Only the seven public fields enter history.
#[derive(PartialEq)]
struct Markers {
    request: Option<u64>,
    result: Option<Uuid>,
}

#[derive(PartialEq)]
struct Observation {
    row: Thread,
    markers: Option<Markers>,
    running: bool,
}

impl Observation {
    fn new(
        summary: &ThreadSummary,
        names: &BTreeMap<String, String>,
        online: bool,
        running: bool,
    ) -> Self {
        let thread = format!("{}/{}", summary.execution_host, summary.thread_id);
        let request = summary.pending_request.as_ref().map(|request| {
            let mut hash = DefaultHasher::new();
            (&request.turn_id, &request.id).hash(&mut hash);
            hash.finish()
        });
        Self {
            row: Thread {
                thread_name: public_thread_name(summary, names.get(&thread)),
                thread,
                session: format!("{}/{}", summary.session_host, summary.session_id),
                status: public_status(summary.status).into(),
                provider: summary.provider.clone(),
                pending_request: public_request_kind(summary).map(String::from),
                online,
            },
            markers: Some(Markers {
                request,
                result: summary.result_id,
            }),
            running,
        }
    }

    fn local(catalog: &Catalog, key: &str) -> Option<Arc<Self>> {
        let state = catalog.threads.get(key)?;
        if state.archived {
            return None;
        }
        let running = state.turns.last().is_some_and(|t| t.outcome.is_none());
        Some(Arc::new(Self::new(
            &operator_summary(state),
            &catalog.public_thread_names,
            true,
            running,
        )))
    }

    fn mesh(row: &Thread) -> Self {
        Self {
            row: row.clone(),
            markers: None,
            running: row.status == "working" || row.pending_request.is_some(),
        }
    }

    // Mesh observations carry only public fields. Repeated polls of the
    // same request or result cannot establish that a new one arrived.
    fn has_new_request(&self, old: &Self) -> bool {
        match (&self.markers, &old.markers) {
            (Some(new), Some(old)) => new.request.is_some() && new.request != old.request,
            _ => {
                self.row.pending_request.is_some()
                    && self.row.pending_request != old.row.pending_request
            }
        }
    }

    fn has_new_result(&self, old: &Self) -> bool {
        match (&self.markers, &old.markers) {
            (Some(new), Some(old)) => new.result.is_some() && new.result != old.result,
            _ => self.row.status == "ready_for_review" && self.row.status != old.row.status,
        }
    }
}

type Rows = BTreeMap<String, Arc<Observation>>;

#[derive(Default, PartialEq)]
struct Projection {
    rows: Rows,
    archived: HashSet<String>,
    hosts: HashSet<String>,
}

impl Projection {
    fn local(host: &str, catalog: &Catalog) -> Self {
        Self {
            hosts: HashSet::from([host.to_owned()]),
            rows: catalog
                .threads
                .keys()
                .filter_map(|key| Some((key.clone(), Observation::local(catalog, key)?)))
                .collect(),
            archived: catalog
                .sessions()
                .filter(|s| s.session_host == host && s.archived)
                .map(|s| s.key())
                .collect(),
        }
    }

    fn remote<'a>(host: &str, panels: impl Iterator<Item = &'a HostPanel>) -> Option<Self> {
        let mut projection = Self::default();
        for panel in panels {
            if panel.info.host == host || !projection.hosts.insert(panel.info.host.clone()) {
                return None;
            }
            projection.archived.extend(
                panel
                    .sessions
                    .iter()
                    .filter(|s| s.archived)
                    .map(|s| s.key()),
            );
            for summary in panel.threads.iter().filter(|s| !s.archived) {
                // A cached summary carries status, not the live provider claim.
                let running =
                    public_status(summary.status) == "working" || summary.pending_request.is_some();
                let observation = Observation::new(
                    summary,
                    &panel.public_thread_names,
                    panel.info.online,
                    running,
                );
                projection
                    .rows
                    .insert(observation.row.thread.clone(), Arc::new(observation));
            }
        }
        Some(projection)
    }
}

#[derive(Default)]
struct MeshProjection {
    routes: Arc<Table>,
    hosts: HashSet<String>,
    rows: Rows,
}

impl MeshProjection {
    fn new(table: Table) -> Self {
        let rows = table
            .rows()
            .map(|row| (row.thread.clone(), Arc::new(Observation::mesh(row))))
            .collect();
        Self {
            hosts: table.hosts().map(str::to_owned).collect(),
            routes: Arc::new(table),
            rows,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Change {
    previous: Uuid,
    pub cursor: Uuid,
    pub id: Uuid,
    pub kind: &'static str,
    pub row: Thread,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Gap {
    Ambiguous,
    Expired,
}

struct Journal {
    local: Projection,
    // Duplicate execution hosts invalidate the whole view, just as for listing.
    remote: Option<Projection>,
    mesh: Option<MeshProjection>,
    cursor: Uuid,
    changes: VecDeque<Change>,
}

impl Journal {
    fn sources(&self) -> Result<(&Projection, &MeshProjection), Gap> {
        let remote = self.remote.as_ref().ok_or(Gap::Ambiguous)?;
        let mesh = self.mesh.as_ref().ok_or(Gap::Ambiguous)?;
        // A host can own sessions even when it publishes no thread rows.
        if !mesh.hosts.is_disjoint(&self.local.hosts) || !mesh.hosts.is_disjoint(&remote.hosts) {
            return Err(Gap::Ambiguous);
        }
        Ok((remote, mesh))
    }

    fn active(&self) -> Result<Snapshot, Gap> {
        let (remote, mesh) = self.sources()?;
        let rows = self
            .local
            .rows
            .iter()
            .chain(&remote.rows)
            .chain(&mesh.rows)
            .filter(|(_, obs)| !self.hidden(&obs.row.session))
            .map(|(key, obs)| (key.clone(), obs.clone()))
            .collect();
        Ok(Snapshot {
            cursor: self.cursor,
            rows,
            routes: mesh.routes.clone(),
        })
    }

    fn hidden(&self, session: &str) -> bool {
        self.local.archived.contains(session)
            || self
                .remote
                .as_ref()
                .is_none_or(|remote| remote.archived.contains(session))
    }

    fn record(&mut self, kind: &'static str, row: &Thread) {
        if self.changes.len() == RETAINED {
            self.changes.pop_front();
        }
        let previous = self.cursor;
        self.cursor = Uuid::new_v4();
        self.changes.push_back(Change {
            previous,
            cursor: self.cursor,
            id: Uuid::new_v4(),
            kind,
            row: row.clone(),
        });
    }

    fn compare(&mut self, before: Option<&Observation>, after: Option<&Observation>) {
        match (before, after) {
            (Some(old), None) => self.record("thread.removed", &old.row),
            (None, Some(new)) => self.record("thread.created", &new.row),
            (Some(old), Some(new)) => {
                if old.row.session != new.row.session {
                    self.record("thread.removed", &old.row);
                    self.record("thread.created", &new.row);
                    return;
                }
                // One checkpoint can contain both a result and a terminal
                // outcome. A remote host can also reconnect with new work.
                let before = self.cursor;
                if new.row.online != old.row.online {
                    self.record("thread.connectivity", &new.row);
                }
                if new.running && !old.running {
                    self.record("turn.started", &new.row);
                }
                if new.has_new_request(old) {
                    self.record("request.pending", &new.row);
                }
                if new.has_new_result(old) {
                    self.record("result.submitted", &new.row);
                }
                if old.running && !new.running {
                    self.record("turn.finished", &new.row);
                }
                if self.cursor == before && new.row != old.row {
                    self.record("thread.updated", &new.row);
                }
            }
            _ => {}
        }
    }

    fn replace(&mut self, edit: impl FnOnce(&mut Self)) {
        let before = self.active();
        edit(self);
        let (Ok(before), Ok(after)) = (before, self.active()) else {
            // No replay across an interval of ambiguous ownership.
            self.changes.clear();
            self.cursor = Uuid::new_v4();
            return;
        };
        for (key, old) in &before.rows {
            self.compare(Some(old), after.rows.get(key).map(Arc::as_ref));
        }
        for (key, new) in &after.rows {
            if !before.rows.contains_key(key) {
                self.record("thread.created", &new.row);
            }
        }
    }

    fn index(&self, cursor: Uuid) -> Result<usize, Gap> {
        self.sources()?;
        if cursor == self.cursor {
            return Ok(self.changes.len());
        }
        self.changes
            .iter()
            .rposition(|c| c.previous == cursor)
            .ok_or(Gap::Expired)
    }
}

pub(crate) struct Snapshot {
    pub cursor: Uuid,
    pub(crate) routes: Arc<Table>,
    rows: Rows,
}

impl Snapshot {
    pub(crate) fn row(&self, key: &str) -> Option<&Thread> {
        self.rows.get(key).map(|observation| &observation.row)
    }

    pub fn visible(self, allows: impl Fn(&str, &str, &str) -> bool) -> Vec<Thread> {
        self.rows
            .into_values()
            .filter(|o| o.row.visible(&allows))
            .map(|o| o.row.clone())
            .collect()
    }
}

pub(crate) struct Events {
    host: String,
    journal: Mutex<Journal>,
    changed: watch::Sender<()>,
}

impl Events {
    pub fn new(host: &str, catalog: &Catalog) -> Self {
        Self {
            host: host.into(),
            journal: Mutex::new(Journal {
                local: Projection::local(host, catalog),
                remote: Some(Projection::default()),
                mesh: Some(MeshProjection::default()),
                cursor: Uuid::new_v4(),
                changes: VecDeque::new(),
            }),
            changed: watch::channel(()).0,
        }
    }

    fn update(&self, edit: impl FnOnce(&mut Journal)) {
        let mut journal = self.journal.lock().expect("event journal poisoned");
        let before = journal.cursor;
        edit(&mut journal);
        if journal.cursor != before {
            self.changed.send_replace(());
        }
    }

    pub fn catalog(&self, catalog: &Catalog) {
        let next = Projection::local(&self.host, catalog);
        self.update(|j| {
            if j.local != next {
                j.replace(|j| j.local = next);
            }
        });
    }

    pub fn thread(&self, catalog: &Catalog, key: &str) {
        let next = Observation::local(catalog, key);
        self.update(|j| {
            let old = match &next {
                Some(row) => j.local.rows.insert(key.into(), row.clone()),
                None => j.local.rows.remove(key),
            };
            if j.sources().is_err() {
                return;
            }
            let old = old.as_deref().filter(|o| !j.hidden(&o.row.session));
            let new = next.as_deref().filter(|o| !j.hidden(&o.row.session));
            j.compare(old, new);
        });
    }

    pub fn descendants<'a>(&self, panels: impl Iterator<Item = &'a HostPanel>) {
        let next = Projection::remote(&self.host, panels);
        self.update(|j| {
            if j.remote != next {
                j.replace(|j| j.remote = next);
            }
        });
    }

    /// Publish the routes and their selected rows together. An empty table is
    /// a valid view, while conflicting identities invalidate replay.
    pub fn mesh(&self, table: Option<Table>) {
        let next = table.map(MeshProjection::new);
        self.update(|j| {
            if j.mesh.as_ref().map(|m| &m.routes) != next.as_ref().map(|m| &m.routes) {
                j.replace(|j| j.mesh = next);
            }
        });
    }

    pub fn watch(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    // A cached mesh address cannot stand in for a current operator
    // descendant, a live destination or a locally archived session.
    pub fn allows_queue_history(&self, host: &str, session: &str) -> Result<bool, Gap> {
        let journal = self.journal.lock().expect("event journal poisoned");
        let (remote, mesh) = journal.sources()?;
        Ok(host != self.host
            && !remote.hosts.contains(host)
            && !mesh.routes.routes.contains_key(host)
            && !journal.hidden(session))
    }

    pub fn check_identities(&self) -> Result<(), Gap> {
        let journal = self.journal.lock().expect("event journal poisoned");
        journal.sources().map(|_| ())
    }

    pub fn mesh_routes(&self) -> Result<Arc<Table>, Gap> {
        let journal = self.journal.lock().expect("event journal poisoned");
        Ok(journal.sources()?.1.routes.clone())
    }

    pub fn snapshot(&self) -> Result<Snapshot, Gap> {
        self.journal
            .lock()
            .expect("event journal poisoned")
            .active()
    }

    pub fn start(&self, after: Option<Uuid>) -> Result<Uuid, Gap> {
        let journal = self.journal.lock().expect("event journal poisoned");
        let cursor = after.unwrap_or(journal.cursor);
        journal.index(cursor)?;
        Ok(cursor)
    }

    // Advance past hidden records without returning them. A slow consumer
    // must detect eviction even if it missed a wakeup or has been idle.
    pub fn next(
        &self,
        cursor: &mut Uuid,
        through: Uuid,
        allows: impl Fn(&str, &str, &str) -> bool,
    ) -> Result<Option<Change>, Gap> {
        let journal = self.journal.lock().expect("event journal poisoned");
        let index = journal.index(*cursor)?;
        // The upper bound was captured before looking up permissions. A
        // later commit needs its own authorization, even on a busy stream.
        let end = journal.index(through)?;
        if end < index {
            return Err(Gap::Expired);
        }
        for change in journal.changes.range(index..end) {
            *cursor = change.cursor;
            if change.row.visible(&allows) {
                return Ok(Some(change.clone()));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
