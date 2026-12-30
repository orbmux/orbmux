//! Exercise the real CLI against a loopback v1 stream whose framing and errors
//! can be controlled independently of the daemon's event journal.
use axum::{
    Json, Router,
    body::Body,
    extract::Query,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::stream;
use serde_json::json;
use std::{collections::HashMap, convert::Infallible, fs, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    time::{sleep, timeout},
};

fn command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_orbmux"));
    command
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .args(["events", "subscribe"])
        .kill_on_drop(true);
    command
}

fn ndjson(chunks: Vec<(u64, Vec<u8>)>) -> Response {
    let body = Body::from_stream(stream::unfold(
        chunks.into_iter(),
        |mut chunks| async move {
            let (delay, bytes) = chunks.next()?;
            sleep(Duration::from_millis(delay)).await;
            Some((Ok::<_, Infallible>(bytes), chunks))
        },
    ));
    (
        [("content-type", "application/x-ndjson; charset=utf-8")],
        body,
    )
        .into_response()
}

// A malformed request gets HTTP 400, distinct from all intended responses.
async fn client(
    args: &[&str],
    expected: (&'static str, &'static str),
    subscribe: bool,
    reply: impl Fn() -> Response + Send + Sync + Clone + 'static,
    exit: i32,
) -> (String, String) {
    let grant = tempfile::NamedTempFile::new().unwrap();
    let token = format!("orbint_{}", "a".repeat(64));
    fs::write(grant.path(), json!({"token":token}).to_string()).unwrap();
    let auth = format!("Bearer {token}");
    let mut ops = vec!["capabilities.read", "future.read"];
    if subscribe {
        ops.push("events.subscribe");
    }
    let app = Router::new()
        .route(
            "/api/v1/capabilities",
            get(move || async move { Json(json!({"version":1,"data":{"operations":ops}})) }),
        )
        .route(
            "/api/v1/events",
            get(
                move |headers: HeaderMap, Query(query): Query<HashMap<String, String>>| async move {
                    if headers.get("authorization").and_then(|v| v.to_str().ok())
                        != Some(auth.as_str())
                        || query.len() != 1
                        || query.get(expected.0).map(String::as_str) != Some(expected.1)
                    {
                        return StatusCode::BAD_REQUEST.into_response();
                    }
                    reply()
                },
            ),
        );
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = socket.local_addr().unwrap();
    let server = tokio::spawn(axum::serve(socket, app).into_future());
    let mut cli = command()
        .args(args)
        .arg("--address")
        .arg(address.to_string())
        .arg("--grant-file")
        .arg(grant.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(cli.stdout.take().unwrap());
    let mut first = String::new();
    timeout(Duration::from_secs(3), stdout.read_line(&mut first))
        .await
        .expect("flush first record")
        .unwrap();
    let (result, remainder) = timeout(Duration::from_secs(10), async {
        let mut rest = String::new();
        stdout.read_to_string(&mut rest).await.unwrap();
        (cli.wait_with_output().await.unwrap(), rest)
    })
    .await
    .expect("CLI did not exit");
    server.abort();
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert_eq!(result.status.code(), Some(exit), "{args:?} {stderr}");
    assert!(!stderr.is_empty() && !stderr.contains("PRIVATE") && !stderr.contains(&token));
    (first + &remainder, stderr)
}

#[tokio::test]
async fn modes_are_exclusive_and_streams_only_support_json_lines() {
    for invalid in [
        &[][..],
        &["--live", "--snapshot"],
        &["--live", "--after", "cursor"],
        &["--after", ""],
        &["--snapshot", "--format", "json"],
        &["--live", "--thread", "devbox/main"],
    ] {
        let (stdout, _) = client(invalid, ("mode", "live"), true, || ndjson(vec![]), 2).await;
        assert!(stdout.is_empty());
    }
}

#[tokio::test]
async fn flushes_fragmented_records_and_survives_the_single_request_deadline() {
    let snapshot =
        json!({"version":1,"data":{"kind":"snapshot","cursor":"a","threads":[],"future":"🎯"}});
    let event = json!({"version":1,"data":{"kind":"future.event","id":"e","thread":"dev/main","cursor":"b"}});
    let line = snapshot.to_string();
    let split = line.find('🎯').unwrap() + 1;
    let revoked = json!({"version":1,"error":{"code":"unauthorized","message":"PRIVATE"}});
    let last = format!("\n{event}\n{revoked}\n");
    let (stdout, _) = client(
        &["--snapshot", "--format", "jsonl"],
        ("mode", "snapshot"),
        true,
        move || {
            ndjson(vec![
                (0, line.as_bytes()[..split].to_vec()),
                (20, [&line.as_bytes()[split..], b"\r\n\n"].concat()),
                (5200, last.as_bytes().to_vec()),
            ])
        },
        3,
    )
    .await;
    assert_eq!(stdout, format!("{snapshot}\n{event}\n"));
}

#[tokio::test]
async fn resume_encodes_the_cursor_and_reports_expiry_without_fallback() {
    let (stdout, stderr) = client(
        &["--after", "a+/= &b"],
        ("after", "a+/= &b"),
        true,
        || {
            (
                StatusCode::GONE,
                Json(json!({"version":1,"error":{"code":"cursor_expired","message":"PRIVATE"}})),
            )
                .into_response()
        },
        9,
    )
    .await;
    assert!(stdout.is_empty() && stderr.contains("--snapshot"));
}

#[tokio::test]
async fn preflight_requires_subscription_and_truncated_streams_fail_cleanly() {
    let ready = json!({"version":1,"data":{"kind":"ready","cursor":"a"}});
    for (enabled, exit) in [(false, 4), (true, 7)] {
        let line = format!("\n{ready}\n");
        let (stdout, stderr) = client(
            &["--live"],
            ("mode", "live"),
            enabled,
            move || ndjson(vec![(0, format!("{line}PRIVATE").into_bytes())]),
            exit,
        )
        .await;
        if enabled {
            assert_eq!(stdout, format!("{ready}\n"));
            assert!(stderr.contains("--after"));
        } else {
            assert!(stdout.is_empty());
        }
    }
}

#[tokio::test]
async fn rejects_invalid_and_incompatible_lines_before_publishing_them() {
    for bad in [
        "PRIVATE",
        r#"{"version":2,"data":{"kind":"ready","cursor":"PRIVATE"}}"#,
        r#"{"version":1,"data":{"kind":"snapshot","threads":[],"future":"PRIVATE"}}"#,
        r#"{"version":1,"data":{"kind":"ready","cursor":"PRIVATE"},"error":{}}"#,
        r#"{"version":1,"data":{"kind":"snapshot","cursor":"a","threads":["PRIVATE"]}}"#,
        r#"{"version":1,"data":{"kind":"thread.removed","cursor":"a","thread":"dev/PRIVATE"}}"#,
        r#"{"version":1,"data":{"kind":"thread.created","cursor":"a","id":"e","thread":"dev/PRIVATE","row":{"thread":"dev/other","status":"parked"}}}"#,
    ] {
        let (stdout, _) = client(
            &["--live"],
            ("mode", "live"),
            true,
            move || ndjson(vec![(0, format!("{bad}\n").into_bytes())]),
            8,
        )
        .await;
        assert!(stdout.is_empty());
    }
}

#[tokio::test]
async fn stream_errors_preserve_prior_records_and_classify_failures() {
    let ready = json!({"version":1,"data":{"kind":"ready","cursor":"a"}});
    for (code, exit) in [
        ("forbidden", 4),
        ("ambiguous_host", 6),
        ("cursor_expired", 9),
        ("internal_error", 8),
    ] {
        let error = json!({"version":1,"error":{"code":code,"message":"PRIVATE"}});
        let line = format!("{ready}\n{error}\n");
        let (stdout, _) = client(
            &["--live"],
            ("mode", "live"),
            true,
            move || ndjson(vec![(0, line.as_bytes().to_vec())]),
            exit,
        )
        .await;
        assert_eq!(stdout, format!("{ready}\n"));
    }
}
