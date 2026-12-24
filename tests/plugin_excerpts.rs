//! Excerpt reads use the operator's addressed route and never the offline cache.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::{sleep, timeout};

#[tokio::test]
async fn remote_excerpts_require_a_live_matching_thread_and_exclude_private_data() {
    let (laptop, _build, mut dev) = hosts::chain();
    let cfg = hosts::config(&laptop);
    let endpoint = format!("http://{}/plugin-excerpts", cfg["listen"].as_str().unwrap());
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let get = async |thread: &str, session: &str| {
        client
            .get(&endpoint)
            .bearer_auth(cfg["control_token"].as_str().unwrap())
            .query(&[("thread", thread), ("session", session)])
            .send()
            .await
            .unwrap()
    };
    let key = "devbox/main";
    let unauthorized = client
        .get(&endpoint)
        .query(&[("thread", key)])
        .send()
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), reqwest::StatusCode::UNAUTHORIZED);
    assert!(!get(key, "laptop/main").await.status().is_success());
    let read = async |thread: &str| {
        get(thread, key)
            .await
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()
    };

    let draft = dev.run(&[
        "park",
        "private body",
        "--name",
        "private title",
        "--session",
        key,
    ]);
    let id = draft["thread_id"].as_str().unwrap();
    let parked = format!("devbox/{id}");
    assert_eq!(
        read(&parked).await,
        json!({
            "execution_host":"devbox", "thread_id":id, "session_host":"devbox", "session_id":"main"
        })
    );
    dev.run(&["--thread", &parked, "archive-thread"]);
    assert!(!get(&parked, key).await.status().is_success());

    dev.run(&["say", "Message snapshots"]);
    let data = timeout(Duration::from_secs(5), async {
        loop {
            let response = read(key).await;
            if response["last_agent_message"].is_string() {
                break response;
            }
            sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        data,
        json!({
            "execution_host":"devbox", "thread_id":"main", "session_host":"devbox", "session_id":"main",
            "last_user_message":"Message snapshots",
            "last_agent_message":"First reply ✓.  Draft reply.  Final reply.  One more."
        })
    );
    dev.stop();
    assert!(!get(key, key).await.status().is_success());
}
