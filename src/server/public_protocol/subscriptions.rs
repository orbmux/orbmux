//! A subscription pulls one authorized record at a time. The wakeup channel
//! carries no data and cannot silently drop a change on a slow connection.
use super::{Error, Operation, Runtime, Success, VERSION, bearer_token, blocking, check_access};
use axum::{
    body::Body,
    extract::{Query, State, rejection::QueryRejection},
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::{
    sync::watch,
    time::{Instant, timeout_at},
};
use uuid::Uuid;

const HEARTBEAT: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Options {
    mode: Option<String>,
    after: Option<String>,
}

fn line(value: impl serde::Serialize) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(&value).expect("serializable v1 event");
    bytes.push(b'\n');
    bytes
}

fn success(data: Value) -> Vec<u8> {
    line(Success {
        version: VERSION,
        data,
    })
}

struct Subscription {
    host: Arc<Runtime>,
    token: Arc<str>,
    cursor: Uuid,
    changed: watch::Receiver<()>,
}

impl Subscription {
    async fn next(&mut self) -> Result<Vec<u8>, Error> {
        let deadline = Instant::now() + HEARTBEAT;
        loop {
            // Observe the wakeup before reading the journal. A commit between
            // that read and changed() will cause an immediate recheck.
            self.changed.borrow_and_update();
            let host = self.host.clone();
            let token = self.token.clone();
            let mut cursor = self.cursor;
            let (position, change) = blocking(move || -> Result<_, Error> {
                let through = host.events.start(None)?;
                let access = check_access(&host, &token, Operation::Events)?;
                let visible = access
                    .scope
                    .filter(&host.config)
                    .map_err(|_| Error::Internal)?;
                let change = host.events.next(&mut cursor, through, visible)?;
                Ok((cursor, change))
            })
            .await??;
            self.cursor = position;
            if let Some(change) = change {
                let mut data = json!({
                    "cursor":change.cursor, "id":change.id,
                    "kind":change.kind, "thread":change.row.thread,
                });
                if change.kind != "thread.removed" {
                    data["row"] = json!(change.row);
                }
                return Ok(success(data));
            }
            // Hidden changes neither produce frames nor postpone heartbeats.
            if Instant::now() >= deadline
                || timeout_at(deadline, self.changed.changed()).await.is_err()
            {
                return Ok(vec![b'\n']);
            }
        }
    }
}

pub(super) async fn subscribe(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
    query: Result<Query<Options>, QueryRejection>,
) -> Result<Response, Error> {
    let Query(options) = query.map_err(|_| Error::InvalidRequest)?;
    let token: Arc<str> = Arc::from(bearer_token(&headers).ok_or(Error::Unauthorized)?);
    let (subscription, first) = blocking(move || -> Result<_, Error> {
        let changed = host.events.watch();
        let (cursor, snapshot) = match (options.mode.as_deref(), options.after.as_deref()) {
            (Some("snapshot"), None) => {
                let snapshot = host.events.snapshot()?;
                (snapshot.cursor, Some(snapshot))
            }
            (Some("live"), None) => (host.events.start(None)?, None),
            (None, Some(after)) if !after.is_empty() => {
                let after = Uuid::parse_str(after).map_err(|_| Error::Expired)?;
                (host.events.start(Some(after))?, None)
            }
            _ => return Err(Error::InvalidRequest),
        };
        // Apply current rights to an already captured boundary. A revocation
        // since middleware authentication must also stop the initial frame.
        let access = check_access(&host, &token, Operation::Events)?;
        let visible = access
            .scope
            .filter(&host.config)
            .map_err(|_| Error::Internal)?;
        let first = match snapshot {
            Some(view) => {
                success(json!({"kind":"snapshot","cursor":cursor,"threads":view.visible(visible)}))
            }
            None => success(json!({"kind":"ready","cursor":cursor})),
        };
        Ok((
            Subscription {
                host,
                token,
                cursor,
                changed,
            },
            first,
        ))
    })
    .await??;
    let body = stream::once(async move { Ok::<_, Infallible>(first) }).chain(stream::unfold(
        Some(subscription),
        |state| async move {
            let mut sub = state?;
            match sub.next().await {
                Ok(bytes) => Some((Ok(bytes), Some(sub))),
                Err(error) => Some((Ok(line(error.response().1)), None)),
            }
        },
    ));
    Ok((
        [
            (header::CONTENT_TYPE, "application/x-ndjson"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Body::from_stream(body),
    )
        .into_response())
}
