//! Exercise the real CLI against old, upgraded and inconsistent v1 responses.
use axum::{Json, Router, body::to_bytes, extract::Request, http::StatusCode};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Mutex},
};
use tokio::process::Command;
use uuid::Uuid;

const ID: &str = "489166ea-fe32-4e16-a98d-702c86600c4d";
const THREAD: &str = "dev/main";
const TEXT: &str = "PRIVATE 🦀\ncheck\r\n";
const CAPS: &str = "/api/v1/capabilities";

async fn invoke(
    action: &str,
    id: Option<&str>,
    advertised: Option<Value>,
    status: StatusCode,
    reply: Value,
    expected_exit: i32,
) -> Vec<(String, Value)> {
    let dir = tempfile::tempdir().unwrap();
    let grant = dir.path().join("grant.json");
    let token = format!("orbint_{}", "a".repeat(64));
    fs::write(&grant, json!({"token":token}).to_string()).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let mut caps = json!({"version":1,"data":{"operations":[
        "capabilities.read","prompts.compose","prompts.submit","future.operation"
    ]}});
    if let Some(flag) = advertised {
        caps["data"]["prompt_operation_ids"] = flag;
    }
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let expected = reply.clone();
    let app = Router::new().fallback(move |req: Request| {
        let path = req.uri().path().to_owned();
        let log = log.clone();
        let response = if path == CAPS {
            (StatusCode::OK, Json(caps.clone()))
        } else {
            (status, Json(reply.clone()))
        };
        async move {
            let bytes = to_bytes(req.into_body(), 65536).await.unwrap();
            let body = if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap()
            };
            log.lock().unwrap().push((path, body));
            response
        }
    });
    let server = tokio::spawn(axum::serve(listener, app).into_future());
    let mut command = Command::new(env!("CARGO_BIN_EXE_orbmux"));
    command
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .args([
            action,
            "--thread",
            THREAD,
            "--stdin",
            "--address",
            &address.to_string(),
            "--grant-file",
        ])
        .arg(grant);
    if let Some(id) = id {
        command.args(["--operation-id", id]);
    }
    let input = dir.path().join("input");
    fs::write(&input, TEXT).unwrap();
    let result = command
        .stdin(fs::File::open(input).unwrap())
        .kill_on_drop(true)
        .output()
        .await
        .unwrap();
    server.abort();
    let err = String::from_utf8(result.stderr).unwrap();
    assert_eq!(result.status.code(), Some(expected_exit), "{err}");
    assert!(
        !err.contains("PRIVATE") && !err.contains("orbint_"),
        "{err}"
    );
    if expected_exit == 0 {
        assert!(err.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&result.stdout).unwrap(),
            expected
        );
    } else {
        assert!(!err.is_empty() && result.stdout.is_empty());
    }
    calls.lock().unwrap().clone()
}

#[tokio::test]
async fn both_writes_preserve_text_and_operation_id_and_accept_additive_fields() {
    for (action, state) in [("compose", "draft"), ("submit", "queued")] {
        let reply = json!({"version":1,"data":{"thread":THREAD,"state":state,"operation_id":ID,"extra":42}});
        let calls = invoke(
            action,
            Some(ID),
            Some(json!(true)),
            StatusCode::OK,
            reply,
            0,
        )
        .await;
        assert_eq!(
            calls,
            vec![
                (CAPS.into(), Value::Null),
                (
                    format!("/api/v1/{action}"),
                    json!({"thread":THREAD,"text":TEXT,"operation_id":ID})
                ),
            ]
        );
    }
}

#[tokio::test]
async fn a_keyed_write_never_downgrades_to_an_unkeyed_write() {
    let reply = json!({"version":1,"data":{"thread":THREAD,"state":"queued"}});
    for flag in [None, Some(json!(false)), Some(json!("true"))] {
        let calls = invoke("submit", Some(ID), flag, StatusCode::OK, reply.clone(), 8).await;
        assert_eq!(calls, vec![(CAPS.into(), Value::Null)]);
    }
    let calls = invoke("submit", None, None, StatusCode::OK, reply, 0).await;
    assert_eq!(calls[1].1, json!({"thread":THREAD,"text":TEXT}));
}

#[tokio::test]
async fn invalid_operation_ids_stop_before_discovery() {
    for id in ["PRIVATE-invalid", "00000000-0000-0000-0000-000000000000"] {
        let calls = invoke(
            "compose",
            Some(id),
            Some(json!(true)),
            StatusCode::OK,
            Value::Null,
            2,
        )
        .await;
        assert!(calls.is_empty());
    }
}

#[tokio::test]
async fn mismatched_receipts_and_conflicts_never_trigger_client_retries() {
    for id in [None, Some(json!(Uuid::new_v4())), Some(Value::Null)] {
        let mut reply = json!({"version":1,"data":{"thread":THREAD,"state":"queued"}});
        if let Some(value) = id {
            reply["data"]["operation_id"] = value;
        }
        let calls = invoke(
            "submit",
            Some(ID),
            Some(json!(true)),
            StatusCode::OK,
            reply,
            8,
        )
        .await;
        assert_eq!(calls.len(), 2);
    }
    let conflict =
        json!({"version":1,"error":{"code":"operation_conflict","message":"PRIVATE diagnostics"}});
    let calls = invoke(
        "submit",
        Some(ID),
        Some(json!(true)),
        StatusCode::CONFLICT,
        conflict,
        6,
    )
    .await;
    assert_eq!(calls.len(), 2);
}
