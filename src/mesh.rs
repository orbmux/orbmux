//! Public discovery exchanges host identities and safe thread rows only.
//! Socket addresses and grants always come from local configuration.
mod config;
mod discovery;
mod targets;
#[cfg(test)]
mod tests;

pub(crate) use config::{Link, MeshConfig};
pub(crate) use discovery::poll;
pub(crate) use targets::last_target;

use crate::{
    config::{address_parts, valid_id},
    events::Thread,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

pub(crate) const EXPECTED: &str = "x-orbmux-expected-id";
pub(crate) const MAX_HOPS: usize = 8;
const MAX_HOSTS: usize = 512;

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct Node {
    pub host: String,
    pub id: Uuid,
}

impl Node {
    pub fn new(host: &str, id: Uuid) -> Self {
        Self {
            host: host.into(),
            id,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Advertisement {
    pub source: Node,
    pub destinations: Vec<Destination>,
}

// Each neighbor exports its selected path and the rows allowed over that
// exact path. Never union privileges from different paths to the same orb.
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Destination {
    pub path: Vec<Node>,
    pub rows: Vec<Thread>,
}

impl Advertisement {
    fn validate(mut self, local: &Node, neighbor: &Node) -> Result<Vec<Destination>> {
        ensure!(self.source == *neighbor, "unexpected mesh neighbor");
        ensure!(
            self.destinations.len() <= MAX_HOSTS,
            "too many destinations"
        );
        let mut destinations = HashSet::new();
        for entry in &self.destinations {
            ensure!(
                entry.path.first() == Some(neighbor) && entry.path.len() <= MAX_HOPS + 1,
                "invalid path origin or length"
            );
            let mut hosts = HashSet::new();
            let mut ids = HashSet::new();
            for node in &entry.path {
                ensure!(
                    valid_id(&node.host)
                        && !node.id.is_nil()
                        && hosts.insert(&node.host)
                        && ids.insert(node.id),
                    "invalid or repeated identity"
                );
            }
            let target = entry.path.last().expect("nonempty path");
            ensure!(destinations.insert(&target.host), "duplicate destination");
            let mut threads = HashSet::new();
            for row in &entry.rows {
                ensure!(
                    address_parts(&row.thread)?.0 == target.host
                        && address_parts(&row.session).is_ok()
                        && threads.insert(&row.thread)
                        && row.online
                        && !row.status.is_empty()
                        && matches!(
                            row.pending_request.as_deref(),
                            None | Some("question" | "approval")
                        ),
                    "invalid advertised thread"
                );
            }
        }
        // A reciprocal link can legitimately report our own route back to
        // us. Discard it, without discarding other destinations on the link.
        self.destinations
            .retain(|d| d.path.len() <= MAX_HOPS && !d.path.contains(local));
        for destination in &mut self.destinations {
            destination.path.insert(0, local.clone());
        }
        Ok(self.destinations)
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct Candidate {
    pub destination: Destination,
    pub online: bool,
}

#[derive(Default, PartialEq)]
pub(crate) struct Table {
    // Online first, then shortest, then lexicographic host sequence.
    pub routes: BTreeMap<String, Vec<Candidate>>,
}

impl Table {
    fn build(
        local: &Node,
        links: &[Link],
        candidates: impl Iterator<Item = Candidate>,
    ) -> Option<Self> {
        let mut names = HashMap::new();
        let mut ids = HashMap::new();
        let mut register = |host: &str, id: Uuid| {
            names
                .insert(host.to_owned(), id)
                .is_none_or(|old| old == id)
                && ids
                    .insert(id, host.to_owned())
                    .is_none_or(|old| old == host)
        };
        register(&local.host, local.id);
        for link in links {
            if !register(&link.host, link.id) {
                return None;
            }
        }
        let mut table = Table::default();
        for candidate in candidates {
            let path = &candidate.destination.path;
            if !path.iter().all(|n| register(&n.host, n.id)) {
                return None;
            }
            table
                .routes
                .entry(path.last()?.host.clone())
                .or_default()
                .push(candidate);
        }
        if table.routes.len() >= MAX_HOSTS {
            return None;
        }
        for paths in table.routes.values_mut() {
            paths.sort_by(|a, b| {
                let left = &a.destination.path;
                let right = &b.destination.path;
                (!a.online, left.len(), left).cmp(&(!b.online, right.len(), right))
            });
        }
        Some(table)
    }

    pub fn hosts(&self) -> impl Iterator<Item = &str> {
        // A scoped grant can expose a destination without giving access
        // to any thread on its intermediate relays.
        self.routes
            .values()
            .flatten()
            .flat_map(|c| c.destination.path.iter().skip(1))
            .map(|n| n.host.as_str())
    }

    pub fn rows(&self) -> impl Iterator<Item = &Thread> {
        self.routes
            .values()
            .flat_map(|paths| &paths[0].destination.rows)
    }

    #[cfg(test)]
    pub(crate) fn fixture(host: &str, id: Uuid, rows: Vec<Thread>) -> Self {
        let destination = Destination {
            path: vec![Node::new("dev", Uuid::from_u128(1)), Node::new(host, id)],
            rows,
        };
        Self {
            routes: BTreeMap::from([(
                host.into(),
                vec![Candidate {
                    destination,
                    online: true,
                }],
            )]),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum ReadError {
    Transport,
    Invalid,
    Rejected(String),
    LinkLost,
}

// Keep truncated responses distinct from invalid documents. Discovery
// can retain an offline observation only on a transport failure.
pub(crate) async fn decode<T: serde::de::DeserializeOwned>(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<T, ReadError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ReadError::Transport)? {
        if chunk.len() > limit - body.len() {
            return Err(ReadError::Invalid);
        }
        body.extend_from_slice(&chunk);
    }
    payload(&body)
}

fn payload<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, ReadError> {
    use serde_json::Value;
    let mut reply: Value = serde_json::from_slice(body).map_err(|_| ReadError::Invalid)?;
    if reply["version"] != 1 || reply.get("data").is_some() == reply.get("error").is_some() {
        return Err(ReadError::Invalid);
    }
    if let Some(error) = reply.get("error") {
        let code = error["code"].as_str().ok_or(ReadError::Invalid)?;
        if !error["message"].is_string() {
            return Err(ReadError::Invalid);
        }
        if code == "route_unavailable" && error.get("retryable").is_none_or(|value| value == true) {
            return Err(ReadError::LinkLost);
        }
        return Err(ReadError::Rejected(code.to_owned()));
    }
    serde_json::from_value(reply["data"].take()).map_err(|_| ReadError::Invalid)
}
