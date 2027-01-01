use super::{HttpError, Json, Query, Runtime, Selection, State, StatusCode, http_error};
use crate::config::address_parts;
pub use orbmux_protocol::protocol::excerpts::*;
use std::sync::Arc;

pub(super) async fn read(
    State(host): State<Arc<Runtime>>,
    Query(selection): Query<Selection>,
) -> Result<Json<Excerpts>, HttpError> {
    let key = selection
        .thread
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "missing thread".into()))?;
    let (execution_host, thread_id) = address_parts(&key).map_err(http_error)?;
    let threads = host.lock();
    let catalog = &threads.store.data;
    let thread = catalog.thread(&key).map_err(http_error)?;
    let context = &thread.context;
    let session = format!("{}/{}", context.session_host, context.session_id);
    if thread.archived
        || thread.thread != key
        || catalog.session(&session).map_err(http_error)?.archived
    {
        return Err((StatusCode::NOT_FOUND, "thread unavailable".into()));
    }
    let (last_user_message, last_agent_message) = messages(thread);
    Ok(Json(Excerpts {
        execution_host: execution_host.into(),
        thread_id: thread_id.into(),
        session_host: context.session_host.clone(),
        session_id: context.session_id.clone(),
        last_user_message,
        last_agent_message,
    }))
}
