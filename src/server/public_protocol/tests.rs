use super::*;
use crate::{catalog::SessionName, config::Config};
use axum::body::to_bytes;
use serde_json::{Value, json};
use std::{fs, io::ErrorKind, net::TcpListener};

#[tokio::test]
async fn local_errors_never_expose_diagnostics() {
    let reply = Error::from((
        StatusCode::INTERNAL_SERVER_ERROR,
        "PRIVATE_DIAGNOSTIC".to_owned(),
    ))
    .into_response();
    assert_eq!(reply.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let bytes = to_bytes(reply.into_body(), 1024).await.unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["version"], 1);
    assert_eq!(body["error"]["code"], "internal_error");
    assert!(body["error"]["message"].is_string());
    assert!(body.get("data").is_none());
    assert!(!body.to_string().contains("PRIVATE_DIAGNOSTIC"));
}

// Serve only v1, with no background poller. Any contact with the child or
// change to durable state must therefore have come from the request.
#[tokio::test]
async fn public_reads_leave_discovery_and_membership_to_the_daemon() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let child = TcpListener::bind("127.0.0.1:0")?;
    child.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let mut config: Config = serde_json::from_value(json!({
        "thread":"root/a","listen":addr,"workspace":root.path(),"control_token":"local-operator-token",
        "worker":["true"],"children":[{"host":"child","address":child.local_addr()?,"token":"child-host-token"}]
    }))?;
    config.directory = root.path().into();
    let host = Arc::new(Runtime::open(config)?);
    let app = routes(host.clone()).with_state(host.clone());
    let server = tokio::spawn(axum::serve(listener, app).into_future());
    let read = async |path: &str| -> anyhow::Result<Value> {
        Ok(host
            .hosts
            .client
            .get(format!("http://{addr}/{path}"))
            .bearer_auth(&host.config.control_token)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    };
    let cache = root.path().join("host-cache.json");
    let state = root.path().join("state.json");
    let cold = read("threads").await?;
    assert_eq!(cold["data"]["threads"].as_array().unwrap().len(), 1);
    assert!(!cache.exists());

    host.lock().store.edit(|catalog| {
        let session = catalog.create_session(SessionName {
            session: "root/import".into(),
            name: "Empty".into(),
        })?;
        catalog.pending_tmux_imports.insert(session.key());
        Ok(())
    })?;
    host.hosts.record_observation(&host.config, &host.config.children[0], |branch| {
        branch[0].info.online = true;
        branch[0].threads.push(serde_json::from_value(json!({
            "execution_host":"child", "thread_id":"a", "thread_name":"PRIVATE",
            "session_host":"root","session_id":"missing","session_name":"Unregistered","status":"parked"
        }))?);
        Ok(())
    }).await.unwrap();
    let before = (fs::read(&cache)?, fs::read(&state)?);
    read("capabilities").await?;
    let observed = read("threads").await?;
    let first = &observed["data"]["threads"][0];
    assert_eq!(first["thread"], "child/a");
    assert_eq!(first["session"], "root/missing");
    assert_eq!(first["thread_name"], "Thread a");
    assert_eq!(first["online"], true);
    assert_eq!(child.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    assert_eq!(before, (fs::read(cache)?, fs::read(state)?));
    let threads = host.lock();
    assert!(threads.store.data.session("root/missing").is_err());
    assert!(!threads.store.data.session("root/import")?.archived);
    assert!(
        threads
            .store
            .data
            .pending_tmux_imports
            .contains("root/import")
    );
    server.abort();
    Ok(())
}

// Poll the actual response body directly. A socket would buffer changes ahead
// of the reader, making the point at which the subscriber lags nondeterministic.
#[tokio::test]
async fn a_slow_subscriber_gets_one_gap_error_instead_of_skipping_a_change() -> anyhow::Result<()> {
    use axum::{extract::Query, http::HeaderMap};
    use futures_util::StreamExt;
    let root = tempfile::tempdir()?;
    let mut config: Config = serde_json::from_value(json!({
        "thread":"root/a","listen":"127.0.0.1:8080","workspace":root.path(),
        "control_token":"local-operator-token","worker":["true"]
    }))?;
    config.directory = root.path().into();
    let host = Arc::new(Runtime::open(config)?);
    let mut headers = HeaderMap::new();
    headers.insert("authorization", "Bearer local-operator-token".parse()?);
    let open = async |query: Value| {
        subscriptions::subscribe(
            State(host.clone()),
            headers.clone(),
            Ok(Query(serde_json::from_value(query).unwrap())),
        )
        .await
    };
    let mut body = open(json!({"mode":"snapshot"}))
        .await
        .ok()
        .unwrap()
        .into_body()
        .into_data_stream();
    let first: Value = serde_json::from_slice(&body.next().await.unwrap()?)?;
    let mut catalog = host.lock().store.data.clone();
    for index in 0..=1024 {
        catalog.rename_thread("root/a", &format!("Update {index}"))?;
        host.events.catalog(&catalog);
    }
    let last: Value = serde_json::from_slice(&body.next().await.unwrap()?)?;
    assert_eq!(last["error"]["code"], "cursor_expired");
    assert!(body.next().await.is_none());
    assert!(matches!(
        open(json!({"after":first["data"]["cursor"]})).await,
        Err(Error::Expired)
    ));
    Ok(())
}
