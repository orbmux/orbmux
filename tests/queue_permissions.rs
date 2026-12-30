mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use hosts::{config, save};
use serde_json::{Value, json};
use uuid::Uuid;

#[tokio::test]
async fn queue_rights_require_mesh_and_an_explicit_operation() {
    let mut orb = Orb::new();
    orb.start();
    let capabilities = || orb.run(&["capabilities"]);
    assert!(
        !capabilities()["data"]["operations"]
            .to_string()
            .contains("queue.manage")
    );
    orb.stop();
    let mut cfg = config(&orb);
    cfg["mesh"] = json!({"id":Uuid::new_v4()});
    save(&orb, cfg.clone());
    orb.start();
    assert!(
        orb.run(&["capabilities"])["data"]["operations"]
            .to_string()
            .contains("queue.manage")
    );
    let url = format!("http://{}/api/v1/queue", cfg["listen"].as_str().unwrap());
    let editor = orb.run(&[
        "integration",
        "grant",
        "editor",
        "--scope",
        "orb",
        "--preset",
        "editor",
    ]);
    assert!(!editor["operations"].to_string().contains("queue.manage"));
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let denied = client
        .get(&url)
        .bearer_auth(editor["token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 403);
    let viewer = orb.run(&[
        "integration",
        "grant",
        "viewer",
        "--scope",
        "orb",
        "--preset",
        "custom",
        "--allow",
        "queue.manage",
    ]);
    let token = viewer["token"].as_str().unwrap();
    let listed = client.get(&url).bearer_auth(token).send().await.unwrap();
    assert_eq!(listed.status(), 200);
    assert_eq!(
        listed.json::<Value>().await.unwrap()["data"]["items"],
        json!([])
    );
    let attempt = client
        .post(url)
        .bearer_auth(token)
        .json(&json!({"thread":"elsewhere/main","text":"PRIVATE","operation_id":Uuid::new_v4()}))
        .send()
        .await
        .unwrap();
    assert_eq!(attempt.status(), 403);
    assert!(!attempt.text().await.unwrap().contains("PRIVATE"));
}

#[tokio::test]
async fn local_unknown_malformed_and_approval_requests_never_enter_the_queue() {
    let mut orb = Orb::new();
    let mut cfg = config(&orb);
    cfg["mesh"] = json!({"id":Uuid::new_v4()});
    save(&orb, cfg.clone());
    orb.start();
    let url = format!("http://{}/api/v1/queue", cfg["listen"].as_str().unwrap());
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let token = cfg["control_token"].as_str().unwrap();
    let request = json!({"operation_id":Uuid::new_v4(),"thread":"dev/main","text":"PRIVATE"});
    for (field, invalid, status) in [
        ("thread", cfg["thread"].clone(), 404),
        ("thread", json!("unknown/main"), 404),
        ("thread", json!("invalid"), 400),
        ("ttl_seconds", json!(0), 400),
        ("ttl_seconds", json!(2592001), 400),
        ("ttl_seconds", json!(1.5), 400),
        ("operation_id", json!(Uuid::nil()), 400),
        ("operation_id", Value::Null, 400),
        ("approval", json!(true), 400),
        ("text", json!(" "), 400),
        ("text", json!("x".repeat(16385)), 400),
    ] {
        let mut body = request.clone();
        body[field] = invalid;
        let reply = client
            .post(&url)
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), status, "{field}");
        assert!(!reply.text().await.unwrap().contains("PRIVATE"));
    }
    assert_eq!(orb.run(&["queue", "list"])["data"]["items"], json!([]));
}
