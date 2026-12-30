//! Direct plugin-only operations. Authority, source, namespace and scope
//! always come from the authenticated grant. A caller must echo the entire
//! binding so a stale request cannot follow a renamed or replaced target.
use super::{
    Error, Operation, Runtime, Success, VERSION, authorize, bearer_token, blocking, check_access,
};
use crate::{
    integrations::plugin_data::Binding,
    plugins::runtime::storage::{
        MAX_WATCH_KEYS,
        backend::{Attempt, Backend, Commit, Failure, MAX_REVISION, Record, valid_key},
    },
};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State, rejection::JsonRejection},
    http::HeaderMap,
    middleware,
    routing::post,
};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use std::{collections::BTreeSet, sync::Arc};
use uuid::Uuid;

#[cfg(test)]
mod tests;

pub(super) fn routes(host: Arc<Runtime>) -> Router<Arc<Runtime>> {
    let auth = |op| middleware::from_fn_with_state((host.clone(), op), authorize);
    Router::new()
        .route(
            "/plugin-data/authorize",
            post(probe).route_layer(auth(Operation::PluginRead)),
        )
        .route(
            "/plugin-data/get",
            post(get).route_layer(auth(Operation::PluginRead)),
        )
        .route(
            "/plugin-data/watch",
            post(watch).route_layer(auth(Operation::PluginRead)),
        )
        .route(
            "/plugin-data/apply",
            post(apply).route_layer(auth(Operation::PluginWrite)),
        )
        .route(
            "/plugin-data/set",
            post(set).route_layer(auth(Operation::PluginWrite)),
        )
        .route(
            "/plugin-data/delete",
            post(delete).route_layer(auth(Operation::PluginWrite)),
        )
        .layer(DefaultBodyLimit::max(64 * 1024))
}

type Input<T> = Result<Json<T>, JsonRejection>;
type Reply = Result<Json<Success<Value>>, Error>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    binding: Binding,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Watch {
    binding: Binding,
    cursors: Vec<Cursor>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    key: String,
    after: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Apply {
    binding: Binding,
    key: String,
    expected_revision: u64,
    operation_id: Uuid,
    issued_at: u64,
    #[serde(default, deserialize_with = "provided")]
    value: Option<Value>,
}

// Absence requests deletion. Preserve explicit null so the handler rejects it.
fn provided<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(input).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    binding: Binding,
    key: String,
    expected_revision: u64,
    value: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Delete {
    binding: Binding,
    key: String,
    expected_revision: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    binding: Binding,
    operation: Permission,
}

// Permission probes don't start a subscription or deliver any pending work.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Permission {
    Read,
    Watch,
    Resume,
    Write,
    Resolve,
}

async fn probe(State(host): State<Arc<Runtime>>, headers: HeaderMap, input: Input<Probe>) -> Reply {
    let Json(Probe { binding, operation }) = input.map_err(|_| Error::InvalidRequest)?;
    let op = match operation {
        Permission::Read | Permission::Watch | Permission::Resume => Operation::PluginRead,
        Permission::Write | Permission::Resolve => Operation::PluginWrite,
    };
    execute(
        host,
        headers,
        binding,
        op,
        |_, _| json!({"authorized":true}),
    )
    .await
}

async fn get(State(host): State<Arc<Runtime>>, headers: HeaderMap, input: Input<Read>) -> Reply {
    let Json(Read { binding, key }) = input.map_err(|_| Error::InvalidRequest)?;
    if !valid_key(&key) {
        return Err(Error::InvalidRequest);
    }
    execute(
        host,
        headers,
        binding,
        Operation::PluginRead,
        move |store, _| {
            let mut records = match store.snapshot() {
                Ok(records) => records,
                Err(error) => return json!({"status":"unavailable","revision":0,"error":error}),
            };
            snapshot(records.remove(&key))
        },
    )
    .await
}

fn snapshot(row: Option<Record>) -> Value {
    match row {
        Some(row) if row.value.is_some() => {
            json!({"status":"present","revision":row.revision,"value":row.value})
        }
        Some(row) => json!({"status":"deleted","revision":row.revision}),
        None => json!({"status":"missing","revision":0}),
    }
}

// Each poll takes one atomic snapshot. A concurrent commit therefore either
// appears in this reply or advances its key beyond the returned revision.
// The client owns the cursor, so a stopped watch leaves no daemon-side queue.
async fn watch(State(host): State<Arc<Runtime>>, headers: HeaderMap, input: Input<Watch>) -> Reply {
    let Json(Watch { binding, cursors }) = input.map_err(|_| Error::InvalidRequest)?;
    let mut keys = BTreeSet::new();
    if !(1..=MAX_WATCH_KEYS).contains(&cursors.len())
        || cursors.iter().any(|cursor| {
            !valid_key(&cursor.key)
                || !keys.insert(&cursor.key)
                || cursor.after.is_some_and(|after| after > MAX_REVISION)
        })
    {
        return Err(Error::InvalidRequest);
    }
    execute(
        host,
        headers,
        binding,
        Operation::PluginRead,
        move |store, _| {
            let mut records = match store.snapshot() {
                Ok(records) => records,
                Err(error) => return json!({"status":"unavailable","error":error}),
            };
            let mut updates = Vec::with_capacity(cursors.len());
            for Cursor { key, after } in cursors {
                let row = records.remove(&key);
                let revision = row.as_ref().map_or(0, |row| row.revision);
                let mut update = match after {
                    Some(n) if n == revision => json!({"status":"unchanged","revision":revision}),
                    Some(n) if n + 1 != revision => json!({"status":"gap","revision":revision}),
                    _ => snapshot(row),
                };
                update["key"] = Value::String(key);
                updates.push(update);
            }
            json!({"status":"ok","updates":updates})
        },
    )
    .await
}

async fn apply(State(host): State<Arc<Runtime>>, headers: HeaderMap, input: Input<Apply>) -> Reply {
    let Json(Apply {
        binding,
        key,
        expected_revision,
        operation_id,
        issued_at,
        value,
    }) = input.map_err(|_| Error::InvalidRequest)?;
    if !valid_key(&key)
        || expected_revision > MAX_REVISION
        || operation_id.is_nil()
        || value.as_ref().is_some_and(Value::is_null)
    {
        return Err(Error::InvalidRequest);
    }
    execute(
        host,
        headers,
        binding.clone(),
        Operation::PluginWrite,
        move |store, current| {
            let attempt = Attempt {
                binding: &binding,
                operation_id,
                issued_at,
            };
            let result = store.apply_checked(&key, value, expected_revision, attempt, current);
            let (status, revision) = match result {
                Ok(Commit::Committed(record)) => ("committed", record.revision),
                Ok(Commit::Conflict(row)) => ("conflict", row.map_or(0, |r| r.revision)),
                Err(Failure::Expired) => ("expired", 0),
                Err(Failure::Mismatch) => ("mismatch", 0),
                Err(Failure::Rejected(_)) => ("rejected", 0),
                Err(Failure::Unavailable(_)) => ("unavailable", 0),
            };
            json!({
                "operation_id": operation_id,
                "issued_at": issued_at,
                "status": status,
                "revision": revision,
            })
        },
    )
    .await
}

async fn set(State(host): State<Arc<Runtime>>, headers: HeaderMap, input: Input<Set>) -> Reply {
    let Json(Set {
        binding,
        key,
        expected_revision,
        value,
    }) = input.map_err(|_| Error::InvalidRequest)?;
    mutate(host, headers, binding, key, expected_revision, Some(value)).await
}

async fn delete(
    State(host): State<Arc<Runtime>>,
    headers: HeaderMap,
    input: Input<Delete>,
) -> Reply {
    let Json(Delete {
        binding,
        key,
        expected_revision,
    }) = input.map_err(|_| Error::InvalidRequest)?;
    mutate(host, headers, binding, key, expected_revision, None).await
}

async fn mutate(
    host: Arc<Runtime>,
    headers: HeaderMap,
    binding: Binding,
    key: String,
    expected: u64,
    value: Option<Value>,
) -> Reply {
    if !valid_key(&key) || expected > MAX_REVISION {
        return Err(Error::InvalidRequest);
    }
    execute(
        host,
        headers,
        binding,
        Operation::PluginWrite,
        move |store, current| match store.commit_checked(&key, value, expected, current) {
            Ok(Commit::Committed(record)) => {
                json!({"status":"committed","revision":record.revision})
            }
            Ok(Commit::Conflict(row)) => {
                json!({"status":"conflict","revision":row.map_or(0,|r|r.revision)})
            }
            Err(error) => json!({"status":"rejected","revision":0,"error":error}),
        },
    )
    .await
}

// Neither middleware authentication nor a successful prior probe authorizes
// buffered work. Serialize publication with grant and workspace changes.
// Leave reads unlocked so revocation can interrupt a slow snapshot.
async fn execute(
    host: Arc<Runtime>,
    headers: HeaderMap,
    binding: Binding,
    operation: Operation,
    perform: impl FnOnce(Backend, &dyn Fn() -> bool) -> Value + Send + 'static,
) -> Reply {
    let token = bearer_token(&headers)
        .ok_or(Error::Unauthorized)?
        .to_owned();
    blocking(move || {
        let _lock = if operation == Operation::PluginWrite {
            Some(host.config.lock_navigation().map_err(|_| Error::Internal)?)
        } else {
            None
        };
        let check = || {
            let access = check_access(&host, &token, operation)?;
            if access.plugin_data.as_ref() != Some(&binding)
                || !access.operations.contains(&Operation::PluginRead)
            {
                return Err(Error::Forbidden);
            }
            Ok(())
        };
        check()?;
        let mut data = perform(Backend::disk(binding.directory(&host.config)), &|| {
            check().is_ok()
        });
        // Recheck the epoch and read permission before exposing any value,
        // revision, error or competing result to a waiting caller.
        check()?;
        data["binding"] = json!(binding);
        Ok(Json(Success {
            version: VERSION,
            data,
        }))
    })
    .await?
}
