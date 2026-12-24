//! Exercise the public JSON Lines stream without the Orbmux client.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use reqwest::{Client, Response};
use serde_json::{Value, json};
use std::{fs, time::Duration};
use tokio::time::timeout;

const DEFAULT: &str = "devbox/default";

fn grant(orb: &Orb, scope: &str) -> String {
    orb.run(&["integration", "grant", "notify", "--scope", scope])["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn client(orb: &Orb) -> (Client, String) {
    let http = Client::builder()
        .no_proxy()
        .read_timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    let base = format!("http://{}", hosts::config(orb)["listen"].as_str().unwrap());
    (http, base)
}

async fn get(orb: &Orb, token: &str, query: &str) -> Response {
    let (http, base) = client(orb);
    http.get(format!("{base}/api/v1/events?{query}"))
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
}

struct Stream {
    reply: Response,
    buffer: Vec<u8>,
}

impl Stream {
    async fn open(orb: &Orb, token: &str, query: &str) -> Self {
        let reply = get(orb, token, query).await;
        assert_eq!(reply.status(), 200);
        assert_eq!(reply.headers()["content-type"], "application/x-ndjson");
        Self {
            reply,
            buffer: Vec::new(),
        }
    }

    async fn line(&mut self) -> Value {
        timeout(Duration::from_secs(5), async {
            loop {
                while let Some(end) = self.buffer.iter().position(|b| *b == b'\n') {
                    let bytes: Vec<_> = self.buffer.drain(..=end).collect();
                    if bytes.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    let frame = std::str::from_utf8(&bytes).unwrap();
                    for private in [
                        "PRIVATE",
                        "orbint_",
                        "Proceed?",
                        "Which fixture?",
                        "Checking fixtures",
                        "First ",
                    ] {
                        assert!(!frame.contains(private));
                    }
                    let value: Value = serde_json::from_str(frame).unwrap();
                    assert_eq!(value["version"], 1);
                    return value;
                }
                let bytes = self.reply.chunk().await.unwrap().expect("unexpected EOF");
                self.buffer.extend_from_slice(&bytes);
            }
        })
        .await
        .expect("event stream stalled")
    }

    async fn data(&mut self) -> Value {
        let line = self.line().await;
        assert!(line.get("error").is_none(), "{line}");
        let data = &line["data"];
        assert!(data["cursor"].as_str().is_some_and(|s| !s.is_empty()));
        data.clone()
    }
}

async fn denied(orb: &Orb, token: &str, query: &str, status: u16, code: &str) {
    let reply = get(orb, token, query).await;
    assert_eq!(reply.status(), status);
    let response: Value = reply.json().await.unwrap();
    assert_eq!(response["version"], 1);
    assert_eq!(response["error"]["code"], code);
    assert!(response.get("data").is_none());
    assert!(!response.to_string().contains("PRIVATE"));
}

#[tokio::test]
async fn snapshot_has_a_continuation_and_revocation_ends_an_idle_stream() {
    let mut orb = Orb::new();
    orb.start();
    let token = grant(&orb, "thread:devbox/default");
    let mut events = Stream::open(&orb, &token, "mode=snapshot").await;
    // Write after the server replies but before consuming the snapshot.
    orb.run(&["rename-thread", "Updated"]);
    let snapshot = events.data().await;
    assert_eq!(snapshot["kind"], "snapshot");
    assert_eq!(
        snapshot["threads"],
        json!([{
            "thread":DEFAULT, "session":DEFAULT, "thread_name":"default",
            "status":"parked", "pending_request":null, "online":true, "provider":null
        }])
    );
    let change = events.data().await;
    assert_eq!(change["kind"], "thread.updated");
    assert_eq!(change["thread"], DEFAULT);
    assert_eq!(change["row"]["thread_name"], "Updated");
    assert_ne!(change["cursor"], snapshot["cursor"]);
    orb.run(&["integration", "revoke", "notify"]);
    let terminal = events.line().await;
    assert_eq!(terminal["error"]["code"], "unauthorized");
    assert!(terminal.get("data").is_none());
    assert!(events.reply.chunk().await.unwrap().is_none());
    let after = format!("after={}", snapshot["cursor"].as_str().unwrap());
    denied(&orb, &token, &after, 401, "unauthorized").await;
}

#[tokio::test]
async fn live_skips_history_then_resume_delivers_each_later_change_in_order() {
    let mut orb = Orb::new();
    orb.start();
    let token = grant(&orb, "orb");
    orb.run(&["rename-thread", "Before subscription"]);
    let mut live = Stream::open(&orb, &token, "mode=live").await;
    let ready = live.data().await;
    assert_eq!(ready["kind"], "ready");
    assert!(ready.get("threads").is_none());
    orb.run(&["rename-thread", "Live name"]);
    let event = live.data().await;
    assert_eq!(event["row"]["thread_name"], "Live name");
    assert!(event["id"].as_str().is_some_and(|id| !id.is_empty()));
    drop(live);

    orb.run(&["rename-thread", "While disconnected"]);
    orb.run(&["archive-thread"]);
    let after = format!("after={}", ready["cursor"].as_str().unwrap());
    let mut replay = Stream::open(&orb, &token, &after).await;
    assert_eq!(replay.data().await["kind"], "ready");
    let duplicate = replay.data().await;
    assert_eq!(duplicate["id"], event["id"]);
    assert_eq!(duplicate["row"], event["row"]);
    let next = replay.data().await;
    assert_eq!(next["row"]["thread_name"], "While disconnected");
    assert_ne!(event["id"], next["id"]);
    let removed = replay.data().await;
    assert_eq!(removed["kind"], "thread.removed");
    assert_eq!(removed["thread"], DEFAULT);
    assert!(removed.get("row").is_none());
    orb.run(&["restore-thread"]);
    assert_eq!(replay.data().await["kind"], "thread.created");
    drop(replay);

    orb.stop();
    orb.start();
    denied(&orb, &token, &after, 410, "cursor_expired").await;
}

#[tokio::test]
async fn workspace_replay_and_live_delivery_check_current_membership() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/project", "Project"]);
    let draft = orb.run(&[
        "park",
        "PRIVATE",
        "--session",
        "devbox/project",
        "--name",
        "Visible",
    ]);
    let other = format!("devbox/{}", draft["thread_id"].as_str().unwrap());
    let membership = |sessions: &[&str]| {
        let next = orb.dir.join("workspaces.tmp");
        fs::write(&next, json!({"One":sessions}).to_string()).unwrap();
        fs::rename(next, orb.dir.join("workspaces.json")).unwrap();
    };
    membership(&[DEFAULT, "devbox/project"]);
    let token = grant(&orb, "workspace:One");
    let snapshot = Stream::open(&orb, &token, "mode=snapshot")
        .await
        .data()
        .await;
    assert_eq!(snapshot["threads"].as_array().unwrap().len(), 2);

    orb.run(&["rename-thread", "PRIVATE replay"]);
    membership(&["devbox/project"]);
    orb.run(&["--thread", &other, "rename-thread", "Replay fence"]);
    let after = format!("after={}", snapshot["cursor"].as_str().unwrap());
    let mut events = Stream::open(&orb, &token, &after).await;
    assert_eq!(events.data().await["kind"], "ready");
    assert_eq!(events.data().await["row"]["thread_name"], "Replay fence");

    membership(&[DEFAULT]);
    orb.run(&["--thread", &other, "rename-thread", "PRIVATE live"]);
    orb.run(&["rename-thread", "Live fence"]);
    assert_eq!(events.data().await["row"]["thread_name"], "Live fence");
}

#[tokio::test]
async fn observer_sees_requests_but_never_drafts_auto_titles_or_request_text() {
    let mut orb = Orb::new();
    orb.start();
    let token = grant(&orb, "orb");
    let mut events = Stream::open(&orb, &token, "mode=live").await;
    assert_eq!(events.data().await["kind"], "ready");

    // The operator route generates a private automatic title.
    let (http, base) = client(&orb);
    let draft: Value = http
        .post(format!("{base}/threads"))
        .bearer_auth(hosts::config(&orb)["control_token"].as_str().unwrap())
        .json(&json!({"session":DEFAULT,"name":"PRIVATE_TITLE","text":"PRIVATE_BODY"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    let id = draft["thread_id"].as_str().unwrap();
    let thread = format!("devbox/{id}");
    let created = events.data().await;
    assert_eq!(created["kind"], "thread.created");
    assert_eq!(
        created["row"]["thread_name"],
        format!("Thread {}", &id[..8])
    );

    orb.run(&["--thread", &thread, "send"]);
    let mut started = false;
    loop {
        let data = events.data().await;
        assert_eq!(data["thread"], thread);
        if data["kind"] == "turn.started" {
            started = true;
        }
        if data["kind"] == "request.pending" {
            assert!(started);
            assert_eq!(data["row"]["status"], "waiting_for_you");
            assert_eq!(data["row"]["pending_request"], "approval");
            break;
        }
    }
    fs::write(orb.dir.join("finish"), "").unwrap();
    while events.data().await["kind"] != "turn.finished" {}
}

#[tokio::test]
async fn subscription_checks_operation_before_parsing_mode_or_cursor() {
    let mut orb = Orb::new();
    orb.start();
    let custom = |name: &str, operation: &str| {
        orb.run(&[
            "integration",
            "grant",
            name,
            "--scope",
            "orb",
            "--preset",
            "custom",
            "--allow",
            operation,
        ])["token"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let list = custom("listing", "threads.list");
    let events = custom("stream", "events.subscribe");
    denied(&orb, "invalid", "mode=PRIVATE", 401, "unauthorized").await;
    denied(&orb, &list, "mode=live", 403, "forbidden").await;
    for invalid in [
        "",
        "mode=PRIVATE",
        "mode=live&mode=snapshot",
        "mode=snapshot&after=PRIVATE",
        "mode=live&host=PRIVATE",
    ] {
        denied(&orb, &events, invalid, 400, "invalid_request").await;
    }
    let mut stream = Stream::open(&orb, &events, "mode=snapshot").await;
    assert_eq!(stream.data().await["kind"], "snapshot");
}

async fn watch_review_worker() -> (Orb, Stream) {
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
    let token = grant(&orb, "orb");
    let mut stream = Stream::open(&orb, &token, "mode=live").await;
    stream.data().await;
    (orb, stream)
}

#[tokio::test]
async fn repeated_results_are_visible_even_when_the_status_does_not_change() {
    let (orb, mut stream) = watch_review_worker().await;
    orb.run(&["say", "Revise the submission"]);
    let mut ids = Vec::new();
    loop {
        let data = stream.data().await;
        assert!(!data.to_string().contains("Revised"));
        if data["kind"] == "result.submitted" {
            ids.push(data["id"].clone());
            fs::write(orb.dir.join("work/revise"), "").unwrap();
        }
        if data["kind"] == "turn.finished" {
            break;
        }
    }
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
}

#[tokio::test]
async fn scoped_stream_follows_observed_descendant_connectivity() {
    let (root, _build, mut dev) = hosts::chain();
    root.run(&["hosts"]);
    let token = grant(&root, "thread:devbox/main");
    let mut stream = Stream::open(&root, &token, "mode=snapshot").await;
    let snapshot = stream.data().await;
    assert_eq!(snapshot["threads"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["threads"][0]["online"], true);
    for online in [false, true] {
        if online {
            dev.start();
        } else {
            dev.stop();
        }
        root.run(&["hosts", "--all"]);
        let change = stream.data().await;
        assert_eq!(change["thread"], "devbox/main");
        assert_eq!(change["kind"], "thread.connectivity");
        assert_eq!(change["row"]["online"], online);
    }
}

#[tokio::test]
async fn one_worker_checkpoint_can_both_submit_a_result_and_finish_a_turn() {
    let (orb, mut stream) = watch_review_worker().await;
    orb.run(&["say", "PRIVATE"]);
    let submitted = loop {
        let data = stream.data().await;
        if data["kind"] == "result.submitted" {
            break data;
        }
    };
    orb.run(&["rename-thread", "After result"]);
    let finished = stream.data().await;
    assert_eq!(finished["kind"], "turn.finished");
    assert_eq!(finished["row"]["status"], "ready_for_review");
    assert_eq!(submitted["row"], finished["row"]);
    assert_ne!(submitted["cursor"], finished["cursor"]);
    assert_ne!(submitted["id"], finished["id"]);
}
