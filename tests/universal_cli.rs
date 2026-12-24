//! A standalone client receives only a grant file and loopback address.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

const THREAD: &str = "devbox/default";

struct Client {
    address: String,
    path: PathBuf,
    token: String,
}

impl Client {
    fn new(orb: &Orb, name: &str, scope: &str, preset: &str) -> Self {
        let grant = orb.run(&[
            "integration",
            "grant",
            name,
            "--scope",
            scope,
            "--preset",
            preset,
        ]);
        let path = orb.dir.join(format!("{name}.grant"));
        fs::write(&path, grant.to_string()).unwrap();
        Self {
            address: hosts::config(orb)["listen"].as_str().unwrap().into(),
            path,
            token: grant["token"].as_str().unwrap().into(),
        }
    }

    fn call(&self, args: &[&str], input: &[u8]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_orbmux"));
        cmd.env_remove("HOME")
            .env_remove("XDG_CONFIG_HOME")
            .args(args)
            .arg("--address")
            .arg(&self.address)
            .arg("--grant-file")
            .arg(&self.path);
        invoke(cmd, input)
    }

    fn read(&self, args: &[&str]) -> Value {
        success(self.call(args, b""))
    }

    fn fails(&self, args: &[&str], input: &[u8], code: i32) {
        let output = self.call(args, input);
        let err = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(code), "{args:?} {err}");
        assert!(output.stdout.is_empty() && !err.is_empty());
        assert!(!err.contains(&self.token) && !err.contains("PRIVATE"));
    }
}

fn invoke(mut command: Command, input: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

fn success(output: Output) -> Value {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["version"], 1);
    assert!(value.get("error").is_none());
    value["data"].clone()
}

fn wait_for(orb: &Orb, status: &str) {
    let until = Instant::now() + Duration::from_secs(5);
    while orb.run(&["threads", "list"])["data"]["threads"][0]["status"] != status {
        assert!(Instant::now() < until, "missing {status}");
        sleep(Duration::from_millis(25));
    }
}

const COMPOSE: &[&str] = &["compose", "--stdin", "--thread", THREAD];
const SUBMIT: &[&str] = &["submit", "--stdin", "--thread", THREAD];
const READ: &[&str] = &["conversation", "--thread", THREAD];

#[test]
fn editor_prepares_exact_private_stdin_for_operator_review() {
    let mut orb = Orb::new();
    orb.start();
    let editor = Client::new(&orb, "editor", "thread:devbox/default", "editor");
    let reader = Client::new(&orb, "reader", "session:devbox/default", "reader");
    let text = "  PRIVATE 🦀\n\nSecond line\r\n";
    assert_eq!(
        success(editor.call(COMPOSE, text.as_bytes())),
        json!({"thread":THREAD,"state":"draft"})
    );
    editor.fails(READ, b"", 4);
    reader.fails(SUBMIT, b"PRIVATE", 4);
    for args in [COMPOSE, SUBMIT] {
        editor.fails(args, b"PRIVATE REPLACEMENT", 6);
    }
    orb.stop();
    orb.start();
    assert_eq!(reader.read(READ), json!({"thread":THREAD,"messages":[]}));
    assert!(
        !reader
            .read(&["threads", "list"])
            .to_string()
            .contains("PRIVATE")
    );
    assert_eq!(orb.run(&["status"])["draft"], text);
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn explicit_submit_starts_a_turn_and_reader_sees_only_messages() {
    let mut orb = Orb::new();
    orb.start();
    let editor = Client::new(&orb, "editor", "host:devbox", "editor");
    let reader = Client::new(&orb, "reader", "orb", "reader");
    assert_eq!(
        success(editor.call(SUBMIT, b"Run both suites")),
        json!({"thread":THREAD,"state":"queued"})
    );
    wait_for(&orb, "turn_finished");
    let data = reader.read(READ);
    let id = &data["messages"][0]["turn_id"];
    assert!(id.is_string());
    assert_eq!(
        data,
        json!({"thread":THREAD,"messages":[
            {"turn_id":id, "role":"user","text":"Run both suites"},
            {"turn_id":id, "role":"assistant","text":"Now checking integration."}
        ]})
    );
    assert_eq!(orb.run(&["conversation"])["data"], data);
    assert_eq!(
        success(editor.call(COMPOSE, b"PRIVATE follow-up"))["state"],
        "draft"
    );
    assert_eq!(reader.read(READ), data);
    assert_eq!(orb.run(&["status"])["draft"], "PRIVATE follow-up");
    assert_eq!(
        fs::read_to_string(orb.dir.join("launches"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn pending_approval_cannot_be_answered_from_stdin() {
    let mut orb = Orb::new();
    orb.start();
    let editor = Client::new(&orb, "editor", "orb", "editor");
    let observer = Client::new(&orb, "notify", "orb", "observer");
    let list = [
        "threads",
        "list",
        "--status",
        "waiting_for_you",
        "--format",
        "json",
    ];
    assert_eq!(observer.read(&list), json!({"threads":[]}));
    orb.run(&["say", "Start"]);
    wait_for(&orb, "waiting_for_you");
    let waiting = observer.read(&list);
    assert_eq!(waiting["threads"][0]["pending_request"], "approval");
    for args in [COMPOSE, SUBMIT] {
        editor.fails(args, b"yes", 6);
    }
    assert_eq!(observer.read(&list), waiting);
    assert!(!orb.run(&["conversation"]).to_string().contains("Proceed?"));
    fs::write(orb.dir.join("finish"), "").unwrap();
}

#[test]
fn operator_pipeline_uses_default_thread_and_scoped_failures_stay_scoped() {
    let mut orb = Orb::new();
    orb.start();
    let mut client = Client::new(&orb, "editor", "thread:devbox/default", "editor");
    client.fails(&["compose", "--stdin"], b"PRIVATE", 2);
    client.fails(&["submit", "--thread", THREAD], b"", 2);
    client.fails(&["threads", "list", "--status", "oops"], b"", 2);
    for input in [b" \n".as_slice(), b"PRIVATE\xff", &vec![b'x'; 16385]] {
        client.fails(COMPOSE, input, 2);
    }
    client.fails(
        &["compose", "--stdin", "--thread", "other/default"],
        b"PRIVATE",
        5,
    );
    client.fails(
        &["submit", "--stdin", "--thread", "devbox/missing"],
        b"PRIVATE",
        5,
    );
    let mut cmd = orb.command();
    cmd.args(["compose", "--stdin"]);
    assert_eq!(success(invoke(cmd, b"PRIVATE operator"))["thread"], THREAD);
    orb.run(&["integration", "revoke", "editor"]);
    client.fails(&["capabilities"], b"", 3);
    client.fails(SUBMIT, b"PRIVATE", 3);
    fs::write(&client.path, br#"{"token":"PRIVATE"}"#).unwrap();
    client.fails(&["capabilities"], b"", 3);
    fs::write(&client.path, json!({"token":client.token}).to_string()).unwrap();
    client.address = "192.0.2.1:8000".into();
    client.fails(&["capabilities"], b"", 2);
    client.address = format!("127.0.0.1:{}", common::port());
    client.fails(&["capabilities"], b"", 7);
    assert_eq!(orb.run(&["status"])["draft"], "PRIVATE operator");
}

#[test]
fn old_editor_grant_keeps_its_original_operations() {
    let mut orb = Orb::new();
    let client = Client::new(&orb, "old", "orb", "editor");
    let path = orb.dir.join("integrations.json");
    let mut entries: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    entries[0]["access"]["operations"] = json!(["capabilities.read", "threads.list"]);
    fs::write(path, entries.to_string()).unwrap();
    orb.start();
    assert_eq!(
        client.read(&["capabilities"]),
        json!({"operations":["capabilities.read","threads.list"]})
    );
    client.fails(COMPOSE, b"PRIVATE", 4);
    client.fails(SUBMIT, b"PRIVATE", 4);
}

#[tokio::test]
async fn api_checks_operations_scope_and_body_without_trusting_the_cli() {
    let mut orb = Orb::new();
    orb.start();
    let path = orb.dir.join("workspaces.json");
    fs::write(&path, r#"{"One":["devbox/default"]}"#).unwrap();
    let writer = orb.run(&[
        "integration",
        "grant",
        "draft",
        "--scope",
        "workspace:One",
        "--preset",
        "custom",
        "--allow",
        "prompts.compose",
    ]);
    let writer = writer["token"].as_str().unwrap();
    let reader = Client::new(&orb, "read", "workspace:One", "reader");
    let base = format!("http://{}/api/v1", reader.address);
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let body = json!({"thread":THREAD,"text":"PRIVATE"});
    let post = |path: &str, token: &str, data: &Value| {
        http.post(format!("{base}/{path}"))
            .bearer_auth(token)
            .json(data)
    };
    let read = |token: &str| {
        http.get(format!("{base}/conversation?thread={THREAD}"))
            .bearer_auth(token)
    };
    async fn denied(request: reqwest::RequestBuilder, status: u16, code: &str) {
        let response = request.send().await.unwrap();
        assert_eq!(response.status().as_u16(), status);
        let value: Value = response.json().await.unwrap();
        assert_eq!(value["version"], 1);
        assert!(value.get("data").is_none());
        assert_eq!(value["error"]["code"], code);
        assert!(!value.to_string().contains("PRIVATE"));
    }
    denied(post("compose", "bad", &body), 401, "unauthorized").await;
    denied(post("submit", writer, &body), 403, "forbidden").await;
    denied(post("compose", &reader.token, &body), 403, "forbidden").await;
    denied(read(writer), 403, "forbidden").await;
    for data in [
        json!({"thread":THREAD,"text":"PRIVATE","send":true}),
        json!({"thread":"PRIVATE","text":"x"}),
        json!({"thread":THREAD,"text":" "}),
        json!({"thread":THREAD,"text":"x".repeat(16385)}),
        json!({"thread":THREAD,"text":"x".repeat(150000)}),
    ] {
        denied(post("compose", writer, &data), 400, "invalid_request").await;
    }
    assert!(
        read(&reader.token)
            .send()
            .await
            .unwrap()
            .status()
            .is_success()
    );
    fs::write(&path, "{}").unwrap();
    denied(read(&reader.token), 404, "thread_unavailable").await;
    denied(
        post("compose", writer, &body).header("x-orbmux-target", "devbox"),
        404,
        "thread_unavailable",
    )
    .await;
    fs::write(&path, r#"{"One":["devbox/default"]}"#).unwrap();
    orb.run(&["archive-thread"]);
    denied(read(&reader.token), 404, "thread_unavailable").await;
    denied(post("compose", writer, &body), 404, "thread_unavailable").await;
    orb.run(&["restore-thread"]);
    let (a, b) = tokio::join!(
        post("compose", writer, &body).send(),
        post("compose", writer, &body).send()
    );
    let mut statuses = [a.unwrap().status().as_u16(), b.unwrap().status().as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    assert_eq!(orb.run(&["status"])["draft"], "PRIVATE");
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn reported_question_and_result_remain_operator_decisions() {
    let mut orb = Orb::new();
    let mut cfg = hosts::config(&orb);
    cfg["worker"] = json!([
        "python3",
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/manual_review_worker.py"
        )
    ]);
    hosts::save(&orb, cfg);
    orb.start();
    let client = Client::new(&orb, "editor", "orb", "editor");
    orb.run(&["say", "Ask for input"]);
    wait_for(&orb, "waiting_for_you");
    client.fails(SUBMIT, b"PRIVATE answer", 6);
    orb.run(&["say", "PRIVATE response"]);
    wait_for(&orb, "ready_for_review");
    client.fails(SUBMIT, b"PRIVATE followup", 6);
    let messages = orb.run(&["conversation"])["data"]["messages"].clone();
    assert_eq!(messages[0]["text"], "Ask for input");
    assert_eq!(messages[1]["role"], "result");
    assert_eq!(messages[1]["text"], "Checks passed for PRIVATE response");
    assert_eq!(messages.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn client_rejects_another_major_before_transmitting_stdin() {
    use axum::{Json, Router, routing::get};
    let orb = Orb::new();
    let mut client = Client::new(&orb, "editor", "orb", "editor");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    client.address = listener.local_addr().unwrap().to_string();
    let app = Router::new()
        .route("/api/v1/capabilities",get(||async {
            Json(json!({"version":2,"data":{"operations":["capabilities.read","prompts.submit"]}}))
        }))
        .fallback(||async { Json(json!({"version":1,"data":{"thread":THREAD,"state":"queued"}})) });
    let server = tokio::spawn(axum::serve(listener, app).into_future());
    tokio::task::spawn_blocking(move || client.fails(SUBMIT, b"PRIVATE", 8))
        .await
        .unwrap();
    server.abort();
}

#[test]
fn scoped_targets_require_the_local_executor_and_current_session() {
    let (root, build, dev) = hosts::chain();
    root.run(&["hosts"]);
    let root_editor = Client::new(&root, "editor", "orb", "editor");
    assert!(
        root_editor.read(&["threads", "list"])["threads"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["thread"] == "devbox/main")
    );
    root_editor.fails(
        &["submit", "--stdin", "--thread", "devbox/main"],
        b"PRIVATE",
        5,
    );
    assert!(dev.run(&["status"])["turns"].as_array().unwrap().is_empty());
    let owner = Client::new(&dev, "owner", "session:buildbox/main", "reader");
    let other = Client::new(&dev, "other", "session:devbox/main", "reader");
    let parked = dev.run(&[
        "park",
        "PRIVATE",
        "--session",
        "buildbox/main",
        "--name",
        "Example",
    ]);
    let key = format!("devbox/{}", parked["thread_id"].as_str().unwrap());
    let args = ["conversation", "--thread", &key];
    assert_eq!(owner.read(&args), json!({"thread":key,"messages":[]}));
    other.fails(&args, b"", 5);
    build.run(&["archive-session", "buildbox/main"]);
    assert_eq!(
        build
            .command()
            .args(["conversation", "--thread", "buildbox/main"])
            .output()
            .unwrap()
            .status
            .code(),
        Some(5)
    );
}

#[test]
fn revoking_while_the_client_is_uploading_stops_the_write() {
    use std::{
        io::{BufRead, BufReader, Read},
        net::TcpStream,
    };
    let mut orb = Orb::new();
    orb.start();
    let client = Client::new(&orb, "editor", "orb", "editor");
    let mut socket = TcpStream::connect(&client.address).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let body = json!({"thread":THREAD,"text":"PRIVATE"}).to_string();
    write!(socket,"POST /api/v1/compose HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nExpect: 100-continue\r\n\r\n",client.address,client.token,body.len()).unwrap();
    // Hyper sends Continue once the handler asks for the body.
    let mut reply = BufReader::new(socket);
    let mut line = String::new();
    reply.read_line(&mut line).unwrap();
    assert!(line.starts_with("HTTP/1.1 100 "));
    orb.run(&["integration", "revoke", "editor"]);
    reply.get_mut().write_all(body.as_bytes()).unwrap();
    let mut final_reply = String::new();
    reply.read_to_string(&mut final_reply).unwrap();
    assert!(final_reply.contains("HTTP/1.1 401 "), "{final_reply}");
    assert!(orb.run(&["status"])["draft"].is_null());
}
