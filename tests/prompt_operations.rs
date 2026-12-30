//! A repeated prompt reconciles its original receipt, including after a
//! restart or an operator edit. No second action should be observable.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use hosts::config;
use reqwest::Client;
use serde_json::{Value, json};
use std::{fs, time::Duration};
use uuid::Uuid;

const THREAD: &str = "devbox/default";
const TEXT: &str = "Run both suites";

async fn post(orb: &Orb, token: &str, action: &str, body: &Value, status: u16) -> Value {
    let url = format!(
        "http://{}/api/v1/{action}",
        config(orb)["listen"].as_str().unwrap()
    );
    let reply = Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(url)
        .bearer_auth(token)
        .json(body)
        .send()
        .await
        .unwrap();
    let result = reply.status().as_u16();
    let value = reply.json::<Value>().await.unwrap();
    assert_eq!(result, status, "{value}");
    assert!(!value.to_string().contains("PRIVATE"));
    if result != 200 {
        assert!(value.get("data").is_none());
    }
    value
}

async fn finished(orb: &Orb) {
    tokio::time::timeout(Duration::from_secs(8), async {
        while orb.run(&["threads", "list"])["data"]["threads"][0]["status"] != "turn_finished" {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn concurrent_submit_and_replay_after_restart_preserve_one_turn() {
    let mut orb = Orb::new();
    orb.start();
    let cfg = config(&orb);
    let token = cfg["control_token"].as_str().unwrap();
    let id = Uuid::new_v4();
    let body = json!({"thread":THREAD,"text":TEXT,"operation_id":id});
    let submissions = (0..8).map(|_| post(&orb, token, "submit", &body, 200));
    let expected = json!({"version":1,"data":{"thread":THREAD,"state":"queued","operation_id":id}});
    for receipt in futures_util::future::join_all(submissions).await {
        assert_eq!(receipt, expected);
    }
    finished(&orb).await;
    orb.stop();
    orb.start();
    let before = fs::read(orb.dir.join("state.json")).unwrap();
    assert_eq!(post(&orb, token, "submit", &body, 200).await, expected);
    assert_eq!(fs::read(orb.dir.join("state.json")).unwrap(), before);
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
    assert_eq!(
        fs::read_to_string(orb.dir.join("launches"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    assert!(
        !orb.run(&["conversation"])
            .to_string()
            .contains(&id.to_string())
    );
    assert!(
        !orb.run(&["threads", "list"])
            .to_string()
            .contains(&id.to_string())
    );
}

#[tokio::test]
async fn replay_never_restores_a_consumed_draft_or_bypasses_current_access() {
    let mut orb = Orb::new();
    let editor = orb.run(&[
        "integration",
        "grant",
        "editor",
        "--scope",
        "orb",
        "--preset",
        "editor",
    ]);
    let token = editor["token"].as_str().unwrap();
    let id = Uuid::new_v4();
    let body = json!({"thread":THREAD,"operation_id":id,"text":TEXT});
    orb.start();
    assert_eq!(
        orb.run(&["capabilities"])["data"]["prompt_operation_ids"],
        true
    );
    let saved = post(&orb, token, "compose", &body, 200).await;
    assert_eq!(
        saved,
        json!({"version":1,"data":{"thread":THREAD,"state":"draft","operation_id":id}})
    );
    orb.run(&["send"]);
    finished(&orb).await;
    assert_eq!(post(&orb, token, "compose", &body, 200).await, saved);
    assert!(orb.run(&["status"])["draft"].is_null());
    let parked = orb.run(&["park", "PRIVATE", "--session", THREAD, "--name", "New"]);
    let other = format!("devbox/{}", parked["thread_id"].as_str().unwrap());
    for (action, thread, text) in [
        ("submit", THREAD, TEXT),
        ("compose", THREAD, "PRIVATE changed"),
        ("compose", other.as_str(), TEXT),
    ] {
        let changed = json!({"thread":thread,"text":text,"operation_id":id});
        assert_eq!(
            post(&orb, token, action, &changed, 409).await["error"]["code"],
            "operation_conflict"
        );
    }
    orb.run(&["archive-thread"]);
    post(&orb, token, "compose", &body, 404).await;
    orb.run(&["restore-thread"]);
    orb.run(&["integration", "revoke", "editor"]);
    post(&orb, token, "compose", &body, 401).await;
    assert!(orb.run(&["status"])["draft"].is_null());
}

#[tokio::test]
async fn invalid_identifiers_do_not_downgrade_to_unkeyed_prompts() {
    let mut orb = Orb::new();
    orb.start();
    let cfg = config(&orb);
    let token = cfg["control_token"].as_str().unwrap();
    for invalid in [
        json!(null),
        json!("PRIVATE"),
        json!(Uuid::nil()),
        json!(42),
        json!([1]),
    ] {
        let body = json!({"thread":THREAD,"operation_id":invalid,"text":"PRIVATE"});
        assert_eq!(
            post(&orb, token, "compose", &body, 400).await["error"]["code"],
            "invalid_request"
        );
    }
    assert!(orb.run(&["status"])["draft"].is_null());
}
