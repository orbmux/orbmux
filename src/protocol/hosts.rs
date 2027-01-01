use crate::{
    catalog::Session,
    model::{StatusReferences, ThreadSummary},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, net::SocketAddr};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParentLink {
    /// Root through immediate parent, in that order.
    pub path: Vec<String>,
    pub token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChildLink {
    pub host: String,
    pub address: SocketAddr,
    pub token: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct HostInfo {
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_provider: Option<crate::model::Provider>,
    pub parent: Option<String>,
    pub online: bool,
    pub last_contact: Option<u64>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct HostPanel {
    #[serde(flatten)]
    pub info: HostInfo,
    pub threads: Vec<ThreadSummary>,
    /// Full thread address to the exact name approved for plugin summaries.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub public_thread_names: BTreeMap<String, String>,
    /// Discovery cursors are independent of the operator's thread summary.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub task_refs: BTreeMap<String, StatusReferences>,
    /// Only the session owner publishes its name and archive state.
    #[serde(default)]
    pub sessions: Vec<Session>,
}

impl HostPanel {
    pub fn unseen(host: &str, parent: Option<&str>) -> Self {
        Self {
            info: HostInfo {
                host: host.into(),
                default_provider: None,
                parent: parent.map(str::to_owned),
                online: false,
                last_contact: None,
            },
            threads: vec![],
            public_thread_names: BTreeMap::new(),
            task_refs: BTreeMap::new(),
            sessions: vec![],
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Placement {
    pub host: Option<String>,
    pub request_id: Option<Uuid>,
    pub empty_thread_id: Option<Uuid>,
    /// An initial command uses the usual starting directory without implying /cd.
    #[serde(default)]
    pub for_command: bool,
    /// Old clients and draft-derived titles have no permission to publish the name.
    #[serde(default)]
    pub public_name: bool,
}
