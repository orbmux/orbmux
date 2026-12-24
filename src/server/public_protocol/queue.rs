//! An explicit queue belongs to the originating orb. A list or receipt
//! contains metadata only. Only operator review can return the saved input.
mod delivery;
pub(super) use delivery::Delivery;

use super::{
    Access, Error, Operation, Runtime, Success, VERSION, bearer_token, blocking, check_access,
};
use crate::{
    config::address_parts,
    integrations, mesh,
    model::{check_text, now},
    offline::{Entry, Policy, State},
};
use axum::{
    Json,
    extract::{State as Server, rejection::JsonRejection},
    http::{HeaderMap, header},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use uuid::Uuid;

pub(in crate::server) use delivery::worker;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Add {
    thread: String,
    text: String,
    operation_id: Uuid,
    #[serde(default = "day")]
    ttl_seconds: u64,
}

fn day() -> u64 {
    86400
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    operation_id: Uuid,
}

type Body<T> = Result<Json<T>, JsonRejection>;
type Reply = Result<Json<Success<Value>>, Error>;

fn response(data: Value) -> Reply {
    Ok(Json(Success {
        version: VERSION,
        data,
    }))
}

fn fingerprint(id: Uuid, thread: &str, text: &str, ttl: u64) -> [u8; 32] {
    let encoded =
        serde_json::to_vec(&("orbmux.queue.v1", id, thread, text, ttl)).expect("queue fields");
    Sha256::digest(encoded).into()
}

fn visible_state(entry: &Entry, time: u64) -> State {
    match entry.state {
        State::Pending | State::Held | State::Blocked if time >= entry.expires_at => State::Expired,
        state => state,
    }
}

fn item(id: Uuid, entry: &Entry, time: u64) -> Value {
    json!({
        "thread":entry.thread, "session":entry.session, "operation_id":id,
        "destination_id":entry.destination_id, "policy":entry.policy, "state":visible_state(entry,time),
        "created_at":entry.created_at,"expires_at":entry.expires_at,
    })
}

struct Caller {
    owner: Option<String>,
    access: Access,
}

impl Caller {
    fn from_request(host: &Runtime, headers: &HeaderMap, submit: bool) -> Result<Self, Error> {
        let token = bearer_token(headers).ok_or(Error::Unauthorized)?;
        let access = check_access(host, token, Operation::Queue)?;
        if submit && !access.operations.contains(&Operation::Submit) {
            return Err(Error::Forbidden);
        }
        let owner = (token != host.config.control_token).then(|| integrations::digest(token));
        Ok(Self { owner, access })
    }

    fn visibility(&self, host: &Runtime) -> Result<impl Fn(&Entry) -> bool + '_, Error> {
        let allows = self
            .access
            .scope
            .filter(&host.config)
            .map_err(|_| Error::Internal)?;
        Ok(move |entry: &Entry| {
            let execution = entry
                .thread
                .split_once('/')
                .expect("validated queue address")
                .0;
            (self.owner.is_none() || self.owner == entry.owner)
                && allows(&entry.thread, &entry.session, execution)
        })
    }
}

pub(super) async fn list(Server(host): Server<Arc<Runtime>>, headers: HeaderMap) -> Reply {
    let items = blocking(move || {
        let caller = Caller::from_request(&host, &headers, false)?;
        let visible = caller.visibility(&host)?;
        let threads = host.lock();
        let time = now();
        let mut rows: Vec<_> = threads
            .store
            .data
            .offline_queue
            .iter()
            .filter(|(_, e)| visible(e))
            .collect();
        rows.sort_by_key(|(id, e)| (e.created_at, **id));
        Ok::<_, Error>(
            rows.into_iter()
                .map(|(id, e)| item(*id, e, time))
                .collect::<Vec<_>>(),
        )
    })
    .await??;
    response(json!({"items":items}))
}

fn resolve(host: &Runtime, thread: &str, execution: &str) -> Result<(Uuid, String), Error> {
    if execution == host.config.host() {
        return Err(Error::QueueUnavailable);
    }
    let snapshot = host.events.snapshot()?;
    if let Some(paths) = snapshot.routes.routes.get(execution) {
        let row = snapshot.row(thread).ok_or(Error::QueueUnavailable)?;
        let target = paths
            .first()
            .and_then(|p| p.destination.path.last())
            .ok_or(Error::QueueUnavailable)?;
        return Ok((target.id, row.session.clone()));
    }
    let (id, session) = mesh::last_target(&host.config, thread).ok_or(Error::QueueUnavailable)?;
    if !host.events.allows_queue_history(execution, &session)? {
        return Err(Error::QueueUnavailable);
    }
    Ok((id, session))
}

fn enqueue(host: &Runtime, headers: &HeaderMap, request: Add) -> Result<Value, Error> {
    let caller = Caller::from_request(host, headers, true)?;
    let Add {
        thread,
        text,
        operation_id: id,
        ttl_seconds: ttl,
    } = request;
    let (execution, _) = address_parts(&thread).map_err(|_| Error::InvalidRequest)?;
    check_text(&text).map_err(|_| Error::InvalidRequest)?;
    if id.is_nil() || !(1..=2592000).contains(&ttl) {
        return Err(Error::InvalidRequest);
    }
    let policy = host.config.offline.policy(execution);
    let origin_id = host.config.mesh.as_ref().ok_or(Error::Forbidden)?.id;
    let fingerprint = fingerprint(id, &thread, &text, ttl);
    let visible = caller.visibility(host)?;
    let mut threads = host.lock();
    let store = &mut threads.store;
    if let Some(entry) = store.data.offline_queue.get(&id) {
        if entry.owner != caller.owner || !visible(entry) {
            return Err(Error::QueueUnavailable);
        }
        if entry.fingerprint != fingerprint || origin_id != entry.origin_id {
            return Err(Error::OperationConflict);
        }
        // A replay of add cannot renew a deadline, change the destination
        // or reactivate a cancelled or completed operation.
        return Ok(item(id, entry, now()));
    }
    if policy == Policy::Reject {
        return Err(Error::QueueRejected);
    }
    let (destination_id, session) = resolve(host, &thread, execution)?;
    let created_at = now();
    let entry = Entry {
        thread,
        session,
        destination_id,
        origin_id,
        owner: caller.owner.clone(),
        text: Some(text),
        fingerprint,
        policy,
        state: if policy == Policy::Auto {
            State::Pending
        } else {
            State::Held
        },
        created_at,
        expires_at: created_at + ttl,
    };
    if !visible(&entry) {
        return Err(Error::QueueUnavailable);
    }
    if store.data.prompt_operations.contains_key(&id) {
        return Err(Error::OperationConflict);
    }
    let result = item(id, &entry, created_at);
    store
        .save_queue_entry(id, entry)
        .map_err(|_| Error::Internal)?;
    Ok(result)
}

pub(super) async fn add(
    Server(host): Server<Arc<Runtime>>,
    headers: HeaderMap,
    body: Body<Add>,
) -> Reply {
    let Json(request) = body.map_err(|_| Error::InvalidRequest)?;
    response(blocking(move || enqueue(&host, &headers, request)).await??)
}

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Show,
    Cancel,
    Release,
}

async fn act(host: Arc<Runtime>, headers: HeaderMap, body: Body<Key>, action: Action) -> Reply {
    let Json(Key { operation_id: id }) = body.map_err(|_| Error::InvalidRequest)?;
    if id.is_nil() {
        return Err(Error::InvalidRequest);
    }
    let server = host.clone();
    let entry = blocking(move || {
        let caller = Caller::from_request(&server, &headers, action == Action::Release)?;
        if action == Action::Show && caller.owner.is_some() {
            return Err(Error::Forbidden);
        }
        let visible = caller.visibility(&server)?;
        let mut threads = server.lock();
        let store = &mut threads.store;
        let mut entry = store
            .data
            .offline_queue
            .get(&id)
            .filter(|e| visible(e))
            .cloned()
            .ok_or(Error::QueueUnavailable)?;
        if action == Action::Cancel && entry.state != State::Cancelled {
            if !matches!(
                visible_state(&entry, now()),
                State::Pending | State::Held | State::Blocked
            ) {
                return Err(Error::QueueConflict);
            }
            entry.text = None;
            entry.state = State::Cancelled;
            store
                .save_queue_entry(id, entry.clone())
                .map_err(|_| Error::Internal)?;
        }
        Ok::<_, Error>(entry)
    })
    .await??;
    if action == Action::Release && entry.state != State::Delivered {
        // A disconnected HTTP client must not strand an active delivery.
        let result = tokio::spawn(delivery::deliver(host, id, entry))
            .await
            .map_err(|_| Error::Internal)??;
        return response(item(id, &result, now()));
    }
    let time = now();
    let mut data = item(id, &entry, time);
    if action == Action::Show
        && time < entry.expires_at
        && let Some(text) = entry.text
    {
        data["text"] = json!(text);
    }
    response(data)
}

pub(super) async fn show(
    Server(host): Server<Arc<Runtime>>,
    headers: HeaderMap,
    body: Body<Key>,
) -> Result<impl axum::response::IntoResponse, Error> {
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        act(host, headers, body, Action::Show).await?,
    ))
}
pub(super) async fn cancel(
    Server(host): Server<Arc<Runtime>>,
    headers: HeaderMap,
    body: Body<Key>,
) -> Reply {
    act(host, headers, body, Action::Cancel).await
}
pub(super) async fn release(
    Server(host): Server<Arc<Runtime>>,
    headers: HeaderMap,
    body: Body<Key>,
) -> Reply {
    act(host, headers, body, Action::Release).await
}
