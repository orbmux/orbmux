//! Mesh paths carry identities only. Every address, credential and choice
//! of next hop belongs to the forwarding orb.
use super::prompts::Prompt;
use super::{Access, Error, Operation, Runtime, Success, Thread, VERSION, blocking};
use crate::{
    config::address_parts,
    integrations::Scope,
    mesh::{self, Advertisement, Destination, EXPECTED, Link, Node},
};
use axum::{
    Extension, Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use clap::ValueEnum;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

const ROUTE: &str = "x-orbmux-route";
const SESSION: &str = "x-orbmux-session";

fn field<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, Error> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .map(|v| v.to_str())
        .transpose()
        .map_err(|_| Error::InvalidRequest)?;
    if values.next().is_some() {
        return Err(Error::InvalidRequest);
    }
    Ok(value)
}

pub(super) fn check_headers(
    host: &Runtime,
    headers: &HeaderMap,
    operation: Operation,
    access: &Access,
) -> Result<(), Error> {
    let id = access
        .plugin_data
        .as_ref()
        .map(|binding| binding.daemon_id)
        .or_else(|| host.config.mesh.as_ref().map(|m| m.id));
    let expected = field(headers, EXPECTED)?;
    if let Some(value) = expected
        && !id.is_some_and(|id| Uuid::parse_str(value).ok() == Some(id))
    {
        return Err(Error::AmbiguousHost);
    }
    if operation == Operation::Routes && id.is_none() {
        return Err(Error::Forbidden);
    }
    if headers.contains_key(ROUTE) || headers.contains_key(SESSION) {
        if expected.is_none()
            || field(headers, ROUTE)?.is_none()
            || field(headers, SESSION)?.is_none()
            || !matches!(
                operation,
                Operation::Conversation | Operation::Compose | Operation::Submit
            )
        {
            return Err(Error::InvalidRequest);
        }
        if !access.operations.contains(&Operation::Routes)
            || !access.operations.contains(&Operation::Threads)
        {
            return Err(Error::Forbidden);
        }
    }
    Ok(())
}

struct View {
    paths: Vec<(Vec<Node>, bool)>,
    rows: Vec<Thread>,
}

// Only local and authenticated mesh destinations can be exported. A
// legacy child may be present in the event projection but has no mesh ID.
fn views(host: &Runtime, access: &Access) -> Result<(Node, BTreeMap<String, View>), Error> {
    let local = Node::new(
        host.config.host(),
        host.config.mesh.as_ref().ok_or(Error::Forbidden)?.id,
    );
    let snapshot = host.events.snapshot()?;
    let table = snapshot.routes.clone();
    let allows = access
        .scope
        .filter(&host.config)
        .map_err(|_| Error::Internal)?;
    let mut rows = BTreeMap::<String, Vec<Thread>>::new();
    for row in snapshot.visible(&allows) {
        let (execution, _) = address_parts(&row.thread).map_err(|_| Error::Internal)?;
        rows.entry(execution.into()).or_default().push(row);
    }
    let full = |host: &str| {
        matches!(&access.scope, Scope::Orb)
            || matches!(&access.scope, Scope::Host(name) if name == host)
    };
    let mut entries = BTreeMap::new();
    if full(&local.host) || rows.contains_key(&local.host) {
        entries.insert(
            local.host.clone(),
            View {
                paths: vec![(vec![local.clone()], true)],
                rows: rows.remove(&local.host).unwrap_or_default(),
            },
        );
    }
    for (name, candidates) in &table.routes {
        if !full(name) && !rows.contains_key(name) {
            continue;
        }
        let paths = candidates
            .iter()
            .filter(|c| full(name) || c.destination.rows.iter().any(|r| r.visible(&allows)))
            .map(|c| (c.destination.path.clone(), c.online))
            .collect();
        entries.insert(
            name.clone(),
            View {
                paths,
                rows: rows.remove(name).unwrap_or_default(),
            },
        );
    }
    Ok((local, entries))
}

pub(super) async fn inspect(
    State(host): State<Arc<Runtime>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Success<Value>>, Error> {
    let (_, entries) = blocking(move || views(&host, &access)).await??;
    let mut routes = Vec::with_capacity(entries.len());
    for (host, view) in entries {
        let (chosen, online) = view.paths.first().ok_or(Error::Internal)?;
        let id = chosen.last().ok_or(Error::Internal)?.id;
        let names = |path: &[Node]| path.iter().map(|n| n.host.clone()).collect::<Vec<_>>();
        let paths: Vec<_> = view
            .paths
            .iter()
            .map(|(path, live)| json!({"path": names(path), "online": live}))
            .collect();
        routes.push(json!({
            "host": host,
            "id": id,
            "online": online,
            "selected": online.then(|| names(chosen)),
            "paths": paths,
        }));
    }
    Ok(Json(Success {
        version: VERSION,
        data: json!({"routes":routes}),
    }))
}

pub(super) async fn advertise(
    State(host): State<Arc<Runtime>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Success<Advertisement>>, Error> {
    if !access.operations.contains(&Operation::Threads) {
        return Err(Error::Forbidden);
    }
    let (source, entries) = blocking(move || views(&host, &access)).await??;
    let destinations = entries
        .into_values()
        .filter_map(|view| {
            let (path, online) = view.paths.into_iter().next()?;
            online.then_some(Destination {
                path,
                rows: view.rows,
            })
        })
        .collect();
    Ok(Json(Success {
        version: VERSION,
        data: Advertisement {
            source,
            destinations,
        },
    }))
}

// An incoming route is a precondition, never a request to choose a path.
fn suffix(path: &[Node]) -> String {
    path.iter()
        .map(|n| n.id.to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn verify(headers: &HeaderMap, path: &[Node], session: &str) -> Result<(), Error> {
    if let Some(expected) = field(headers, ROUTE)?
        && (expected != suffix(path) || field(headers, SESSION)? != Some(session))
    {
        return Err(Error::RouteUnavailable);
    }
    Ok(())
}

pub(super) fn verify_local(
    host: &Runtime,
    headers: &HeaderMap,
    session: &str,
) -> Result<(), Error> {
    if let Some(config) = &host.config.mesh {
        host.events.check_identities()?;
        verify(
            headers,
            &[Node::new(host.config.host(), config.id)],
            session,
        )?;
    }
    Ok(())
}

pub(super) struct Hop {
    link: Link,
    token: String,
    path: String,
    pub(super) session: String,
    pub(super) destination: Uuid,
    pub(super) origin: bool,
    pub(super) alternate: bool,
}

pub(super) fn plan(
    host: &Runtime,
    access: &Access,
    headers: &HeaderMap,
    key: &str,
    previous: Option<&Hop>,
) -> Result<Hop, Error> {
    let (execution, _) = address_parts(key).map_err(|_| Error::InvalidRequest)?;
    let mesh = host.config.mesh.as_ref().ok_or(Error::Unavailable)?;
    let snapshot = host.events.snapshot()?;
    let missing = || {
        if previous.is_some() {
            Error::RouteUnavailable
        } else {
            Error::Unavailable
        }
    };
    let row = snapshot.row(key).ok_or_else(missing)?;
    let allows = access
        .scope
        .filter(&host.config)
        .map_err(|_| Error::Internal)?;
    if !row.visible(&allows) {
        return Err(Error::Unavailable);
    }
    let candidates = snapshot.routes.routes.get(execution).ok_or_else(missing)?;
    let choice = if let Some(first) = previous {
        // Only the ingress may choose a second first hop. Both the current
        // selected row and the alternate link must authorize this binding.
        if !first.origin || first.alternate || first.session != row.session {
            return Err(Error::RouteUnavailable);
        }
        candidates
            .iter()
            .find(|candidate| {
                let path = &candidate.destination.path;
                candidate.online
                    && path.get(1).is_some_and(|hop| hop.id != first.link.id)
                    && path.last().is_some_and(|end| end.id == first.destination)
                    && candidate
                        .destination
                        .rows
                        .iter()
                        .any(|r| r.online && r.thread == key && r.session == first.session)
            })
            .ok_or(Error::RouteUnavailable)?
    } else {
        candidates.first().ok_or(Error::Unavailable)?
    };
    if !choice.online || !row.online {
        return Err(Error::RouteUnavailable);
    }
    let path = &choice.destination.path;
    verify(headers, path, &row.session)?;
    let next = path.get(1).ok_or(Error::RouteUnavailable)?;
    let link = mesh
        .links
        .iter()
        .find(|l| l.host == next.host && l.id == next.id)
        .ok_or(Error::RouteUnavailable)?;
    let token = link.token().map_err(|_| Error::Forbidden)?;
    Ok(Hop {
        link: link.clone(),
        token,
        path: suffix(&path[1..]),
        session: row.session.clone(),
        destination: path.last().ok_or(Error::RouteUnavailable)?.id,
        origin: !headers.contains_key(ROUTE),
        alternate: previous.is_some(),
    })
}

#[derive(Deserialize)]
struct Capabilities {
    orb: Node,
    operations: Vec<String>,
    #[serde(default)]
    prompt_operation_ids: bool,
}

impl Capabilities {
    fn permits(&self, operation: Operation) -> bool {
        [
            Operation::Discovery,
            Operation::Routes,
            Operation::Threads,
            operation,
        ]
        .iter()
        .all(|op| {
            let name = op.to_possible_value().expect("public operation");
            self.operations.iter().any(|value| value == name.get_name())
        })
    }
}

async fn send<T: DeserializeOwned>(
    request: reqwest::RequestBuilder,
    limit: usize,
    deadline: Option<Instant>,
) -> Result<T, Error> {
    // Apply the budget to the HTTP exchange. Once we receive a conflict
    // or denial, a slow error body must never convert it into a retry.
    let request = match deadline {
        Some(end) => request.timeout(
            end.checked_duration_since(Instant::now())
                .ok_or(Error::LinkLost)?,
        ),
        None => request,
    };
    let response = request.send().await.map_err(|_| Error::LinkLost)?;
    let status = response.status();
    match status {
        StatusCode::OK => mesh::decode(response, limit)
            .await
            .map_err(|error| match error {
                mesh::ReadError::Transport => Error::LinkLost,
                _ => Error::RouteUnavailable,
            }),
        StatusCode::SERVICE_UNAVAILABLE => match mesh::decode::<Value>(response, 64 * 1024).await {
            Err(mesh::ReadError::LinkLost) => Err(Error::LinkLost),
            _ => Err(Error::RouteUnavailable),
        },
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(Error::Forbidden),
        StatusCode::NOT_FOUND => Err(Error::Unavailable),
        StatusCode::CONFLICT => match mesh::decode::<Value>(response, 64 * 1024).await {
            Err(mesh::ReadError::Rejected(code)) if code == "operation_conflict" => {
                Err(Error::OperationConflict)
            }
            Err(mesh::ReadError::Rejected(code)) if code == "thread_conflict" => {
                Err(Error::Conflict)
            }
            Err(mesh::ReadError::Rejected(code)) if code == "ambiguous_host" => {
                Err(Error::AmbiguousHost)
            }
            _ => Err(Error::RouteUnavailable),
        },
        _ => Err(Error::RouteUnavailable),
    }
}

impl Hop {
    pub(super) async fn forward<T: DeserializeOwned>(
        &self,
        host: &Arc<Runtime>,
        operation: Operation,
        thread: &str,
        prompt: Option<&Prompt>,
        guard: Option<&super::bindings::Guard>,
    ) -> Result<T, Error> {
        // Leave time for one alternate within the five-second client timeout.
        let keyed = prompt.is_some_and(|p| p.operation_id.is_some());
        let deadline = (self.origin && keyed).then(|| Instant::now() + Duration::from_secs(2));
        let client = &host.hosts.client;
        let base = format!("http://{}/api/v1", self.link.address);
        let auth = |request: reqwest::RequestBuilder| {
            request
                .bearer_auth(&self.token)
                .header(EXPECTED, self.link.id.to_string())
        };
        // Establish identity and operation support before sending a prompt.
        let caps: Capabilities = send(
            auth(client.get(format!("{base}/capabilities"))),
            64 * 1024,
            deadline,
        )
        .await?;
        if caps.orb.host != self.link.host || caps.orb.id != self.link.id {
            return Err(Error::AmbiguousHost);
        }
        if !caps.permits(operation) {
            return Err(Error::Forbidden);
        }
        if keyed && !caps.prompt_operation_ids {
            return Err(Error::RouteUnavailable);
        }
        // The authorized path can change between editor lookup and use.
        // Check the actual destination after preflight on every attempt.
        if let Some(guard) = guard.cloned() {
            let host = host.clone();
            let thread = thread.to_owned();
            let session = self.session.clone();
            let destination = self.destination;
            blocking(move || {
                let threads = host.lock();
                guard.verify(&host, &threads.store, &thread, &session, Some(destination))
            })
            .await??;
        }
        let request = match (operation, prompt) {
            (Operation::Conversation, None) => client
                .get(format!("{base}/conversation"))
                .query(&[("thread", thread)]),
            (Operation::Compose | Operation::Submit, Some(prompt)) => {
                prompt
                    .reserve(host, operation, self.destination, &self.session)
                    .await?;
                let action = if operation == Operation::Compose {
                    "compose"
                } else {
                    "submit"
                };
                client.post(format!("{base}/{action}")).json(prompt)
            }
            _ => return Err(Error::Forbidden),
        };
        send(
            auth(request)
                .header(ROUTE, &self.path)
                .header(SESSION, &self.session),
            16 * 1024 * 1024,
            deadline,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignore_future_operations_but_require_all_permissions_for_this_hop() {
        let mut caps:Capabilities=serde_json::from_value(json!({
            "orb":{"host":"dev","id":Uuid::new_v4()},
            "operations":["something.new","routes.read","conversations.read","threads.list","capabilities.read"]
        })).unwrap();
        assert!(caps.permits(Operation::Conversation));
        assert!(!caps.permits(Operation::Submit));
        caps.operations.pop();
        assert!(!caps.permits(Operation::Conversation));
    }
}
