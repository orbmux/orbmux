//! Exercise the wire format independently of the daemon's models.
mod common;
#[path = "common/hosts.rs"]
mod hosts;
#[path = "public_protocol/remote.rs"]
mod remote;

use anyhow::{Result, ensure};
use common::Orb;
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::{sleep, timeout};

const CAPS: &str = "/api/v1/capabilities";
const THREADS: &str = "/api/v1/threads";

fn request(orb: &Orb, method: Method, path: &str) -> RequestBuilder {
    let cfg = hosts::config(orb);
    let url = format!("http://{}{path}", cfg["listen"].as_str().unwrap());
    Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
        .request(method, url)
}

fn operator(orb: &Orb, method: Method, path: &str) -> RequestBuilder {
    request(orb, method, path).bearer_auth(hosts::config(orb)["control_token"].as_str().unwrap())
}

async fn get(orb: &Orb, path: &str) -> Response {
    operator(orb, Method::GET, path).send().await.unwrap()
}

async fn response(reply: Response, status: StatusCode) -> Value {
    assert_eq!(reply.status(), status);
    assert_eq!(reply.headers()["content-type"], "application/json");
    let body: Value = reply.json().await.unwrap();
    assert_eq!(body["version"], 1);
    assert_eq!(body.get("data").is_some(), status.is_success());
    assert_eq!(body.get("error").is_some(), !status.is_success());
    body
}

// A minimal client for a notification service. Accept additive changes, and
// never act on an unfamiliar version, operation or thread status.
fn waiting<'a>(caps: &Value, list: &'a Value) -> Result<Vec<&'a str>> {
    ensure!(caps["version"] == 1 && list["version"] == 1);
    ensure!(
        caps["data"]["operations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| op == "threads.list")
    );
    let mut addresses = vec![];
    for row in list["data"]["threads"].as_array().unwrap() {
        for key in ["thread", "session", "thread_name", "status"] {
            ensure!(row[key].is_string());
        }
        ensure!(row["online"].is_boolean());
        for key in ["provider", "pending_request"] {
            ensure!(row.get(key).is_some_and(|v| v.is_string() || v.is_null()));
        }
        if row["online"] == true && row["status"] == "waiting_for_you" {
            addresses.push(row["thread"].as_str().unwrap());
        }
    }
    Ok(addresses)
}

fn examples() -> Vec<Value> {
    include_str!("../docs/public-protocol.md")
        .split("```json\n")
        .skip(1)
        .map(|block| serde_json::from_str(block.split_once("\n```").unwrap().0).unwrap())
        .collect()
}

#[test]
fn documented_client_ignores_additions_but_rejects_another_major() -> Result<()> {
    let mut examples = examples();
    let mut list = examples.remove(1);
    let caps = &mut examples[0];
    assert_eq!(waiting(caps, &list)?, ["devbox/review"]);
    caps["data"]["operations"]
        .as_array_mut()
        .unwrap()
        .push(json!("future.read"));
    list["data"]["threads"][0]["extra"] = json!(true);
    for status in [
        "parked",
        "working",
        "waiting_for_you",
        "turn_finished",
        "failed",
        "interrupted",
        "ready_for_review",
        "done",
        "future",
    ] {
        list["data"]["threads"][0]["status"] = json!(status);
        assert_eq!(
            waiting(caps, &list)?.len(),
            usize::from(status == "waiting_for_you")
        );
    }
    list["version"] = json!(2);
    assert!(waiting(caps, &list).is_err());
    Ok(())
}

#[tokio::test]
async fn both_endpoints_require_local_operator_access_before_query_handling() {
    let mut orb = Orb::new();
    let mut cfg = hosts::config(&orb);
    cfg["parent"] = json!({"path":["root"],"token":"parent-credential"});
    cfg["reviewers"] = json!({"review":"review-credential"});
    hosts::save(&orb, cfg);
    orb.start();
    let examples = examples();
    for path in [CAPS, THREADS] {
        for token in [
            None,
            Some("bad-credential"),
            Some("paired-test-token"),
            Some("review-credential"),
            Some("parent-credential"),
        ] {
            let mut req = request(&orb, Method::GET, path);
            if let Some(token) = token {
                req = req.bearer_auth(token);
            }
            if token == Some("parent-credential") {
                req = req
                    .header("x-orbmux-host-path", "root/devbox")
                    .query(&[("thread", "devbox/default"), ("session", "devbox/default")]);
            }
            let error = response(req.send().await.unwrap(), StatusCode::UNAUTHORIZED).await;
            assert_eq!(error, examples[2]);
        }
        let reply = get(&orb, &format!("{path}?invalid=PRIVATE_QUERY")).await;
        let error = response(reply, StatusCode::BAD_REQUEST).await;
        assert_eq!(error["error"]["code"], "invalid_request");
        assert!(error["error"]["message"].is_string());
        assert!(!error.to_string().contains("PRIVATE_QUERY"));
    }
    let caps = response(get(&orb, CAPS).await, StatusCode::OK).await;
    assert_eq!(caps, examples[0]);
    assert_eq!(
        caps["data"]["operations"],
        json!([
            "capabilities.read",
            "threads.list",
            "conversations.read",
            "prompts.compose",
            "prompts.submit",
            "events.subscribe",
            "bindings.resolve"
        ])
    );
}

#[tokio::test]
async fn v1_never_falls_back_to_operator_reads_or_writes() {
    let mut orb = Orb::new();
    orb.start();
    let before = orb.run(&["list"]);
    assert_eq!(before[0]["execution_host"], "devbox");
    assert_eq!(before[0]["thread_id"], "default");
    assert_eq!(orb.run(&["hosts"])[0]["threads"], before);
    assert_eq!(
        orb.run(&["--thread", "devbox/default", "status"])["summary"],
        before[0]
    );
    assert_eq!(
        get(&orb, "/api/v2/threads").await.status(),
        StatusCode::NOT_FOUND
    );
    for path in [THREADS, "/api/v1/threads?host=devbox"] {
        let reply = operator(&orb, Method::POST, path)
            .json(&json!({"session":"devbox/default","name":"Secret","text":"private"}))
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
    assert_eq!(orb.run(&["list"]), before);
}

async fn list(orb: &Orb) -> Value {
    response(get(orb, THREADS).await, StatusCode::OK).await
}

#[tokio::test]
async fn active_list_excludes_archived_threads_and_sessions() {
    let mut orb = Orb::new();
    orb.start();
    assert_eq!(
        list(&orb).await,
        json!({"version":1,"data":{"threads":[{
            "thread":"devbox/default","session":"devbox/default","thread_name":"default",
            "status":"parked","provider":null,"pending_request":null,"online":true
        }]}})
    );
    orb.run(&["archive-thread"]);
    assert_eq!(list(&orb).await["data"]["threads"], json!([]));
    orb.run(&["restore-thread"]);
    assert_eq!(
        list(&orb).await["data"]["threads"][0]["thread"],
        "devbox/default"
    );
    orb.run(&["archive-session", "devbox/default"]);
    assert_eq!(list(&orb).await["data"]["threads"], json!([]));
}

#[tokio::test]
async fn private_title_stays_hidden_across_submission_until_explicit_rename() -> Result<()> {
    let mut orb = Orb::new();
    orb.start();
    // The automatic title can still contain the original first line after an edit.
    let draft: Value = operator(&orb, Method::POST, "/threads")
        .json(&json!({
            "session":"devbox/default","name":"PRIVATE_TITLE","text":"PRIVATE_EDIT\nPRIVATE_BODY"
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let id = draft["thread_id"].as_str().unwrap();
    let thread = format!("devbox/{id}");
    let status = orb.run(&["--thread", &thread, "status"]);
    assert_eq!(status["summary"]["thread_name"], "PRIVATE_TITLE");
    assert_eq!(status["draft"], "PRIVATE_EDIT\nPRIVATE_BODY");
    let neutral = format!("Thread {}", &id[..8]);
    let row = |data: &Value| {
        assert!(!data.to_string().contains("PRIVATE_"));
        data["data"]["threads"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["thread"] == thread)
            .unwrap()
            .clone()
    };
    assert_eq!(row(&list(&orb).await)["thread_name"], neutral);
    orb.run(&["--thread", &thread, "send"]);
    assert!(orb.run(&["--thread", &thread, "status"])["draft"].is_null());
    let caps = response(get(&orb, CAPS).await, StatusCode::OK).await;
    let pending = timeout(Duration::from_secs(5), async {
        loop {
            let data = list(&orb).await;
            if waiting(&caps, &data).unwrap() == [thread.as_str()] {
                break row(&data);
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await?;
    assert_eq!(
        pending,
        json!({"thread":thread, "session":"devbox/default", "thread_name":neutral,
        "status":"waiting_for_you","provider":"Scripted","pending_request":"approval","online":true})
    );
    orb.run(&["--thread", &thread, "rename-thread", "Publishable"]);
    assert_eq!(row(&list(&orb).await)["thread_name"], "Publishable");
    Ok(())
}

#[tokio::test]
async fn reported_questions_expose_only_the_kind() {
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
    orb.run(&["say", "Ask for input"]);
    timeout(Duration::from_secs(5), async {
        loop {
            let data = list(&orb).await;
            let row = &data["data"]["threads"][0];
            if row["pending_request"] == "question" {
                assert_eq!(row["status"], "waiting_for_you");
                assert!(!data.to_string().contains("Which suite?"));
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn binding_selectors_fail_closed_without_changing_the_default_thread() {
    let mut orb = Orb::new();
    orb.start();
    let key = "a".repeat(64);
    let target = "devbox/default";
    let pin = format!("{target}@{key}");
    for (path, body, status) in [
        (
            "bindings/set",
            json!({"thread":target,"project":"/PRIVATE/path"}),
            400,
        ),
        ("bindings/resolve", json!({}), 400),
        (
            "bindings/resolve",
            json!({"thread":target,"project":key}),
            400,
        ),
        ("bindings/resolve", json!({"binding":null}), 400),
        ("bindings/resolve", json!({"project":key}), 404),
        ("bindings/resolve", json!({"binding":pin}), 409),
        (
            "compose",
            json!({"thread":target,"text":"PRIVATE","project":key}),
            400,
        ),
        (
            "compose",
            json!({"thread":target,"text":"PRIVATE","binding":null}),
            400,
        ),
        (
            "submit",
            json!({"thread":target,"text":"PRIVATE","binding":pin}),
            409,
        ),
    ] {
        let reply = operator(&orb, Method::POST, &format!("/api/v1/{path}"))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), status, "{path} {body}");
        assert!(!reply.text().await.unwrap().contains("PRIVATE"));
    }
    assert!(orb.run(&["status"])["draft"].is_null());
    assert!(!orb.dir.join("launches").exists());
}
