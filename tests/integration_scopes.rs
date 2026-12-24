//! A grant is enforced at the issuing orb, including for cached descendants.
mod common;
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use std::{fs, time::Duration};

fn grant(orb: &Orb, name: &str, scope: &str) -> String {
    orb.run(&["integration", "grant", name, "--scope", scope])["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn http() -> Client {
    Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

async fn list(orb: &Orb, token: &str, status: StatusCode) -> Value {
    let cfg = hosts::config(orb);
    let url = format!("http://{}/api/v1/threads", cfg["listen"].as_str().unwrap());
    let response = http().get(url).bearer_auth(token).send().await.unwrap();
    assert_eq!(response.status(), status);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["version"], 1);
    assert!(!body.to_string().contains("PRIVATE"));
    body
}

async fn visible(orb: &Orb, token: &str, expected: &[&str]) -> Vec<Value> {
    let body = list(orb, token, StatusCode::OK).await;
    let rows = body["data"]["threads"].as_array().unwrap();
    let keys: Vec<_> = rows.iter().map(|r| r["thread"].as_str().unwrap()).collect();
    assert_eq!(keys, expected);
    rows.clone()
}

#[tokio::test]
async fn execution_and_session_scopes_use_independent_full_addresses() -> anyhow::Result<()> {
    let (root, build, dev) = hosts::chain();
    // All three hosts have a "main" thread and session. A second devbox
    // thread belongs to buildbox/main and has a private automatic title.
    let cfg = hosts::config(&dev);
    let draft: Value = http()
        .post(format!(
            "http://{}/threads",
            cfg["listen"].as_str().unwrap()
        ))
        .bearer_auth(cfg["control_token"].as_str().unwrap())
        .json(&json!({"session":"buildbox/main", "name":"PRIVATE_TITLE", "text":"PRIVATE_BODY"}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let id = draft["thread_id"].as_str().unwrap();
    let member = format!("devbox/{id}");
    root.run(&["hosts"]);

    let thread = grant(&root, "one", "thread:devbox/main");
    let session = grant(&root, "feature", "session:buildbox/main");
    let host = grant(&root, "executor", "host:devbox");
    let orb = grant(&root, "all", "orb");
    visible(&root, &thread, &["devbox/main"]).await;
    let rows = visible(&root, &session, &["buildbox/main", &member]).await;
    assert_eq!(rows[1]["session"], "buildbox/main");
    assert_eq!(rows[1]["thread_name"], format!("Thread {}", &id[..8]));
    visible(&root, &host, &[&member, "devbox/main"]).await;
    visible(
        &root,
        &orb,
        &["buildbox/main", &member, "devbox/main", "laptop/main"],
    )
    .await;

    build.run(&["archive-session", "buildbox/main"]);
    dev.run(&["archive-thread"]);
    root.run(&["hosts"]);
    visible(&root, &orb, &["laptop/main"]).await;
    visible(&root, &thread, &[]).await;
    visible(&root, &session, &[]).await;
    Ok(())
}

#[tokio::test]
async fn workspace_grants_follow_local_membership_even_offline() -> anyhow::Result<()> {
    let (root, mut build, dev) = hosts::chain();
    let draft = dev.run(&[
        "park",
        "PRIVATE_BODY",
        "--session",
        "buildbox/main",
        "--name",
        "Callback",
    ]);
    let member = format!("devbox/{}", draft["thread_id"].as_str().unwrap());
    root.run(&["hosts"]);
    let path = root.dir.join("workspaces.json");
    fs::write(
        &path,
        r#"{"Release team":["buildbox/main"],"Other":["devbox/main"]}"#,
    )?;
    fs::write(
        dev.dir.join("workspaces.json"),
        r#"{"Release team":["devbox/main"]}"#,
    )?;
    let token = grant(&root, "notify", "workspace:Release team");
    let allowed = ["buildbox/main", member.as_str()];
    let live = visible(&root, &token, &allowed).await;
    assert!(live.iter().all(|row| row["online"] == true));
    assert_eq!(live[1]["status"], "parked");

    build.stop();
    root.run(&["hosts"]);
    let offline = visible(&root, &token, &allowed).await;
    assert!(offline.iter().all(|row| row["online"] == false));
    fs::write(&path, r#"{"Release team":["devbox/main","laptop/main"]}"#)?;
    let changed = visible(&root, &token, &["devbox/main", "laptop/main"]).await;
    assert_eq!(changed[0]["online"], false);
    assert_eq!(changed[1]["online"], true);
    fs::write(&path, r#"{"Other":["devbox/main"]}"#)?;
    visible(&root, &token, &[]).await;
    Ok(())
}

#[tokio::test]
async fn invalid_or_ambiguous_membership_returns_no_data() -> anyhow::Result<()> {
    let mut orb = Orb::new();
    orb.start();
    let path = orb.dir.join("workspaces.json");
    fs::write(&path, r#"{"A":["devbox/default"]}"#)?;
    let token = grant(&orb, "notify", "workspace:A");
    visible(&orb, &token, &["devbox/default"]).await;
    for bad in [
        r#"{"A":["devbox/default"],"PRIVATE":["devbox/default"]}"#,
        r#"{"A":[],"A":["devbox/default"]}"#,
        r#"{"A":["devbox/default"],"PRIVATE":"#,
    ] {
        fs::write(&path, bad)?;
        let body = list(&orb, &token, StatusCode::INTERNAL_SERVER_ERROR).await;
        assert_eq!(body["error"]["code"], "internal_error");
        assert!(body.get("data").is_none());
        assert!(!body.to_string().contains("devbox/default"));
    }
    Ok(())
}
