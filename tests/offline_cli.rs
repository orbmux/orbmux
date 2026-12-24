//! Exercise the real queue CLI against a local v1 listener, including
//! responses that must never reach stdout.
use axum::{
    Json, Router,
    body::to_bytes,
    extract::Request,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Mutex},
};
use tokio::process::Command;
use uuid::Uuid;

const SOURCE: &str = "dff9ca11-394f-4926-b462-0e065858be2c";
const ID: &str = "489166ea-fe32-4e16-a98d-702c86600c4d";
const TEXT: &str = "PRIVATE 🦀\ncheck\r\n";
const THREAD: &str = "dev/main";
const ADD: &[&str] = &["add", "--thread", THREAD, "--operation-id", ID, "--stdin"];
const OPS: &[&str] = &[
    "capabilities.read",
    "queue.manage",
    "prompts.submit",
    "future.operation",
];

fn item() -> Value {
    json!({"operation_id":ID,"thread":THREAD,"session":"owner/session","destination_id":Uuid::new_v4(),
        "policy":"review","state":"held","created_at":100,"expires_at":86500})
}

async fn invoke(
    args: &[&str],
    operator: bool,
    permissions: &[&str],
    status: u16,
    body: Value,
    exit: i32,
) -> Vec<(Method, String, Value)> {
    let dir = tempfile::tempdir().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let token = if operator {
        "PRIVATE_operator".to_owned()
    } else {
        format!("orbint_{}", "a".repeat(64))
    };
    let config = dir.path().join("orb.json");
    let profile = dir.path().join("profile.json");
    fs::write(
        &config,
        json!({"thread":"home/main","listen":addr,"mesh":{"id":SOURCE},
               "control_token":token})
        .to_string(),
    )
    .unwrap();
    fs::write(
        &profile,
        json!({"host":"home","id":SOURCE,"address":addr,
        "grant_file":"grant.json"})
        .to_string(),
    )
    .unwrap();
    fs::write(
        dir.path().join("grant.json"),
        json!({"token":token}).to_string(),
    )
    .unwrap();
    fs::write(dir.path().join("input"), TEXT).unwrap();

    let caps =
        json!({"version":1,"data":{"orb":{"host":"home","id":SOURCE},"operations":permissions}});
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let expected = body.clone();
    let app = Router::new().fallback(move |req: Request| {
        let path = req.uri().path().to_owned();
        assert_eq!(req.headers()["authorization"], format!("Bearer {token}"));
        if !operator {
            assert_eq!(req.headers()["x-orbmux-expected-id"], SOURCE);
        }
        let method = req.method().clone();
        assert!(req.uri().query().is_none());
        let reply = if path == "/api/v1/capabilities" {
            (StatusCode::OK, Json(caps.clone()))
        } else {
            (StatusCode::from_u16(status).unwrap(), Json(body.clone()))
        };
        let log = log.clone();
        async move {
            let bytes = to_bytes(req.into_body(), 65536).await.unwrap();
            let request = if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap()
            };
            log.lock().unwrap().push((method, path, request));
            reply
        }
    });
    let server = tokio::spawn(axum::serve(listener, app).into_future());
    let mut cli = Command::new(env!("CARGO_BIN_EXE_orbmux"));
    cli.env_remove("HOME").env_remove("XDG_CONFIG_HOME");
    if operator {
        cli.arg("-c").arg(config);
    }
    cli.arg("queue").args(args);
    if !operator {
        cli.arg("--profile").arg(profile);
    }
    let result = cli
        .stdin(fs::File::open(dir.path().join("input")).unwrap())
        .kill_on_drop(true)
        .output()
        .await
        .unwrap();
    server.abort();
    let err = String::from_utf8(result.stderr).unwrap();
    assert_eq!(result.status.code(), Some(exit), "{args:?} {err}");
    assert!(
        !err.contains("PRIVATE") && !err.contains("orbint_"),
        "{err}"
    );
    if exit == 0 {
        assert!(err.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&result.stdout).unwrap(),
            expected
        );
    } else {
        assert!(!err.is_empty());
        assert!(result.stdout.is_empty());
    }
    calls.lock().unwrap().clone()
}

#[tokio::test]
async fn explicit_add_preserves_input_and_uses_a_remote_target_through_a_pinned_origin() {
    for ttl in [None, Some("1"), Some("2592000")] {
        let mut args = ADD.to_vec();
        let seconds = ttl.map_or(86400, |raw| raw.parse::<u64>().unwrap());
        if let Some(ttl) = ttl {
            args.extend(["--ttl", ttl]);
        }
        let mut row = item();
        row["expires_at"] = json!(100 + seconds);
        let calls = invoke(&args, false, OPS, 200, json!({"version":1,"data":row}), 0).await;
        assert_eq!(
            calls,
            [
                (Method::GET, "/api/v1/capabilities".into(), Value::Null),
                (
                    Method::POST,
                    "/api/v1/queue".into(),
                    json!({"thread":THREAD,"text":TEXT,"operation_id":ID,"ttl_seconds":seconds})
                )
            ]
        );
    }
}

#[tokio::test]
async fn list_and_mutations_send_only_the_requested_identifier_and_show_is_private() {
    let list = json!({"version":1,"data":{"items":[item()]}});
    let calls = invoke(&["list"], false, OPS, 200, list, 0).await;
    assert_eq!(calls[1], (Method::GET, "/api/v1/queue".into(), Value::Null));
    for action in ["show", "cancel", "release"] {
        let args = [action, "--operation-id", ID];
        let mut row = item();
        match action {
            "show" => row["text"] = json!(TEXT),
            "cancel" => row["state"] = json!("cancelled"),
            _ => row["state"] = json!("delivered"),
        }
        let calls = invoke(
            &args,
            action == "show",
            OPS,
            200,
            json!({"version":1,"data":row}),
            0,
        )
        .await;
        assert_eq!(
            calls[1],
            (
                Method::POST,
                format!("/api/v1/queue/{action}"),
                json!({"operation_id":ID})
            )
        );
    }
    let calls = invoke(
        &["show", "--operation-id", ID],
        false,
        OPS,
        200,
        Value::Null,
        4,
    )
    .await;
    assert!(calls.len() <= 1);
}

#[tokio::test]
async fn queue_show_allows_expiry_in_flight_and_rejects_text_after_completion() {
    let args = ["show", "--operation-id", ID];
    for state in ["sending", "uncertain", "delivered", "cancelled", "expired"] {
        let mut row = item();
        row["state"] = json!(state);
        invoke(&args, true, OPS, 200, json!({"version":1,"data":row}), 0).await;
        if matches!(state, "delivered" | "cancelled" | "expired") {
            row["text"] = json!(TEXT);
            invoke(&args, true, OPS, 200, json!({"version":1,"data":row}), 8).await;
        }
    }
}

#[tokio::test]
async fn queue_rejects_bad_inputs_and_missing_grants_before_writing() {
    for args in [
        vec!["add", "--operation-id", ID, "--stdin"],
        vec!["add", "--thread", THREAD, "--stdin"],
        vec!["add", "--thread", THREAD, "--operation-id", ID],
        vec!["list", "--thread", THREAD],
        vec!["release", "--operation-id", "PRIVATE-malformed"],
        vec![
            "cancel",
            "--operation-id",
            "00000000-0000-0000-0000-000000000000",
        ],
        [ADD, &["--ttl", "0"]].concat(),
        [ADD, &["--ttl", "2592001"]].concat(),
    ] {
        assert!(
            invoke(&args, false, OPS, 200, Value::Null, 2)
                .await
                .is_empty()
        );
    }
    for permissions in [
        &["capabilities.read", "queue.manage"],
        &["capabilities.read", "prompts.submit"],
    ] {
        for args in [ADD, &["release", "--operation-id", ID]] {
            let calls = invoke(args, false, permissions, 200, Value::Null, 4).await;
            assert_eq!(calls.len(), 1);
        }
    }
}

#[tokio::test]
async fn errors_and_invalid_receipts_do_not_leak_prompt_content() {
    for (status, code, exit) in [
        (403, "queue_rejected", 4),
        (404, "queue_unavailable", 5),
        (409, "queue_conflict", 6),
        (409, "operation_conflict", 6),
    ] {
        let error = json!({"version":1,"error":{"code":code,"message":TEXT}});
        let calls = invoke(ADD, false, OPS, status, error, exit).await;
        assert_eq!(calls.len(), 2);
    }
    for (field, invalid) in [
        ("operation_id", json!(Uuid::new_v4())),
        ("destination_id", json!(Uuid::nil())),
        ("thread", json!("other/main")),
        ("session", json!("invalid")),
        ("text", json!(TEXT)),
        ("state", json!(7)),
        ("expires_at", json!(1)),
    ] {
        let mut row = item();
        row[field] = invalid;
        invoke(ADD, false, OPS, 200, json!({"version":1,"data":row}), 8).await;
    }
    let mut private = item();
    private["text"] = json!(TEXT);
    invoke(
        &["list"],
        false,
        OPS,
        200,
        json!({"version":1,"data":{"items":[item(),private]}}),
        8,
    )
    .await;
}
