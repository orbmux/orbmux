//! Shared checkout destinations are operator-controlled. Buffer pins stay
//! with the editor and grant no permission to read or change their target.
use super::{
    Access, Error, Operation, Runtime, Success, VERSION, bearer_token, blocking, check_access,
    routing, targeted,
};
use crate::{
    bindings::{pinned_thread, valid_key},
    config::address_parts,
    store::Store,
};
use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::HeaderMap,
};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

// An explicit null must never disable a precondition.
pub(super) fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Clone)]
pub(super) struct Guard {
    pin: String,
    project: Option<String>,
}

impl Guard {
    pub(super) fn parse(
        access: &Access,
        thread: &str,
        pin: Option<String>,
        project: Option<String>,
    ) -> Result<Option<Self>, Error> {
        if pin.is_none() && project.is_none() {
            return Ok(None);
        }
        if !access.operations.contains(&Operation::Bindings) {
            return Err(Error::Forbidden);
        }
        let pin = pin.ok_or(Error::InvalidRequest)?;
        if pinned_thread(&pin) != Some(thread) || project.as_deref().is_some_and(|p| !valid_key(p))
        {
            return Err(Error::InvalidRequest);
        }
        Ok(Some(Self { pin, project }))
    }

    pub(super) fn verify(
        &self,
        host: &Runtime,
        store: &Store,
        thread: &str,
        session: &str,
        destination: Option<Uuid>,
    ) -> Result<(), Error> {
        let saved = &store.data.bindings;
        if self
            .project
            .as_ref()
            .is_some_and(|p| saved.get(p) != Some(&self.pin))
            || saved.pin(&host.config, thread, session, destination) != self.pin
        {
            return Err(Error::BindingConflict);
        }
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Set {
    thread: String,
    project: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Clear {
    project: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Resolve {
    #[serde(default, deserialize_with = "present")]
    thread: Option<String>,
    #[serde(default, deserialize_with = "present")]
    binding: Option<String>,
    #[serde(default, deserialize_with = "present")]
    project: Option<String>,
}

enum Selection {
    Explicit(String),
    Buffer(String),
    Project(String),
    Set(Set),
}

type Reply = Result<Json<Success<Value>>, Error>;

fn response(data: Value) -> Reply {
    Ok(Json(Success {
        version: VERSION,
        data,
    }))
}

fn operator(host: &Runtime, headers: &HeaderMap) -> Result<(), Error> {
    if bearer_token(headers) != Some(&host.config.control_token) {
        return Err(Error::Forbidden);
    }
    Ok(())
}

pub(super) async fn clear(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
    body: Result<Json<Clear>, JsonRejection>,
) -> Reply {
    operator(&host, &headers)?;
    let Json(Clear { project }) = body.map_err(|_| Error::InvalidRequest)?;
    if !valid_key(&project) {
        return Err(Error::InvalidRequest);
    }
    let data = blocking(move || {
        let mut threads = host.lock();
        let store = &mut threads.store;
        // An archived or removed thread must still be possible to unbind.
        if store.data.bindings.get(&project).is_some() {
            store
                .save_binding(project.clone(), None)
                .map_err(|_| Error::Internal)?;
        }
        Ok::<_, Error>(json!({"project":project,"cleared":true}))
    })
    .await??;
    response(data)
}

pub(super) async fn set(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
    body: Result<Json<Set>, JsonRejection>,
) -> Reply {
    operator(&host, &headers)?;
    let Json(request) = body.map_err(|_| Error::InvalidRequest)?;
    if !valid_key(&request.project) {
        return Err(Error::InvalidRequest);
    }
    response(blocking(move || select(&host, &headers, Selection::Set(request))).await??)
}

pub(super) async fn resolve(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
    body: Result<Json<Resolve>, JsonRejection>,
) -> Reply {
    let Json(query) = body.map_err(|_| Error::InvalidRequest)?;
    let selection = match (query.thread, query.binding, query.project) {
        (Some(t), None, None) => Selection::Explicit(t),
        (None, Some(pin), None) => Selection::Buffer(pin),
        (None, None, Some(key)) if valid_key(&key) => Selection::Project(key),
        _ => return Err(Error::InvalidRequest),
    };
    response(blocking(move || select(&host, &headers, selection)).await??)
}

fn unavailable(error: Error) -> Error {
    match error {
        Error::Unavailable | Error::RouteUnavailable => Error::BindingUnavailable,
        other => other,
    }
}

fn select(host: &Runtime, headers: &HeaderMap, selection: Selection) -> Result<Value, Error> {
    let token = bearer_token(headers).ok_or(Error::Unauthorized)?;
    let access = check_access(host, token, Operation::Bindings)?;
    let (source, project, expected, thread) = match &selection {
        Selection::Set(request) => (
            "project",
            Some(&request.project),
            None,
            request.thread.clone(),
        ),
        Selection::Explicit(t) => ("explicit", None, None, t.clone()),
        Selection::Buffer(pin) => (
            "buffer",
            None,
            Some(pin.clone()),
            pinned_thread(pin).ok_or(Error::InvalidRequest)?.to_owned(),
        ),
        Selection::Project(key) => {
            let threads = host.lock();
            let pin = threads
                .store
                .data
                .bindings
                .get(key)
                .ok_or(Error::BindingUnavailable)?;
            let t = pinned_thread(pin).ok_or(Error::BindingConflict)?;
            ("project", Some(key), Some(pin.to_owned()), t.to_owned())
        }
    };
    let (execution, _) = address_parts(&thread).map_err(|_| Error::InvalidRequest)?;
    let (mut threads, session, destination) = if execution == host.config.host() {
        let threads = targeted::target(host, &access, headers, &thread).map_err(unavailable)?;
        let context = &threads
            .store
            .data
            .thread(&thread)
            .map_err(|_| Error::BindingUnavailable)?
            .context;
        let session = format!("{}/{}", context.session_host, context.session_id);
        (threads, session, None)
    } else {
        let hop = routing::plan(host, &access, headers, &thread, None).map_err(unavailable)?;
        (host.lock(), hop.session, Some(hop.destination))
    };
    let store = &mut threads.store;
    let pin = store
        .data
        .bindings
        .pin(&host.config, &thread, &session, destination);
    if let Some(expected) = expected {
        // The shared mapping may have changed while we checked the target.
        if pin != expected
            || project.is_some_and(|key| store.data.bindings.get(key) != Some(&expected))
        {
            return Err(Error::BindingConflict);
        }
    }
    if let Selection::Set(request) = &selection {
        store
            .save_binding(request.project.clone(), Some(pin.clone()))
            .map_err(|_| Error::Internal)?;
    }
    let mut data = json!({"source":source,"thread":thread,"session":session,"binding":pin});
    if let Some(key) = project {
        data["project"] = json!(key);
    }
    Ok(data)
}
