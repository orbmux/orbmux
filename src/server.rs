pub(crate) mod excerpts;
mod public_protocol;

use crate::{
    a2a::{pairs, status_remote, test_requests, transport},
    api,
    catalog::{ParkDraft, Session, SessionName},
    config::{Config, address_parts},
    hosts::{self, Placement},
    model::{Control, State as ThreadState, ThreadSummary, lifecycle::RequestId},
    provider::{Decision, OperatorReply, RequestReply, commands},
    questions::Question,
    runtime::{Runtime, storage_error},
    sessions::{archive, delete, directory},
    worktrees::{
        feature::{Binding, execute_checkout, saved_checkout},
        git::{self, Checkout},
    },
};
use anyhow::{Context, Result};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::oneshot;

pub(crate) type HttpError = (StatusCode, String);

pub use orbmux_protocol::protocol::http_client;
pub(crate) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
}

pub(crate) fn authenticate(headers: &HeaderMap, token: &str) -> std::result::Result<(), HttpError> {
    if bearer_token(headers) == Some(token) {
        Ok(())
    } else {
        Err((StatusCode::UNAUTHORIZED, "invalid bearer token".into()))
    }
}

pub(crate) fn http_error(error: anyhow::Error) -> HttpError {
    if storage_error(&error) {
        eprintln!("saving thread: {error:#}");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "could not save the thread".into(),
        )
    } else {
        (StatusCode::BAD_REQUEST, error.to_string())
    }
}

#[derive(Deserialize)]
struct Selection {
    thread: Option<String>,
}

#[derive(Serialize)]
struct ThreadView {
    #[serde(flatten)]
    thread: Option<ThreadState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reader_revision: Option<uuid::Uuid>,
    peers: Vec<String>,
    summary: ThreadSummary,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pending_questions: Vec<(RequestId, Vec<Question>)>,
    default_provider: crate::model::Provider,
    #[serde(skip_serializing_if = "Option::is_none")]
    command_menu: Option<commands::Menu>,
    status_label: &'static str,
    #[serde(flatten)]
    location: CheckoutContext,
}

#[derive(Serialize)]
pub(crate) struct CheckoutContext {
    checkout: Option<Checkout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkout_error: Option<String>,
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, HttpError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

pub(crate) async fn checkout_context(
    directory: PathBuf,
    root: Option<PathBuf>,
) -> Result<CheckoutContext, HttpError> {
    let location = blocking(move || match root {
        Some(root) => saved_checkout(&directory, &root).map(Some),
        None => git::discover(&directory),
    })
    .await?;
    let (checkout, checkout_error) = match location {
        Ok(checkout) => (checkout, None),
        Err(error) => (None, Some(format!("{error:#}"))),
    };
    Ok(CheckoutContext {
        checkout,
        checkout_error,
    })
}

async fn status(
    State(host): State<Arc<Runtime>>,
    Query(selection): Query<hosts::ThreadTarget>,
) -> std::result::Result<Json<ThreadView>, HttpError> {
    let key = selection.thread.as_ref().unwrap_or(&host.config.thread);
    let (mut thread, reader_revision, summary, peers, directory, root, pending_questions) = {
        let mut threads = host.lock();
        let store = &mut threads.store;
        let revision = selection
            .reader
            .then(|| store.reader_revision(key))
            .transpose()
            .map_err(http_error)?;
        let changed = selection.command_menu || revision.is_none() || revision != selection.since;
        let current = store.data.thread(key).map_err(http_error)?;
        (
            changed.then(|| current.clone()),
            revision,
            crate::catalog::operator_summary(current),
            current.peers(),
            current.context.directory.clone(),
            store.data.checkout_root(key).cloned(),
            if changed && selection.reader {
                threads.questions(key)
            } else {
                Vec::new()
            },
        )
    };
    if let Some(thread) = &mut thread {
        thread.pair_grants.clear(); // Credentials stay in the execution orb's private store.
        thread.clear_replay_journal();
        if selection.reader {
            // Background teammate reports do not change the reader's transcript.
            thread.teammate_status.clear();
            // The reader displays each run as one message. Keep activity and
            // request boundaries, and leave the durable log and CLI untouched.
            thread.history.dedup_by(|next, previous| {
                if next.kind == "agent_delta"
                    && previous.kind == "agent_delta"
                    && next.turn_id == previous.turn_id
                    // A leading double newline on a single chunk separates
                    // Codex text items. Don't create one across a chunk boundary.
                    && !matches!(previous.text.as_str(), "" | "\n")
                {
                    previous.text.push_str(&next.text);
                    return true;
                }
                false
            });
        }
    }
    let status_label = summary.status.label();
    // The branch can change outside the daemon, even on an idle thread.
    let location = checkout_context(directory, root).await?;
    let command_menu = selection.command_menu.then(|| {
        host.command_cache.snapshot(
            &commands::CommandContext::new(
                thread.as_ref().expect("menu snapshot"),
                host.config.provider,
            ),
            location.checkout_error.is_none(),
        )
    });
    Ok(Json(ThreadView {
        thread,
        reader_revision,
        peers,
        summary,
        pending_questions,
        default_provider: host.config.provider,
        command_menu,
        status_label,
        location,
    }))
}

async fn control(
    State(host): State<Arc<Runtime>>,
    Query(selection): Query<Selection>,
    Json(mut action): Json<Control>,
) -> std::result::Result<StatusCode, HttpError> {
    let key = selection.thread.as_ref().unwrap_or(&host.config.thread);
    if let Control::ConfigureProvider { settings } = &mut action {
        *settings = host
            .config
            .thread_provider(std::mem::take(settings))
            .map_err(http_error)?;
    }
    host.policy.check(&action).map_err(http_error)?;
    let stop = host.lock().control(key, action).map_err(http_error)?;
    if let Some(stop) = stop {
        stop.closed().await;
    }
    Ok(StatusCode::NO_CONTENT)
}

fn refresh_commands(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::CACHE_CONTROL)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|value| value.trim().eq_ignore_ascii_case("no-cache"))
}

async fn commands(
    State(host): State<Arc<Runtime>>,
    Query(selection): Query<Selection>,
    headers: HeaderMap,
) -> Result<Json<commands::Menu>, HttpError> {
    let key = selection.thread.as_ref().unwrap_or(&host.config.thread);
    host.list_commands(key, refresh_commands(&headers))
        .await
        .map(Json)
        .map_err(http_error)
}

// A new composer has no thread address yet. Resolve the same execution host,
// checkout and worker as placement, without binding a checkout or saving a row.
async fn preview_commands(
    State(host): State<Arc<Runtime>>,
    Query(placement): Query<Placement>,
    headers: HeaderMap,
    Json(draft): Json<ParkDraft>,
) -> Result<Json<commands::Menu>, HttpError> {
    hosts::validate_placement(&placement, &host.config, &headers)?;
    let refresh = refresh_commands(&headers);
    if let Some(target) = &placement.host
        && target != host.config.host()
    {
        let (child, _) = host.route(target, None).await?;
        let mut request = host
            .hosts
            .request(
                &host.config,
                child,
                reqwest::Method::POST,
                commands::PREVIEW_PATH,
            )
            .query(&placement)
            .json(&draft)
            .timeout(commands::TIMEOUT + Duration::from_secs(5));
        if refresh {
            request = request.header(header::CACHE_CONTROL, "no-cache");
        }
        let (_, bytes) = hosts::exchange(request, target).await?;
        return serde_json::from_slice(&bytes)
            .map(Json)
            .map_err(|_| (StatusCode::BAD_GATEWAY, "invalid command menu".into()));
    }
    let execution = host.clone();
    let context = blocking(move || {
        let binding = draft_binding(&execution, &draft, false)?;
        let directory = execution.lock().store.data.preview_directory(binding)?;
        let settings = execution.config.thread_provider(draft.provider_settings)?;
        Ok(commands::CommandContext::draft(
            settings.provider.unwrap_or(execution.config.provider),
            directory,
            settings.model,
        ))
    })
    .await?
    .map_err(http_error)?;
    host.command_menu(&context, refresh)
        .await
        .map(Json)
        .map_err(http_error)
}

async fn invoke_command(
    State(host): State<Arc<Runtime>>,
    Query(selection): Query<Selection>,
    Json(invocation): Json<commands::Invocation>,
) -> Result<Json<String>, HttpError> {
    let key = selection.thread.as_ref().unwrap_or(&host.config.thread);
    host.invoke_command(key, invocation)
        .await
        .map(Json)
        .map_err(http_error)
}

async fn respond(
    State(host): State<Arc<Runtime>>,
    Query(selection): Query<Selection>,
    Json(reply): Json<RequestReply>,
) -> std::result::Result<StatusCode, HttpError> {
    let key = selection.thread.as_ref().unwrap_or(&host.config.thread);
    let closed = || {
        (
            StatusCode::CONFLICT,
            "this provider turn is no longer active".into(),
        )
    };
    let replies = {
        let mut threads = host.lock();
        let thread = threads.store.data.thread(key).map_err(http_error)?;
        let turn = thread
            .turns
            .last()
            .filter(|t| t.id == reply.turn_id)
            .ok_or_else(closed)?;
        if !turn.has_open_request(&reply.id) {
            if thread.active.is_none()
                && thread.reported_question().is_some_and(|q| q.id == reply.id)
                && let Decision::Answer { text } = reply.decision
            {
                // Validate and consume the reported question under the same store lock.
                threads
                    .control(key, Control::Say { text })
                    .map_err(http_error)?;
                return Ok(StatusCode::NO_CONTENT);
            }
            return Err((StatusCode::CONFLICT, "no open request with this ID".into()));
        }
        threads.replies(key, &reply.turn_id).ok_or_else(closed)?
    };
    let (ack, saved) = oneshot::channel();
    replies
        .send(OperatorReply { reply, ack })
        .await
        .map_err(|_| closed())?;
    saved
        .await
        .map_err(|_| closed())?
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("{e:#}")))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
) -> std::result::Result<Json<Vec<ThreadSummary>>, HttpError> {
    authenticate(&headers, &host.config.control_token)?;
    Ok(Json(
        host.host_summaries(hosts::DISCOVERY_TIME)
            .await?
            .into_iter()
            .flat_map(|p| p.threads)
            .collect(),
    ))
}

fn draft_binding(host: &Runtime, draft: &ParkDraft, explicit_directory: bool) -> Result<Binding> {
    let session = {
        let threads = host.lock();
        let catalog = &threads.store.data;
        catalog.allow_placement(&draft.session)?;
        catalog.session(&draft.session).ok().cloned()
    };
    Binding::for_draft(
        &host.config.workspace,
        draft,
        host.config.host(),
        session.as_ref(),
        explicit_directory,
    )
}

async fn park(
    State(host): State<Arc<Runtime>>,
    Query(mut placement): Query<Placement>,
    headers: HeaderMap,
    Json(draft): Json<ParkDraft>,
) -> std::result::Result<Json<ThreadSummary>, HttpError> {
    hosts::validate_placement(&placement, &host.config, &headers)?;
    if let Some(target) = &placement.host
        && target != host.config.host()
    {
        if placement.empty_thread_id.is_none() {
            placement.request_id.get_or_insert_with(uuid::Uuid::new_v4);
        }
        return host.place_remote(target, &placement, draft).await;
    }
    let existing = host
        .lock()
        .store
        .data
        .placed(placement.request_id.or(placement.empty_thread_id), &draft)
        .map_err(http_error)?;
    let row = if let Some(row) = existing {
        row
    } else {
        let execution = host.clone();
        blocking(move || {
            let candidate = draft_binding(
                &execution,
                &draft,
                draft.text.is_empty() && !placement.for_command,
            )
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("{e:#}")))?;
            execution
                .lock()
                .store
                .edit(|catalog| {
                    catalog.park_request(&execution.config, draft, candidate, &placement)
                })
                .map_err(http_error)
        })
        .await??
    };
    host.seed_teammate_status(&row).await;
    Ok(Json(row))
}

async fn checkout(
    State(host): State<Arc<Runtime>>,
    Query(selection): Query<Selection>,
    Json(command): Json<api::checkout::CheckoutCommand>,
) -> Result<Json<serde_json::Value>, HttpError> {
    let key = selection.thread.as_ref().unwrap_or(&host.config.thread);
    let (directory, root) = {
        let threads = host.lock();
        let catalog = &threads.store.data;
        (
            catalog
                .thread(key)
                .map_err(http_error)?
                .context
                .directory
                .clone(),
            catalog.checkout_root(key).cloned(),
        )
    };
    blocking(move || {
        match root {
            Some(root) => saved_checkout(&directory, &root)?,
            None => git::reuse(&directory)?,
        };
        execute_checkout(command, &directory)
    })
    .await?
    .map(Json)
    .map_err(|e| (StatusCode::BAD_REQUEST, format!("{e:#}")))
}

async fn list_sessions(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
) -> std::result::Result<Json<Vec<Session>>, HttpError> {
    authenticate(&headers, &host.config.control_token)?;
    if !host.lock().store.data.pending_tmux_imports.is_empty() {
        host.host_summaries(hosts::DISCOVERY_TIME).await?;
    }
    let mut sessions: Vec<_> = host.lock().store.data.sessions().cloned().collect();
    host.hosts.apply_archive_flags(&mut sessions)?;
    Ok(Json(sessions))
}

#[derive(Deserialize)]
struct SessionKey {
    session: String,
}

async fn lookup_session(
    State(host): State<Arc<Runtime>>,
    Query(key): Query<SessionKey>,
    headers: HeaderMap,
) -> std::result::Result<Json<Session>, HttpError> {
    authenticate(&headers, &host.config.control_token)?;
    let mut session = host
        .lock()
        .store
        .data
        .session(&key.session)
        .map_err(http_error)?
        .clone();
    host.hosts
        .apply_archive_flags(std::slice::from_mut(&mut session))?;
    Ok(Json(session))
}

async fn create_session(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
    Json(session): Json<SessionName>,
) -> std::result::Result<Json<Session>, HttpError> {
    authenticate(&headers, &host.config.control_token)?;
    let session = host
        .lock()
        .store
        .edit(|catalog| catalog.create_session(session))
        .map_err(http_error)?;
    Ok(Json(session))
}

pub(crate) const RENAME_SESSION_PATH: &str = "/sessions/rename";

async fn rename_session(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
    Json(rename): Json<SessionName>,
) -> Result<Response, HttpError> {
    hosts::operator(&host.config, &headers)?;
    let (owner, _) = address_parts(&rename.session).map_err(http_error)?;
    // Standalone catalogs have always allowed arbitrary host/id labels.
    // In a tree, an execution-local reference must never shadow the owner.
    let standalone = host.config.parent.is_none() && host.config.children.is_empty();
    let session = if owner != host.config.host() && !standalone {
        host.forward_rename(owner, &rename).await?
    } else {
        if !standalone && host.lock().store.data.session(&rename.session).is_err() {
            host.host_panels(hosts::DISCOVERY_TIME).await?;
        }
        host.lock()
            .store
            .edit(|catalog| {
                catalog.rename_session(&rename.session, &rename.name)?;
                catalog.session(&rename.session).cloned()
            })
            .map_err(http_error)?
    };
    // Only the forwarding hop needs the committed record for its cache.
    Ok(if hosts::from_parent(&headers) {
        Json(session).into_response()
    } else {
        StatusCode::NO_CONTENT.into_response()
    })
}

async fn operator_info(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
) -> Result<Json<api::OperatorInfo>, HttpError> {
    authenticate(&headers, &host.config.control_token)?;
    Ok(Json(api::OperatorInfo {
        version: api::OPERATOR_VERSION,
        thread: host.config.thread.clone(),
        provider: host.config.provider,
        workspace: host.config.workspace.clone(),
        has_children: !host.config.children.is_empty(),
        ancestors: host
            .config
            .parent
            .iter()
            .flat_map(|p| p.path.iter().cloned())
            .collect(),
    }))
}

pub async fn serve(config: Config, policy: crate::daemon_config::Policy) -> Result<()> {
    let listener = tokio::net::TcpListener::bind(config.listen)
        .await
        .context("listening for orb traffic")?;
    let client = http_client()?;
    let mut runtime = Runtime::open(config)?;
    runtime.policy = policy;
    let host = Arc::new(runtime);
    eprintln!(
        "{} listening on {} (pid {})",
        host.config.thread,
        host.config.listen,
        std::process::id()
    );
    let operator = Router::new()
        .route("/status", get(status))
        .route(excerpts::PATH, get(excerpts::read))
        .route(commands::PATH, get(commands).post(invoke_command))
        .route("/control", post(control))
        .route("/control/respond", post(respond))
        .route("/checkout", post(checkout))
        .route("/pairs/members", get(pairs::members))
        .route_layer(axum::middleware::from_fn_with_state(
            host.clone(),
            hosts::route_thread,
        ))
        .route("/threads", get(list).post(park))
        .route(commands::PREVIEW_PATH, post(preview_commands))
        .route("/pairs", post(pairs::change))
        .route("/hosts", get(hosts::panels))
        .route("/sessions", get(list_sessions).post(create_session))
        .route("/sessions/lookup", get(lookup_session))
        .route(RENAME_SESSION_PATH, post(rename_session))
        .route(directory::PATH, post(directory::apply))
        .route(archive::PATH, post(archive::apply))
        .route("/sessions/delete", post(delete::endpoint))
        .route(delete::PATH, post(delete::endpoint));
    let app = Router::new()
        .route(pairs::ENDPOINT_PATH, post(pairs::endpoint))
        .route(pairs::RPC_PATH, post(transport::rpc))
        .route(test_requests::MAILBOX, post(test_requests::mailbox))
        .route(test_requests::RPC, post(transport::test_rpc))
        .route(status_remote::RPC_PATH, post(transport::status_rpc))
        .route(
            status_remote::REPORT_PATH,
            post(status_remote::report_endpoint),
        )
        .route(
            status_remote::RETIRE_PATH,
            post(status_remote::retire_endpoint),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            host.clone(),
            hosts::route_thread,
        ))
        .merge(operator.clone())
        .nest(api::OPERATOR, operator.route(api::INFO, get(operator_info)))
        .route(delete::STEP_PATH, post(delete::members))
        .merge(transport::routes())
        .nest("/api/v1", public_protocol::routes(host.clone()))
        .nest(
            "/plugins/review/v1",
            crate::plugins::review::routes(host.clone()),
        )
        .layer(DefaultBodyLimit::max(hosts::BODY_LIMIT))
        .with_state(host.clone());
    let run_queue = host.config.mesh.is_some() || !host.lock().store.data.offline_queue.is_empty();
    tokio::select! {
        served = axum::serve(listener, app).into_future() => served?,
        result = host.clone().run_turns() => result?,
        () = host.poll_hosts(), if !host.config.children.is_empty() => anyhow::bail!("host discovery stopped"),
        () = public_protocol::queue_worker(host.clone()), if run_queue => anyhow::bail!("queue worker stopped"),
        () = crate::mesh::poll(&host), if host.config.mesh.as_ref().is_some_and(|m| !m.links.is_empty()) => anyhow::bail!("mesh discovery stopped"),
        () = host.deliver(client) => anyhow::bail!("peer delivery stopped"),
        () = async {
            if let Some(peer) = &host.config.peer {
                status_remote::watch_configured(&host, peer).await;
            }
        }, if host.config.peer.is_some() => anyhow::bail!("configured teammate status stopped"),
        () = host.run_teammate_status() => anyhow::bail!("teammate status stopped"),
        () = host.relay_pairs() => anyhow::bail!("pair delivery stopped"),
    }
    Ok(())
}
