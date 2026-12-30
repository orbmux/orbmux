use crate::plugins::runtime::Summary;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Snapshot {
    pub workspace: Option<String>,
    pub selected_session: Option<String>,
    pub workspaces: Vec<Workspace>,
    pub hosts: Vec<Host>,
    pub sessions: Vec<Session>,
    pub threads: Vec<Summary>,
    pub archived_sessions: Vec<Session>,
    pub archived_threads: Vec<Summary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Host {
    pub host: String,
    pub online: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub session_host: String,
    pub session_id: String,
    pub session_name: String,
    pub workspace_name: String,
    pub online: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub deletion_pending: bool,
}

impl Session {
    pub fn address(&self) -> String {
        format!("{}/{}", self.session_host, self.session_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "action", content = "target", rename_all = "snake_case")]
pub enum Request {
    WorkspaceBrowse,
    WorkspaceCreate,
    WorkspaceSelect(Workspace),
    WorkspaceRename(Workspace),
    SessionCreate,
    SessionSelect(Session),
    SessionRename(Session),
    SessionMembership(Session),
    SessionArchive(Session),
    SessionRestore(Session),
    SessionDelete(Session),
    ThreadCreate(Session, Option<Host>),
    ThreadOpen(Summary),
    ThreadRename(Summary),
    ThreadPair(Summary),
    ThreadArchive(Summary),
    ThreadRestore(Summary),
}
