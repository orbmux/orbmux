//! The Sessions form edits the owner's starting directory. A reader on
//! another execution host can edit that host's own default with /session-dir.
use crate::{
    catalog::Session,
    config::address_parts,
    hosts::operator,
    provider::commands::directory_argument,
    runtime::Runtime,
    server::{HttpError, http_error},
    worktrees::feature::ThreadDirectory,
};
use axum::{Json, extract::State, http::HeaderMap};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc};

pub const PATH: &str = "/sessions/directory";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub session: String,
    pub previous: Option<PathBuf>,
    pub directory: String,
}

pub async fn apply(
    State(orb): State<Arc<Runtime>>,
    headers: HeaderMap,
    Json(change): Json<Change>,
) -> Result<Json<Session>, HttpError> {
    operator(&orb.config, &headers)?;
    let (owner, _) = address_parts(&change.session).map_err(http_error)?;
    if owner != orb.config.host() {
        return orb
            .forward_session_change(owner, PATH, &change, |s| s.key() == change.session)
            .await
            .map(Json);
    }
    let directory = if change.directory.trim().is_empty() {
        None
    } else {
        let path = directory_argument(&change.directory).map_err(http_error)?;
        Some(
            ThreadDirectory::resolve_async(&orb.config.workspace, path)
                .await
                .map_err(http_error)?,
        )
    };
    orb.lock()
        .store
        .edit(|catalog| {
            anyhow::ensure!(
                catalog.session(&change.session)?.starting_directory(owner)
                    == change.previous.as_ref(),
                "session directory changed, reopen the form"
            );
            catalog.set_session_directory(&change.session, owner, directory)
        })
        .map(Json)
        .map_err(http_error)
}
