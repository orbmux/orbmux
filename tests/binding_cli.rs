//! Exercise the real editor CLI against a loopback peer, including responses
//! that must stop before reading the caller's stdin.
use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Query, Request},
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Seek,
    sync::{Arc, Mutex},
};
use tokio::process::Command;

const ORB: &str = "dff9ca11-394f-4926-b462-0e065858be2c";
const OP: &str = "489166ea-fe32-4e16-a98d-702c86600c4d";
const TEXT: &str = "PRIVATE 🦀\ncheck\r\n";
const PIN: &str = "dev/main@aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const OPS: &[&str] = &[
    "bindings.resolve",
    "prompts.submit",
    "prompts.compose",
    "conversations.read",
];

fn target(source: &str) -> Value {
    json!({"thread":"dev/main","session":"owner/session","source":source,"binding":PIN})
}

async fn invoke(
    args: &[&str],
    operator: bool,
    operations: &[&str],
    reply: impl Fn(&Value) -> (u16, Value) + Sync + Send + 'static,
    exit: i32,
) -> Vec<(String, Value)> {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("PRIVATE_project");
    assert!(
        std::process::Command::new("git")
            .args(["init", "--template="])
            .arg(&repo)
            .output()
            .unwrap()
            .status
            .success()
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let token = if operator {
        "PRIVATE_operator".to_owned()
    } else {
        format!("orbint_{}", "a".repeat(64))
    };
    fs::write(
        dir.path().join("orb.json"),
        json!({"thread":"dev/default","listen":addr,"mesh":{"id":ORB},
        "control_token":token})
        .to_string(),
    )
    .unwrap();
    fs::write(
        dir.path().join("profile.json"),
        json!({"host":"dev","id":ORB,"address":addr,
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
    let mut input = fs::File::open(dir.path().join("input")).unwrap();

    let mut granted = vec!["capabilities.read"];
    granted.extend_from_slice(operations);
    let caps = json!({"orb":{"host":"dev","id":ORB},"operations":granted,
        "binding_management":operator,"prompt_operation_ids":true});
    let calls = Arc::new(Mutex::new(Vec::new()));
    let log = calls.clone();
    let reply = Arc::new(reply);
    let app = Router::new().fallback(move |req: Request| {
        let path = req
            .uri()
            .path()
            .strip_prefix("/api/v1/")
            .unwrap()
            .to_owned();
        assert_eq!(req.headers()["authorization"], format!("Bearer {token}"));
        if !operator {
            assert_eq!(req.headers()["x-orbmux-expected-id"], ORB);
        }
        let log = log.clone();
        let reply = reply.clone();
        let caps = caps.clone();
        async move {
            let body = match path.as_str() {
                "capabilities" => Value::Null,
                "conversation" => {
                    assert_eq!(req.method(), Method::GET);
                    json!(
                        Query::<BTreeMap<String, String>>::try_from_uri(req.uri())
                            .unwrap()
                            .0
                    )
                }
                _ => {
                    assert_eq!(req.method(), Method::POST);
                    let bytes = to_bytes(req.into_body(), 65536).await.unwrap();
                    serde_json::from_slice(&bytes).unwrap()
                }
            };
            log.lock().unwrap().push((path.clone(), body.clone()));
            let (status, mut data) = match path.as_str() {
                "capabilities" => (200, caps),
                "compose" | "submit" => {
                    let state = if path == "submit" { "queued" } else { "draft" };
                    let mut row = json!({"thread":body["thread"], "state":state});
                    if let Some(id) = body.get("operation_id") {
                        row["operation_id"] = id.clone();
                    }
                    (200, row)
                }
                "conversation" => (200, json!({"thread":body["thread"],"messages":[]})),
                _ => reply(&body),
            };
            if status == 200 {
                data = json!({"version":1,"data":data});
            } else {
                data = json!({"version":1,"error":{"code":data,"message":"PRIVATE diagnostics"}});
            }
            (StatusCode::from_u16(status).unwrap(), Json(data))
        }
    });
    let server = tokio::spawn(axum::serve(listener, app).into_future());
    let mut cli = Command::new(env!("CARGO_BIN_EXE_orbmux"));
    cli.current_dir(repo)
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME");
    if operator {
        cli.args(["-c", "../orb.json"]);
    }
    cli.args(args);
    if !operator {
        cli.args(["--profile", "../profile.json"]);
    }
    let output = cli
        .stdin(input.try_clone().unwrap())
        .kill_on_drop(true)
        .output()
        .await
        .unwrap();
    server.abort();
    let err = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(exit), "{args:?} {err}");
    assert!(
        !err.contains("PRIVATE") && !err.contains("orbint_") && !err.contains(PIN),
        "{err}"
    );
    if exit == 0 {
        assert!(err.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&output.stdout).unwrap()["version"],
            1
        );
    } else {
        assert!(!err.is_empty());
        assert!(output.stdout.is_empty());
        assert_eq!(input.stream_position().unwrap(), 0);
    }
    calls.lock().unwrap().clone()
}

#[tokio::test]
async fn explicit_target_beats_buffer_and_buffer_beats_project() {
    let calls = invoke(
        &[
            "compose",
            "--stdin",
            "--thread",
            "dev/main",
            "--buffer",
            "PRIVATE",
            "--project",
            "missing",
        ],
        false,
        &["prompts.compose"],
        |_| panic!(),
        0,
    )
    .await;
    assert_eq!(
        calls[1..],
        [("compose".into(), json!({"thread":"dev/main","text":TEXT}))]
    );

    let calls = invoke(
        &[
            "submit",
            "--stdin",
            "--buffer",
            PIN,
            "--project",
            "missing",
            "--operation-id",
            OP,
        ],
        false,
        OPS,
        |_| (200, target("buffer")),
        0,
    )
    .await;
    assert_eq!(
        calls[1..],
        [
            ("bindings/resolve".into(), json!({"binding":PIN})),
            (
                "submit".into(),
                json!({"thread":"dev/main","binding":PIN,"text":TEXT,"operation_id":OP})
            )
        ]
    );
    let calls = invoke(
        &[
            "bindings",
            "resolve",
            "--thread",
            "dev/main",
            "--buffer",
            "PRIVATE",
            "--project",
            "missing",
        ],
        false,
        OPS,
        |_| (200, target("explicit")),
        0,
    )
    .await;
    assert_eq!(
        calls[1..],
        [("bindings/resolve".into(), json!({"thread":"dev/main"}))]
    );
}

fn project(body: &Value) -> (u16, Value) {
    let mut row = target("project");
    row["project"] = body["project"].clone();
    (200, row)
}

#[tokio::test]
async fn project_guards_actions_and_only_its_digest_leaves_the_client() {
    for action in ["conversation", "compose", "submit"] {
        let mut args = vec![action, "--project", "."];
        if action != "conversation" {
            args.push("--stdin");
        }
        let calls = invoke(&args, false, OPS, project, 0).await;
        let key = calls[1].1["project"].as_str().unwrap();
        assert_eq!(key.len(), 64);
        assert!(
            key.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_eq!(
            calls[1],
            ("bindings/resolve".into(), json!({"project":key}))
        );
        let mut guard = json!({"thread":"dev/main","binding":PIN,"project":key});
        if action != "conversation" {
            guard["text"] = json!(TEXT);
        }
        assert_eq!(calls[2], (action.into(), guard));
    }
}

#[tokio::test]
async fn only_operator_can_manage_a_checkout() {
    for action in ["set", "clear"] {
        let mut args = vec!["bindings", action, "--project", "."];
        if action == "set" {
            args.extend(["--thread", "dev/main"]);
        }
        let calls = invoke(&args, false, OPS, |_| panic!(), 4).await;
        assert!(calls.len() <= 1);
        let calls = invoke(
            &args,
            true,
            OPS,
            move |body| {
                if action == "set" {
                    project(body)
                } else {
                    (200, json!({"project":body["project"],"cleared":true}))
                }
            },
            0,
        )
        .await;
        let key = calls[1].1["project"].as_str().unwrap();
        let mut body = json!({"project":key});
        if action == "set" {
            body["thread"] = json!("dev/main");
        }
        assert_eq!(calls[1], (format!("bindings/{action}"), body));
    }
}

#[tokio::test]
async fn missing_or_inconsistent_bindings_leave_stdin_unread() {
    let args = &["submit", "--stdin", "--buffer", PIN, "--project", "."];
    for (field, wrong) in [
        ("source", "project"),
        ("binding", &format!("dev/main@{}", "b".repeat(64))),
        ("binding", &format!("dev/main@{}", "A".repeat(64))),
        ("thread", "dev/other"),
        ("session", "invalid"),
        ("project", "PRIVATE"),
    ] {
        let mut row = target("buffer");
        row[field] = json!(wrong);
        let calls = invoke(args, true, OPS, move |_| (200, row.clone()), 8).await;
        assert_eq!(calls.len(), 2);
    }
    for (status, code, exit) in [
        (404, "binding_unavailable", 5),
        (409, "binding_conflict", 6),
    ] {
        let calls = invoke(args, true, OPS, move |_| (status, json!(code)), exit).await;
        assert_eq!(calls.len(), 2);
    }
    for ops in [&["prompts.submit"][..], &["bindings.resolve"][..]] {
        assert_eq!(invoke(args, false, ops, |_| panic!(), 4).await.len(), 1);
    }
    let calls = invoke(
        &["submit", "--stdin", "--project", "."],
        false,
        OPS,
        |body| {
            let (_, mut row) = project(body);
            row["thread"] = json!("other/main");
            row["binding"] = json!(PIN.replace("dev/", "other/"));
            (200, row)
        },
        6,
    )
    .await;
    assert_eq!(calls.len(), 2);
    let calls = invoke(
        &["submit", "--stdin", "--project", "."],
        false,
        OPS,
        |_| (200, target("project")),
        8,
    )
    .await;
    assert_eq!(calls.len(), 2);
}

#[tokio::test]
async fn malformed_selectors_never_fall_back_to_defaults() {
    for args in [
        vec!["bindings", "resolve"],
        vec!["bindings", "set", "--project", "."],
        vec![
            "bindings",
            "clear",
            "--project",
            ".",
            "--thread",
            "dev/main",
        ],
        vec![
            "compose",
            "--stdin",
            "--buffer",
            "PRIVATE",
            "--project",
            ".",
        ],
        vec!["compose", "--stdin", "--project", "PRIVATE_missing"],
    ] {
        assert!(invoke(&args, true, OPS, |_| panic!(), 2).await.is_empty());
    }
}
