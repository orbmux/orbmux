//! Exercise the local grant manager and a client that knows only its own token.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, time::Duration};

const CAPS: &str = "/api/v1/capabilities";
const THREADS: &str = "/api/v1/threads";

fn token(grant: &Value) -> &str {
    grant["token"].as_str().unwrap()
}

fn grant(orb: &Orb, name: &str) -> Value {
    orb.run(&["integration", "grant", name, "--scope", "orb"])
}

fn rejected(orb: &Orb, args: &[&str]) -> String {
    let output = orb
        .command()
        .arg("integration")
        .args(args)
        .output()
        .unwrap();
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "{args:?}"
    );
    String::from_utf8(output.stderr).unwrap()
}

fn http() -> Client {
    Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

fn url(orb: &Orb, path: &str) -> String {
    format!(
        "http://{}{path}",
        hosts::config(orb)["listen"].as_str().unwrap()
    )
}

async fn read(
    client: &Client,
    orb: &Orb,
    path: &str,
    credential: &str,
    expected: StatusCode,
) -> Value {
    let reply = client
        .get(url(orb, path))
        .bearer_auth(credential)
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), expected);
    let data: Value = reply.json().await.unwrap();
    assert!(!data.to_string().contains(credential));
    assert_eq!(data["version"], 1);
    assert_eq!(data.get("data").is_some(), expected.is_success());
    data
}

#[tokio::test]
async fn revocation_survives_restart_and_name_reuse_without_affecting_other_clients() {
    let mut orb = Orb::new();
    assert_eq!(orb.run(&["integration", "list"]), json!([]));
    let first = grant(&orb, "notify");
    let metadata = json!({"name":"notify","scope":"orb","preset":"observer",
        "operations":["capabilities.read","threads.list","events.subscribe"]});
    let mut once = first.clone();
    once.as_object_mut().unwrap().remove("token");
    assert_eq!(once, metadata);
    assert_eq!(orb.run(&["integration", "list"]), json!([metadata]));
    let registry = orb.dir.join("integrations.json");
    assert_eq!(
        fs::metadata(&registry).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let saved = fs::read_to_string(&registry).unwrap();
    assert!(!saved.contains(token(&first)));
    let error = rejected(&orb, &["grant", "notify", "--scope", "host:other"]);
    assert!(!error.contains(token(&first)));
    assert_eq!(saved, fs::read_to_string(registry).unwrap());
    orb.start();
    let second = grant(&orb, "watch");
    let client = http();
    for path in [CAPS, THREADS] {
        read(&client, &orb, path, token(&first), StatusCode::OK).await;
    }
    orb.run(&["integration", "revoke", "notify"]);
    for path in [CAPS, THREADS] {
        let denied = read(&client, &orb, path, token(&first), StatusCode::UNAUTHORIZED).await;
        assert_eq!(denied["error"]["code"], "unauthorized");
        read(&client, &orb, path, token(&second), StatusCode::OK).await;
    }
    // Drop pooled connections before the test harness kills the daemon.
    drop(client);
    orb.stop();
    let replacement = grant(&orb, "notify");
    assert_ne!(token(&first), token(&replacement));
    orb.start();
    let client = http();
    read(
        &client,
        &orb,
        THREADS,
        token(&first),
        StatusCode::UNAUTHORIZED,
    )
    .await;
    read(&client, &orb, THREADS, token(&replacement), StatusCode::OK).await;
    read(&client, &orb, THREADS, token(&second), StatusCode::OK).await;
}

#[tokio::test]
async fn revocation_remains_available_when_the_agent_checkout_moves() {
    let mut orb = Orb::new();
    orb.start();
    let grant = grant(&orb, "notify");
    let client = http();
    read(&client, &orb, THREADS, token(&grant), StatusCode::OK).await;
    fs::rename(orb.dir.join("work"), orb.dir.join("moved")).unwrap();
    orb.run(&["integration", "revoke", "notify"]);
    read(
        &client,
        &orb,
        THREADS,
        token(&grant),
        StatusCode::UNAUTHORIZED,
    )
    .await;
}

#[tokio::test]
async fn discovery_and_access_follow_the_explicit_operation_set() {
    let mut orb = Orb::new();
    orb.start();
    let client = http();
    for preset in ["observer", "reader", "editor", "orchestrator", "custom"] {
        let mut args = vec![
            "integration",
            "grant",
            preset,
            "--scope",
            "orb",
            "--preset",
            preset,
        ];
        if preset == "custom" {
            args.extend(["--allow", "threads.list"]);
        }
        let grant = orb.run(&args);
        let caps = read(&client, &orb, CAPS, token(&grant), StatusCode::OK).await;
        let mut operations = vec!["capabilities.read", "threads.list"];
        match preset {
            "observer" => operations.push("events.subscribe"),
            "reader" => operations.extend(["conversations.read", "events.subscribe"]),
            "editor" => operations.extend(["prompts.compose", "prompts.submit"]),
            _ => {}
        }
        let mut expected = json!({"operations":operations});
        if preset == "editor" {
            expected["prompt_operation_ids"] = json!(true);
        }
        assert_eq!(caps["data"], expected);
        assert_eq!(caps["data"]["operations"], grant["operations"]);
    }
    let events = orb.run(&[
        "integration",
        "grant",
        "events",
        "--scope",
        "orb",
        "--preset",
        "custom",
        "--allow",
        "events.subscribe",
    ]);
    assert_eq!(
        events["operations"],
        json!(["capabilities.read", "events.subscribe"])
    );
    read(
        &client,
        &orb,
        THREADS,
        token(&events),
        StatusCode::FORBIDDEN,
    )
    .await;
    let discovery = orb.run(&[
        "integration",
        "grant",
        "discover",
        "--scope",
        "orb",
        "--preset",
        "custom",
        "--allow",
        "capabilities.read",
    ]);
    let caps = read(&client, &orb, CAPS, token(&discovery), StatusCode::OK).await;
    assert_eq!(caps["data"], json!({"operations":["capabilities.read"]}));
    let error = read(
        &client,
        &orb,
        THREADS,
        token(&discovery),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(error["error"]["code"], "forbidden");
}

#[tokio::test]
async fn pre_subscription_observer_keeps_its_original_permissions() {
    let mut orb = Orb::new();
    let observer = grant(&orb, "old");
    let path = orb.dir.join("integrations.json");
    let mut entries: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let original = json!(["capabilities.read", "threads.list"]);
    entries[0]["access"]["operations"] = original.clone();
    fs::write(&path, entries.to_string()).unwrap();
    orb.start();
    let client = http();
    let caps = read(&client, &orb, CAPS, token(&observer), StatusCode::OK).await;
    assert_eq!(caps["data"]["operations"], original);
    read(
        &client,
        &orb,
        "/api/v1/events?mode=live",
        token(&observer),
        StatusCode::FORBIDDEN,
    )
    .await;
}

#[tokio::test]
async fn integration_tokens_cannot_read_private_routes_or_act_as_an_operator() {
    let mut orb = Orb::new();
    orb.start();
    let grant = grant(&orb, "notifier");
    let client = http();
    orb.run(&[
        "park",
        "PRIVATE_DRAFT",
        "--session",
        "devbox/default",
        "--name",
        "Public",
    ]);
    let auth = token(&grant);
    for path in [
        "/status",
        "/threads",
        "/hosts",
        "/sessions",
        "/plugin-excerpts?thread=devbox/default",
        "/plugins/review/v1/results",
    ] {
        let reply = client
            .get(url(&orb, path))
            .bearer_auth(auth)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::UNAUTHORIZED, "{path}");
        assert!(!reply.text().await.unwrap().contains("PRIVATE_DRAFT"));
    }
    for (path, body) in [
        ("/control", json!({"action":"say","text":"UNAUTHORIZED"})),
        (
            "/control/respond",
            json!({"turn_id":"test","id":7,"action":"approve"}),
        ),
    ] {
        let reply = client
            .post(url(&orb, path))
            .bearer_auth(auth)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::UNAUTHORIZED);
    }
    let private = read(&client, &orb, THREADS, auth, StatusCode::OK).await;
    assert!(!private.to_string().contains("PRIVATE_DRAFT"));
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
    let other = &mut Orb::new();
    other.start();
    read(&client, other, THREADS, auth, StatusCode::UNAUTHORIZED).await;
}

#[test]
fn invalid_scopes_and_unavailable_operations_never_issue_credentials() {
    let orb = Orb::new();
    for target in [
        "",
        "all",
        "thread:devbox",
        "session:a/b/c",
        "host:devbox/main",
        "workspace:",
        "workspace:Unknown",
        "orb:*",
    ] {
        rejected(&orb, &["grant", "bad", "--scope", target]);
    }
    for extra in [
        &["--preset", "unknown"][..],
        &["--allow", "threads.list"],
        &["--preset", "custom"],
        &["--preset", "custom", "--allow", "approvals.decide"],
        &["--preset", "custom", "--allow", "events.publish"],
    ] {
        let mut args = vec!["grant", "bad", "--scope", "orb"];
        args.extend_from_slice(extra);
        rejected(&orb, &args);
    }
    rejected(&orb, &["grant", "bad"]);
    rejected(&orb, &["grant", "../bad", "--scope", "orb"]);
    rejected(&orb, &["revoke", "unknown"]);
    assert_eq!(orb.run(&["integration", "list"]), json!([]));
}

#[test]
fn integration_tokens_are_never_valid_configured_credentials() {
    let orb = Orb::new();
    let grant = grant(&orb, "testing");
    for key in ["control_token", "reviewers", "peer"] {
        let mut cfg = hosts::config(&orb);
        let original = cfg.clone();
        match key {
            "control_token" => cfg[key] = grant["token"].clone(),
            "reviewers" => cfg[key] = json!({"test":token(&grant)}),
            _ => cfg[key]["token"] = grant["token"].clone(),
        }
        hosts::save(&orb, cfg);
        let error = rejected(&orb, &["list"]);
        assert!(!error.contains(token(&grant)));
        hosts::save(&orb, original);
    }
}

#[tokio::test]
async fn unreadable_grants_fail_closed_without_locking_out_the_operator() {
    let mut orb = Orb::new();
    orb.start();
    let client = http();
    let current = grant(&orb, "one");
    let registry = orb.dir.join("integrations.json");
    let broken = r#"{"PRIVATE_DIAGNOSTIC":true}"#;
    fs::write(&registry, broken).unwrap();
    let body = read(
        &client,
        &orb,
        THREADS,
        token(&current),
        StatusCode::INTERNAL_SERVER_ERROR,
    )
    .await;
    assert_eq!(body["error"]["code"], "internal_error");
    assert!(!body.to_string().contains("PRIVATE"));
    assert_eq!(orb.run(&["list"])[0]["thread_id"], "default");
    let cfg = hosts::config(&orb);
    read(
        &client,
        &orb,
        THREADS,
        cfg["control_token"].as_str().unwrap(),
        StatusCode::OK,
    )
    .await;
    rejected(&orb, &["grant", "replacement", "--scope", "orb"]);
    assert_eq!(fs::read_to_string(registry).unwrap(), broken);
}

#[test]
fn simultaneous_issuance_preserves_all_grants() {
    let orb = Orb::new();
    std::thread::scope(|s| {
        for name in ["one", "two", "three", "four"] {
            s.spawn(|| grant(&orb, name));
        }
    });
    let issued = orb.run(&["integration", "list"]);
    assert_eq!(issued.as_array().unwrap().len(), 4);
}
