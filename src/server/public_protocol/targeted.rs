//! The execution orb rechecks scope and session ownership against its
//! authoritative thread, including for requests that crossed a relay.
use super::{Access, Error, Operation, Runtime, Success, VERSION, bindings, blocking, routing};
use crate::{
    config::address_parts, model::State as Thread, runtime::Threads,
    server::excerpts::verified_turns,
};
use axum::{
    Extension, Json,
    extract::{Query, State, rejection::QueryRejection},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, MutexGuard};

pub(super) fn target<'a>(
    host: &'a Runtime,
    access: &Access,
    headers: &HeaderMap,
    key: &str,
) -> Result<MutexGuard<'a, Threads>, Error> {
    let (execution, _) = address_parts(key).map_err(|_| Error::InvalidRequest)?;
    if execution != host.config.host() {
        return Err(Error::Unavailable);
    }
    let visible = access
        .scope
        .filter(&host.config)
        .map_err(|_| Error::Internal)?;
    let mut threads = host.lock();
    let thread = threads
        .store
        .data
        .thread(key)
        .map_err(|_| Error::Unavailable)?;
    let owner = &thread.context.session_host;
    let session = format!("{}/{}", owner, thread.context.session_id);
    if !visible(key, &session, execution) {
        return Err(Error::Unavailable);
    }
    routing::verify_local(host, headers, &session)?;
    if owner != execution {
        // Host discovery locks the cache before the catalog. Release the
        // catalog here and verify the binding again under the final lock.
        let mut published = threads
            .store
            .data
            .session(&session)
            .map_err(|_| Error::Unavailable)?
            .clone();
        drop(threads);
        host.hosts
            .apply_archive_flags(std::slice::from_mut(&mut published))?;
        if published.archived {
            return Err(Error::Unavailable);
        }
        threads = host.lock();
    }
    let catalog = &threads.store.data;
    let thread = catalog.thread(key).map_err(|_| Error::Unavailable)?;
    if thread.archived
        || thread.thread != key
        || format!(
            "{}/{}",
            thread.context.session_host, thread.context.session_id
        ) != session
        || catalog
            .session(&session)
            .map_err(|_| Error::Unavailable)?
            .archived
        || catalog.allow_placement(&session).is_err()
    {
        return Err(Error::Unavailable);
    }
    Ok(threads)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    thread: String,
    #[serde(default, deserialize_with = "bindings::present")]
    binding: Option<String>,
    #[serde(default, deserialize_with = "bindings::present")]
    project: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Conversation {
    thread: String,
    messages: Vec<Message>,
}

#[derive(Deserialize, Serialize)]
struct Message {
    turn_id: String,
    role: String,
    text: String,
}

fn messages(thread: &Thread) -> Vec<Message> {
    let mut messages = Vec::new();
    for verified in verified_turns(thread).collect::<Vec<_>>().into_iter().rev() {
        let mut push = |role: &str, text: &str| {
            messages.push(Message {
                turn_id: verified.turn.id.clone(),
                role: role.to_owned(),
                text: text.to_owned(),
            })
        };
        if let Some(text) = verified.user {
            push("user", text);
        }
        for text in verified.replies() {
            if !verified.is_submission(text) {
                push("assistant", text);
            }
        }
        for (_, text) in verified.turn.submissions() {
            push("result", text);
        }
    }
    messages
}

pub(super) async fn conversation(
    State(host): State<Arc<Runtime>>,
    Extension(access): Extension<Access>,
    headers: HeaderMap,
    query: Result<Query<Selection>, QueryRejection>,
) -> Result<Json<Success<Conversation>>, Error> {
    let Query(Selection {
        thread,
        binding,
        project,
    }) = query.map_err(|_| Error::InvalidRequest)?;
    let guard = bindings::Guard::parse(&access, &thread, binding, project)?;
    if address_parts(&thread).map_err(|_| Error::InvalidRequest)?.0 != host.config.host() {
        let relay = host.clone();
        let key = thread.clone();
        let hop = blocking(move || routing::plan(&relay, &access, &headers, &key, None)).await??;
        let data: Conversation = hop
            .forward(
                &host,
                Operation::Conversation,
                &thread,
                None,
                guard.as_ref(),
            )
            .await?;
        if data.thread != thread
            || data.messages.iter().any(|m| {
                m.turn_id.is_empty() || !matches!(m.role.as_str(), "user" | "assistant" | "result")
            })
        {
            return Err(Error::RouteUnavailable);
        }
        return Ok(Json(Success {
            version: VERSION,
            data,
        }));
    }
    let data = blocking(move || -> Result<_, Error> {
        let threads = target(&host, &access, &headers, &thread)?;
        let state = threads
            .store
            .data
            .thread(&thread)
            .map_err(|_| Error::Unavailable)?;
        if let Some(guard) = guard {
            let session = format!(
                "{}/{}",
                state.context.session_host, state.context.session_id
            );
            guard.verify(&host, &threads.store, &thread, &session, None)?;
        }
        Ok(Conversation {
            thread,
            messages: messages(state),
        })
    })
    .await??;
    Ok(Json(Success {
        version: VERSION,
        data,
    }))
}
