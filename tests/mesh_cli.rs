//! Exercise the real public client against a loopback listener. No operator
//! configuration, dashboard or host tree is needed to use an explicit profile.
use axum::{
    Json, Router,
    extract::Request,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use std::{
    fs,
    process::Stdio,
    sync::{Arc, Mutex},
};
use tokio::{io::AsyncWriteExt, process::Command, task::JoinHandle};
use uuid::Uuid;

const ID: &str = "dff9ca11-394f-4926-b462-0e065858be2c";

struct Fixture {
    dir: tempfile::TempDir,
    calls: Arc<Mutex<Vec<String>>>,
    server: JoinHandle<std::io::Result<()>>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Fixture {
    async fn new(orb: Value) -> Self {
        let routes = json!([
            {"host":"devbox","id":ID,"online":true,"selected":["devbox"],
             "paths":[{"path":["devbox"],"online":true}]},
            {"host":"worker","id":Uuid::new_v4(),"online":false,"selected":null,
             "paths":[{"path":["devbox","worker"],"online":false}]}
        ]);
        Self::with_routes(orb, routes).await
    }

    async fn with_routes(orb: Value, routes: Value) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let token = format!("orbint_{}", "a".repeat(64));
        fs::write(
            dir.path().join("grant.json"),
            json!({"token":token}).to_string(),
        )
        .unwrap();
        fs::write(
            dir.path().join("profile.json"),
            json!({
                "address": listener.local_addr().unwrap(), "host":"devbox", "id":ID,
                "grant_file":"grant.json"
            })
            .to_string(),
        )
        .unwrap();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let log = calls.clone();
        let auth = format!("Bearer {token}");
        let app = Router::new().fallback(move |req: Request| {
            let path = req.uri().path().to_owned();
            log.lock().unwrap().push(path.clone());
            let authenticated = req
                .headers()
                .get("authorization")
                .is_some_and(|h| h == auth.as_str())
                && req
                    .headers()
                    .get("x-orbmux-expected-id")
                    .is_some_and(|h| h == ID);
            let orb = orb.clone();
            let routes = routes.clone();
            async move {
                if !authenticated || req.uri().query().is_some() && path == "/api/v1/routes" {
                    return StatusCode::BAD_REQUEST.into_response();
                }
                reply(&path, orb, routes)
            }
        });
        Self {
            dir,
            calls,
            server: tokio::spawn(axum::serve(listener, app).into_future()),
        }
    }

    async fn run(&self, args: &[&str], exit: i32) -> Value {
        let mut child = Command::new(env!("CARGO_BIN_EXE_orbmux"))
            .env_remove("HOME")
            .env_remove("XDG_CONFIG_HOME")
            .args(args)
            .arg("--profile")
            .arg(self.dir.path().join("profile.json"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        if args == SUBMIT {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(b"PRIVATE input")
                .await
                .unwrap();
        }
        let reply = child.wait_with_output().await.unwrap();
        let err = String::from_utf8(reply.stderr).unwrap();
        assert_eq!(reply.status.code(), Some(exit), "{args:?} {err}");
        assert_eq!(err.is_empty(), exit == 0);
        assert!(!err.contains("orbint_") && !err.contains("PRIVATE"));
        if exit == 7 {
            assert!(err.contains("before retrying"));
        }
        if exit != 0 {
            assert!(reply.stdout.is_empty());
            return Value::Null;
        }
        serde_json::from_slice::<Value>(&reply.stdout).unwrap()["data"].clone()
    }
}

fn reply(path: &str, orb: Value, routes: Value) -> Response {
    let data = match path {
        "/api/v1/capabilities" => json!({"orb":orb, "operations":[
            "capabilities.read","routes.read","events.subscribe","prompts.submit","conversations.read","future.op"
        ]}),
        "/api/v1/routes" => json!({"routes":routes}),
        "/api/v1/submit" => json!({"thread":"devbox/main","state":"queued"}),
        "/api/v1/events" => {
            return (
                [("content-type", "application/x-ndjson")],
                "{\"version\":1,\"error\":{\"code\":\"forbidden\",\"message\":\"PRIVATE\"}}\n",
            )
                .into_response();
        }
        "/api/v1/conversation" => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({
                    "version":1,"error":{"code":"route_unavailable","message":"PRIVATE"}
                })),
            )
                .into_response();
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    Json(json!({"version":1,"data":data})).into_response()
}

const SUBMIT: &[&str] = &["submit", "--thread", "devbox/main", "--stdin"];

#[tokio::test]
async fn the_profile_pins_discovery_reads_writes_and_subscriptions() {
    let f = Fixture::new(json!({"host":"devbox","id":ID})).await;
    let all = f.run(&["routes"], 0).await;
    assert_eq!(all["routes"].as_array().unwrap().len(), 2);
    let filtered = f
        .run(&["routes", "--host", "worker", "--format", "json"], 0)
        .await;
    assert_eq!(filtered["routes"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["routes"][0]["host"], "worker");
    assert_eq!(f.run(SUBMIT, 0).await["state"], "queued");
    f.run(&["events", "subscribe", "--live"], 4).await;
    f.run(&["conversation", "--thread", "devbox/main"], 7).await;
}

#[tokio::test]
async fn routes_reject_inconsistent_paths_before_filtering_or_printing() {
    let source = json!({"host":"devbox","id":ID});
    let longest = json!(["devbox", "a", "b", "c", "d", "e", "f", "g", "worker"]);
    let route = json!({
        "host":"worker","id":Uuid::new_v4(),"online":true,"selected":longest,
        "paths":[
            {"path":["devbox","worker"],"online":false},
            {"path":longest,"online":true,"future":"kept"}
        ],
        "future_field":true
    });
    let valid = Fixture::with_routes(source.clone(), json!([route])).await;
    assert_eq!(valid.run(&["routes"], 0).await["routes"][0], route);
    for (field, value) in [
        ("/id", json!(Uuid::nil())),
        ("/host", json!("wrong")),
        ("/paths", json!([])),
        ("/online", json!(false)),
        ("/selected", Value::Null),
        ("/selected", json!(["devbox", "worker"])),
        ("/selected", json!(["devbox", "unseen", "worker"])),
        ("/paths/1/online", json!(false)),
        ("/paths/0/online", json!(1)),
        ("/paths/0/path", json!([])),
        ("/paths/0/path", json!(["devbox", "bad/host", "worker"])),
        ("/paths/0/path", json!(["wrong", "worker"])),
        ("/paths/0/path", json!(["devbox", "wrong"])),
        ("/paths/0/path", json!(["devbox", "a", "devbox", "worker"])),
        (
            "/paths/0/path",
            json!(["devbox", "a", "b", "c", "d", "e", "f", "g", "h", "worker"]),
        ),
    ] {
        let mut bad = route.clone();
        *bad.pointer_mut(field).unwrap() = value;
        let f = Fixture::with_routes(source.clone(), json!([bad])).await;
        f.run(&["routes", "--host", "devbox"], 8).await;
    }
    let mut offline = route;
    offline["online"] = json!(false);
    offline["selected"] = Value::Null;
    let f = Fixture::with_routes(source, json!([offline])).await;
    f.run(&["routes"], 8).await;
}

#[tokio::test]
async fn a_missing_or_mismatched_identity_stops_before_prompt_delivery() {
    for orb in [
        Value::Null,
        json!({"host":"other","id":ID}),
        json!({"host":"devbox","id":Uuid::new_v4()}),
    ] {
        let f = Fixture::new(orb).await;
        f.run(SUBMIT, 6).await;
        assert_eq!(*f.calls.lock().unwrap(), ["/api/v1/capabilities"]);
    }
}

#[tokio::test]
async fn profile_misuse_and_invalid_files_never_trigger_an_operator_fallback() {
    let f = Fixture::new(json!({"host":"devbox","id":ID})).await;
    for args in [
        &["conversation"][..],
        &["submit", "--thread", "other/main", "--stdin"],
        &["routes", "--host", "bad/host"],
        &["routes", "--thread", "devbox/main"],
        &[
            "routes",
            "--grant-file",
            "grant.json",
            "--address",
            "127.0.0.1:1",
        ],
    ] {
        f.run(args, 2).await;
    }
    fs::write(f.dir.path().join("grant.json"), br#"{"token":"PRIVATE"}"#).unwrap();
    f.run(&["routes"], 3).await;
    let path = f.dir.path().join("profile.json");
    let mut profile: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for address in ["192.0.2.1:5000", "127.0.0.1:0"] {
        profile["address"] = json!(address);
        fs::write(&path, profile.to_string()).unwrap();
        f.run(&["routes"], 2).await;
    }
    fs::write(path, br#"{"host":"PRIVATE"}"#).unwrap();
    f.run(&["routes"], 2).await;
    assert!(f.calls.lock().unwrap().is_empty());
}
