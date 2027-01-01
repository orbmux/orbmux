use crate::model::{
    ProviderSettings, State, ThreadSummary,
    lifecycle::{PendingRequest, RequestKind, Status},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

/// A blocking request puts the task in INPUT_REQUIRED. Leave that decision
/// to the core and only offer a choice while the provider can keep working.
pub fn optional_questions(thread: &State) -> impl Iterator<Item = &PendingRequest> {
    thread
        .turns
        .last()
        .into_iter()
        .filter(|turn| turn.task_state() == "TASK_STATE_WORKING")
        .flat_map(|turn| {
            turn.requests()
                .filter(move |r| r.kind == RequestKind::Question && turn.has_open_request(&r.id))
        })
}

pub fn operator_summary(thread: &State) -> ThreadSummary {
    let mut summary = thread.summary();
    if let Some(newest) = optional_questions(thread).last() {
        summary.pending_request = Some(newest.clone());
    }
    summary
}

/// Lua and public API clients must both have exact evidence for the current
/// title. A thread can keep a draft-derived name long after it was sent.
pub fn public_thread_name(row: &ThreadSummary, verified: Option<&String>) -> String {
    match verified {
        Some(name) if name == &row.thread_name => name.clone(),
        _ => format!("Thread {:.8}", row.thread_id),
    }
}

pub fn public_status(status: Status) -> &'static str {
    match status {
        Status::Parked => "parked",
        Status::Working => "working",
        Status::WaitingForYou => "waiting_for_you",
        Status::TurnFinished => "turn_finished",
        Status::Failed => "failed",
        Status::Interrupted => "interrupted",
        Status::ReadyForReview => "ready_for_review",
        Status::Done => "done",
    }
}

pub fn public_request_kind(row: &ThreadSummary) -> Option<&'static str> {
    row.pending_request
        .as_ref()
        .map(|request| match request.kind {
            RequestKind::Approval => "approval",
            RequestKind::Question => "question",
        })
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub session_host: String,
    pub session_id: String,
    pub session_name: String,
    #[serde(default)]
    pub archived: bool,
    /// Execution hosts still to acknowledge a confirmed deletion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deletion_pending: Option<Vec<String>>,
    /// Execution host to default worktree root, independent of either display name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub checkouts: BTreeMap<String, PathBuf>,
    /// Exact starting paths, including plain directories and Git subdirectories.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub directories: BTreeMap<String, PathBuf>,
}

impl Session {
    pub fn key(&self) -> String {
        format!("{}/{}", self.session_host, self.session_id)
    }

    pub fn starting_directory(&self, host: &str) -> Option<&PathBuf> {
        self.directories
            .get(host)
            .or_else(|| self.checkouts.get(host))
    }
}

#[derive(clap::Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionName {
    /// Stable session address on its originating host.
    #[arg(value_name = "HOST/ID")]
    pub session: String,
    /// Display name of the session.
    pub name: String,
}

#[derive(Clone, clap::Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParkDraft {
    /// The unsent prompt.
    pub text: String,
    /// Stable address of the originating feature session.
    #[arg(long, value_name = "HOST/ID")]
    pub session: String,
    /// Display name for a new session.
    #[arg(long)]
    pub session_name: Option<String>,
    /// Thread title.
    #[arg(long)]
    pub name: String,
    /// Starting directory on the execution orb (defaults to the session, then its workspace).
    #[arg(long)]
    pub directory: Option<PathBuf>,
    /// Give only this thread an existing Git checkout on the execution host.
    #[arg(long, value_name = "PATH")]
    pub private_checkout: Option<PathBuf>,
    #[command(flatten)]
    #[serde(default, skip_serializing_if = "ProviderSettings::is_default")]
    pub provider_settings: ProviderSettings,
}
