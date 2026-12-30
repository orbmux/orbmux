//! Versioned public API. Keep these routes outside private host forwarding and
//! keep the wire model independent of operator summaries and Lua tables.
use super::{HttpError, bearer_token, blocking};
use crate::{
    events::{Gap, Thread},
    integrations::{self, Access, Operation},
    runtime::Runtime,
};
use axum::{
    Extension, Json, Router,
    extract::{Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

mod bindings;
mod plugin_data;
mod prompts;
mod queue;
pub(super) use queue::worker as queue_worker;
mod routing;
mod subscriptions;
mod targeted;

#[cfg(test)]
mod tests;

const VERSION: u8 = 1;

pub(super) fn routes(host: Arc<Runtime>) -> Router<Arc<Runtime>> {
    // Authenticate only supported methods, leaving the router's 405 intact.
    let auth = |op| middleware::from_fn_with_state((host.clone(), op), authorize);
    Router::new()
        .route(
            "/capabilities",
            get(capabilities).route_layer(auth(Operation::Discovery)),
        )
        .merge(plugin_data::routes(host.clone()))
        .route(
            "/threads",
            get(threads).route_layer(auth(Operation::Threads)),
        )
        .route(
            "/routes",
            get(routing::inspect).route_layer(auth(Operation::Routes)),
        )
        .route(
            "/mesh",
            get(routing::advertise).route_layer(auth(Operation::Routes)),
        )
        .route(
            "/events",
            get(subscriptions::subscribe).route_layer(auth(Operation::Events)),
        )
        .route(
            "/conversation",
            get(targeted::conversation).route_layer(auth(Operation::Conversation)),
        )
        .route(
            "/bindings/resolve",
            post(bindings::resolve).route_layer(auth(Operation::Bindings)),
        )
        .route(
            "/bindings/set",
            post(bindings::set).route_layer(auth(Operation::Bindings)),
        )
        .route(
            "/bindings/clear",
            post(bindings::clear).route_layer(auth(Operation::Bindings)),
        )
        .route(
            "/queue",
            get(queue::list)
                .post(queue::add)
                .route_layer(auth(Operation::Queue)),
        )
        .route(
            "/queue/show",
            post(queue::show).route_layer(auth(Operation::Queue)),
        )
        .route(
            "/queue/cancel",
            post(queue::cancel).route_layer(auth(Operation::Queue)),
        )
        .route(
            "/queue/release",
            post(queue::release).route_layer(auth(Operation::Queue)),
        )
        .route(
            "/compose",
            post(prompts::prompt).route_layer(auth(Operation::Compose)),
        )
        .route(
            "/submit",
            post(prompts::prompt).route_layer(auth(Operation::Submit)),
        )
}

fn check_access(host: &Runtime, token: &str, operation: Operation) -> Result<Access, Error> {
    if token == host.config.control_token {
        if operation.plugin_data() {
            return Err(Error::Forbidden);
        }
        return Ok(Access::operator());
    }
    let access = integrations::lookup(&host.config, token)
        .map_err(|_| Error::Internal)?
        .ok_or(Error::Unauthorized)?;
    if !access.operations.contains(&operation) {
        return Err(Error::Forbidden);
    }
    if let Some(binding) = &access.plugin_data {
        binding
            .current(&host.config)
            .map_err(|_| Error::Forbidden)?;
    }
    Ok(access)
}

async fn authorize(
    State((host, operation)): State<(Arc<Runtime>, Operation)>,
    mut request: Request,
    next: Next,
) -> Result<Response, Error> {
    let token = bearer_token(request.headers()).ok_or(Error::Unauthorized)?;
    let access = if token == host.config.control_token {
        check_access(&host, token, operation)?
    } else if integrations::is_token(token) {
        let token = token.to_owned();
        let host = host.clone();
        blocking(move || check_access(&host, &token, operation)).await??
    } else {
        return Err(Error::Unauthorized);
    };
    if operation == Operation::Queue && host.config.mesh.is_none() {
        return Err(Error::Forbidden);
    }
    routing::check_headers(&host, request.headers(), operation, &access)?;
    if !matches!(operation, Operation::Conversation | Operation::Events)
        && request.uri().query().is_some_and(|q| !q.is_empty())
    {
        return Err(Error::InvalidRequest);
    }
    request.extensions_mut().insert(operation);
    request.extensions_mut().insert(access);
    Ok(next.run(request).await)
}

enum Error {
    Unauthorized,
    Forbidden,
    InvalidRequest,
    Unavailable,
    RouteUnavailable,
    LinkLost,
    OperationConflict,
    BindingUnavailable,
    BindingConflict,
    QueueConflict,
    QueueRejected,
    QueueUnavailable,
    Conflict,
    AmbiguousHost,
    Expired,
    Internal,
}

// Operator errors can contain private host names or storage diagnostics.
impl From<HttpError> for Error {
    fn from((status, _): HttpError) -> Self {
        match status {
            StatusCode::CONFLICT => Self::AmbiguousHost,
            _ => Self::Internal,
        }
    }
}

impl From<Gap> for Error {
    fn from(gap: Gap) -> Self {
        match gap {
            Gap::Expired => Self::Expired,
            Gap::Ambiguous => Self::AmbiguousHost,
        }
    }
}

impl Error {
    fn response(self) -> (StatusCode, Value) {
        let (status, code, message) = match self {
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "Authentication required",
            ),
            Self::Forbidden => (StatusCode::FORBIDDEN, "forbidden", "Operation not granted"),
            Self::InvalidRequest => (
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "Invalid request",
            ),
            Self::Unavailable => (
                StatusCode::NOT_FOUND,
                "thread_unavailable",
                "Thread unavailable on this orb",
            ),
            Self::BindingUnavailable => (
                StatusCode::NOT_FOUND,
                "binding_unavailable",
                "Choose an available binding or thread",
            ),
            Self::BindingConflict => (
                StatusCode::CONFLICT,
                "binding_conflict",
                "Binding changed. Choose a thread again",
            ),
            Self::QueueRejected => (
                StatusCode::FORBIDDEN,
                "queue_rejected",
                "Queueing disabled for this host",
            ),
            Self::QueueConflict => (
                StatusCode::CONFLICT,
                "queue_conflict",
                "Action unavailable for this queue item",
            ),
            Self::QueueUnavailable => (
                StatusCode::NOT_FOUND,
                "queue_unavailable",
                "Queue item or target unavailable",
            ),
            Self::OperationConflict => (
                StatusCode::CONFLICT,
                "operation_conflict",
                "Operation ID already used for a different request",
            ),
            Self::LinkLost | Self::RouteUnavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "route_unavailable",
                "Route unavailable",
            ),
            Self::Conflict => (
                StatusCode::CONFLICT,
                "thread_conflict",
                "Review the thread before sending more work",
            ),
            Self::AmbiguousHost => (
                StatusCode::CONFLICT,
                "ambiguous_host",
                "Conflicting host identities",
            ),
            Self::Expired => (
                StatusCode::GONE,
                "cursor_expired",
                "Event history unavailable. Request a new snapshot",
            ),
            Self::Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Requested data unavailable",
            ),
        };
        let mut error = json!({"code":code, "message":message});
        // Only a transport loss can trigger failover. A stale precondition
        // or an invalid reply must remain terminal through every relay.
        if matches!(self, Self::RouteUnavailable) {
            error["retryable"] = json!(false);
        }
        (status, json!({"version": VERSION, "error": error}))
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let (status, body) = self.response();
        (status, Json(body)).into_response()
    }
}

#[derive(Serialize)]
struct Success<T> {
    version: u8,
    data: T,
}

async fn capabilities(
    State(host): State<Arc<Runtime>>,
    Extension(mut access): Extension<Access>,
    headers: axum::http::HeaderMap,
) -> Json<Success<Value>> {
    let mut data = json!({});
    if let Some(binding) = &access.plugin_data {
        // A plugin profile pins this authority even on orbs without mesh.
        // Advertise supported operations separately from the grant's subset.
        data["orb"] = json!(crate::mesh::Node::new(
            host.config.host(),
            binding.daemon_id
        ));
        data["operations"] = json!(access.operations);
        data["plugin_data"] = json!(binding);
        data["plugin_operations"] = json!([Operation::PluginRead, Operation::PluginWrite]);
        data["plugin_watch"] = json!(true);
        data["plugin_receipts"] = json!(true);
        return Json(Success {
            version: VERSION,
            data,
        });
    }
    if bearer_token(&headers) == Some(&host.config.control_token) {
        data["binding_management"] = json!(true);
    }
    if let Some(mesh) = &host.config.mesh {
        data["orb"] = json!(crate::mesh::Node::new(host.config.host(), mesh.id));
    } else {
        access.operations.remove(&Operation::Routes);
        access.operations.remove(&Operation::Queue);
    }
    if access.operations.contains(&Operation::Compose)
        || access.operations.contains(&Operation::Submit)
    {
        data["prompt_operation_ids"] = json!(true);
    }
    data["operations"] = json!(access.operations);
    Json(Success {
        version: VERSION,
        data,
    })
}

#[derive(Serialize)]
struct ThreadList {
    threads: Vec<Thread>,
}

async fn threads(
    State(host): State<Arc<Runtime>>,
    Extension(access): Extension<Access>,
) -> Result<Json<Success<ThreadList>>, Error> {
    let data = blocking(move || -> Result<_, Error> {
        let visible = access
            .scope
            .filter(&host.config)
            .map_err(|_| Error::Internal)?;
        let threads = host.events.snapshot()?.visible(visible);
        Ok(ThreadList { threads })
    })
    .await??;
    Ok(Json(Success {
        version: VERSION,
        data,
    }))
}
