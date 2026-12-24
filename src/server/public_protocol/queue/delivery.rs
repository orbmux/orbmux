//! No network I/O under the catalog lock. The durable Sending checkpoint
//! is the boundary between cancellable work and a possible remote effect.
use super::super::prompts;
use super::{
    Access, Entry, Error, Operation, Policy, Runtime, State, blocking, fingerprint, visible_state,
};
use crate::{config::address_parts, integrations, model::now};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;

pub(in crate::server::public_protocol) struct Delivery {
    id: Uuid,
    entry: Entry,
    claimed: AtomicBool,
    started: AtomicBool,
    lost: AtomicBool,
}

impl Delivery {
    pub(in crate::server::public_protocol) fn authorize(
        &self,
        host: &Runtime,
    ) -> Result<Access, Error> {
        let entry = &self.entry;
        let (execution, _) = address_parts(&entry.thread).map_err(|_| Error::QueueUnavailable)?;
        if host.config.mesh.as_ref().map(|m| m.id) != Some(entry.origin_id)
            || execution == host.config.host()
        {
            return Err(Error::OperationConflict);
        }
        if host.config.offline.policy(execution) == Policy::Reject {
            return Err(Error::QueueRejected);
        }
        if now() >= entry.expires_at {
            return Err(Error::QueueConflict);
        }
        let access = match &entry.owner {
            None => Access::operator(),
            Some(digest) => integrations::lookup_digest(&host.config, digest)
                .map_err(|_| Error::Internal)?
                .ok_or(Error::Forbidden)?,
        };
        if !access.operations.contains(&Operation::Queue)
            || !access.operations.contains(&Operation::Submit)
        {
            return Err(Error::Forbidden);
        }
        let allows = access
            .scope
            .filter(&host.config)
            .map_err(|_| Error::Internal)?;
        if !allows(&entry.thread, &entry.session, execution) {
            return Err(Error::Forbidden);
        }
        let snapshot = host.events.snapshot()?;
        let path = snapshot
            .routes
            .routes
            .get(execution)
            .and_then(|v| v.first())
            .ok_or(Error::RouteUnavailable)?;
        if !path.online {
            return Err(Error::RouteUnavailable);
        }
        let row = snapshot.row(&entry.thread).ok_or(Error::Unavailable)?;
        if row.session != entry.session
            || path.destination.path.last().map(|n| n.id) != Some(entry.destination_id)
        {
            return Err(Error::OperationConflict);
        }
        drop(allows);
        Ok(access)
    }

    pub(in crate::server::public_protocol) fn claim(
        &self,
        host: &Runtime,
        destination: Uuid,
        session: &str,
    ) -> Result<(), Error> {
        if destination != self.entry.destination_id || session != self.entry.session {
            return Err(Error::OperationConflict);
        }
        let mut threads = host.lock();
        let store = &mut threads.store;
        let current = store
            .data
            .offline_queue
            .get(&self.id)
            .ok_or(Error::QueueUnavailable)?;
        if current.expires_at <= now() || current.fingerprint != self.entry.fingerprint {
            return Err(Error::QueueConflict);
        }
        if self.claimed.load(Ordering::Relaxed) {
            // ORB-48 may send the same ID through one alternate hop.
            if current.state != State::Sending {
                return Err(Error::QueueConflict);
            }
        } else {
            if current.state != self.entry.state {
                return Err(Error::QueueConflict);
            }
            let mut sending = current.clone();
            sending.state = State::Sending;
            store
                .save_queue_entry(self.id, sending)
                .map_err(|_| Error::Internal)?;
            self.claimed.store(true, Ordering::Relaxed);
        }
        drop(threads);
        // A preflight, waiting for the lock, or the checkpoint itself can
        // outlast a grant or the deadline. Recheck before each transmission.
        self.authorize(host)?;
        if self.entry.expires_at <= now() {
            return Err(Error::QueueConflict);
        }
        self.started.store(true, Ordering::Relaxed);
        Ok(())
    }

    pub(in crate::server::public_protocol) fn lost_reply(&self) {
        if self.started.load(Ordering::Relaxed) {
            self.lost.store(true, Ordering::Relaxed);
        }
    }

    fn finish(&self, host: &Runtime, result: Result<(), Error>) -> Result<Entry, Error> {
        let mut threads = host.lock();
        let store = &mut threads.store;
        let current = store
            .data
            .offline_queue
            .get(&self.id)
            .ok_or(Error::QueueUnavailable)?;
        let claimed = self.claimed.load(Ordering::Relaxed);
        let expected = if claimed {
            State::Sending
        } else {
            self.entry.state
        };
        if current.state != expected {
            return Err(Error::QueueConflict);
        }
        let mut entry = current.clone();
        let state = match &result {
            Ok(()) => State::Delivered,
            // A later rejection cannot rule out acceptance via an earlier path.
            Err(_) if self.entry.state == State::Uncertain || self.lost.load(Ordering::Relaxed) => {
                State::Uncertain
            }
            Err(Error::LinkLost | Error::RouteUnavailable | Error::Internal)
                if self.started.load(Ordering::Relaxed) =>
            {
                State::Uncertain
            }
            Err(Error::LinkLost | Error::RouteUnavailable | Error::Internal) => self.entry.state,
            Err(_) => State::Blocked,
        };
        let time = now();
        entry.state = state;
        entry.state = visible_state(&entry, time);
        if state == State::Delivered || time >= entry.expires_at {
            entry.text = None;
        }
        if (current.state != entry.state || current.text.is_some() != entry.text.is_some())
            && store.save_queue_entry(self.id, entry.clone()).is_err()
        {
            // The durable sending record already recovers as uncertain.
            // Apply the same rule in memory now that the attempt has ended.
            if claimed && let Some(saved) = store.data.offline_queue.get_mut(&self.id) {
                saved.state = State::Uncertain;
            }
            return Err(Error::Internal);
        }
        if claimed && state == State::Uncertain {
            return Ok(entry);
        }
        result.map(|_| entry)
    }
}

pub(super) async fn deliver(host: Arc<Runtime>, id: Uuid, entry: Entry) -> Result<Entry, Error> {
    if !matches!(
        entry.state,
        State::Held | State::Pending | State::Blocked | State::Uncertain
    ) || now() >= entry.expires_at
    {
        return Err(Error::QueueConflict);
    }
    let text = entry.text.clone().ok_or(Error::QueueConflict)?;
    let thread = entry.thread.clone();
    if entry.fingerprint != fingerprint(id, &thread, &text, entry.expires_at - entry.created_at) {
        return Err(Error::OperationConflict);
    }
    let delivery = Arc::new(Delivery {
        id,
        entry,
        claimed: AtomicBool::new(false),
        started: AtomicBool::new(false),
        lost: AtomicBool::new(false),
    });
    let result = prompts::submit_queued(host.clone(), delivery.clone(), thread, text, id).await;
    blocking(move || delivery.finish(&host, result)).await?
}

// Expiry is independent of connectivity. An uncertain result stays
// uncertain even after its input is no longer available for a retry.
fn sweep(host: &Runtime, idle: bool) -> Result<Vec<Uuid>, Error> {
    let mut threads = host.lock();
    let store = &mut threads.store;
    let time = now();
    let mut expired = Vec::new();
    let mut ready = Vec::new();
    let routes = std::cell::LazyCell::new(|| host.events.mesh_routes().ok());
    for (&id, entry) in &store.data.offline_queue {
        if time >= entry.expires_at && entry.state != State::Sending && entry.text.is_some() {
            let mut cleared = entry.clone();
            cleared.state = visible_state(entry, time);
            cleared.text = None;
            expired.push((id, cleared));
        } else if idle
            && entry.state == State::Pending
            && let Some(view) = routes.as_ref()
            && let Ok((execution, _)) = address_parts(&entry.thread)
            && view
                .routes
                .get(execution)
                .and_then(|r| r.first())
                .is_some_and(|p| p.online)
        {
            ready.push((entry.created_at, id));
        }
    }
    store
        .save_queue_entries(expired)
        .map_err(|_| Error::Internal)?;
    ready.sort_unstable();
    Ok(ready.into_iter().map(|(_, id)| id).collect())
}

async fn dispatch(host: Arc<Runtime>, ready: Vec<Uuid>) {
    for id in ready {
        // Do not keep a whole batch of private inputs alive while waiting
        // for the first peer. An operator may have cancelled another item.
        let server = host.clone();
        let entry = blocking(move || {
            server
                .lock()
                .store
                .data
                .offline_queue
                .get(&id)
                .filter(|e| e.state == State::Pending)
                .cloned()
        })
        .await;
        if let Ok(Some(entry)) = entry {
            let _ = deliver(host.clone(), id, entry).await;
        }
    }
}

pub(in crate::server) async fn worker(host: Arc<Runtime>) {
    // At most one background batch at a time. Slow peers must not prevent
    // expiration of unrelated items or hold the catalog across an await.
    let mut batches = tokio::task::JoinSet::new();
    loop {
        let _ = batches.try_join_next();
        let idle = batches.is_empty();
        let server = host.clone();
        if let Ok(Ok(ready)) = blocking(move || sweep(&server, idle)).await
            && !ready.is_empty()
        {
            batches.spawn(dispatch(host.clone(), ready));
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, offline::tests::example};
    use serde_json::json;
    use std::fs;

    #[test]
    fn failed_receipt_checkpoint_is_uncertain_without_a_restart() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let mut config: Config = serde_json::from_value(json!({
            "thread":"root/a","listen":"127.0.0.1:32109","workspace":root.path(),
            "control_token":"local-operator-token","worker":["true"]
        }))?;
        config.directory = root.path().into();
        let host = Runtime::open(config)?;
        let id = Uuid::new_v4();
        let mut entry = example();
        entry.state = State::Sending;
        host.lock().store.save_queue_entry(id, entry.clone())?;
        let delivery = Delivery {
            id,
            entry,
            claimed: AtomicBool::new(true),
            started: AtomicBool::new(true),
            lost: AtomicBool::new(false),
        };
        let scratch = root.path().join("state.json.tmp");
        fs::create_dir(&scratch)?;
        assert!(matches!(
            delivery.finish(&host, Ok(())),
            Err(Error::Internal)
        ));
        assert_eq!(
            host.lock().store.data.offline_queue[&id].state,
            State::Uncertain
        );
        fs::remove_dir(&scratch)?;
        assert!(sweep(&host, true).is_ok_and(|ready| ready.is_empty()));
        let threads = host.lock();
        let saved = &threads.store.data.offline_queue[&id];
        assert_eq!(saved.state, State::Uncertain);
        assert!(saved.text.is_none());
        Ok(())
    }
}
