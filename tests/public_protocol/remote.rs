use super::{THREADS, common::Orb, get, hosts, list, operator, response};
use axum::{
    Json, Router,
    http::{Method, StatusCode},
    routing,
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::watch};

async fn rows(root: &Orb) -> Vec<Value> {
    list(root).await["data"]["threads"]
        .as_array()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn two_hop_threads_keep_their_address_and_follow_the_session_owner() {
    let (laptop, mut build, dev) = hosts::chain();
    build.run(&["create-session", "buildbox/feature", "Feature"]);
    let id = "fedcba98-0000-4000-8000-000000000001";
    for (orb, title) in [(&laptop, "Root"), (&dev, "Leaf")] {
        operator(orb, Method::POST, "/threads")
            .query(&[("empty_thread_id", id), ("public_name", "true")])
            .json(&json!({"session":"buildbox/feature","text":"","name":title}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap();
    }

    // Explicit operator discovery gives us a completed poll before each public read.
    laptop.run(&["hosts"]);
    let live = rows(&laptop).await;
    let addresses: Vec<_> = live.iter().map(|r| r["thread"].as_str().unwrap()).collect();
    let remote = format!("devbox/{id}");
    let local = format!("laptop/{id}");
    assert_eq!(
        addresses,
        [
            "buildbox/main",
            &remote,
            "devbox/main",
            &local,
            "laptop/main"
        ]
    );
    assert_eq!(live[1]["session"], "buildbox/feature");
    assert_eq!(live[3]["session"], "buildbox/feature");
    assert_eq!(live[1]["thread_name"], "Leaf");
    assert_eq!(live[3]["thread_name"], "Root");
    assert!(live.iter().all(|r| r["online"] == true));

    build.stop();
    laptop.run(&["hosts"]);
    let mut offline = live.clone();
    for row in &mut offline[..3] {
        row["online"] = json!(false);
    }
    assert_eq!(rows(&laptop).await, offline);
    build.start();
    laptop.run(&["hosts"]);
    assert_eq!(rows(&laptop).await, live);

    build.run(&["archive-session", "buildbox/feature"]);
    laptop.run(&["hosts"]);
    let active = rows(&laptop).await;
    assert_eq!(active.len(), 3);
    assert!(active.iter().all(|r| r["session"] != "buildbox/feature"));
}

#[tokio::test]
async fn only_the_publishing_panel_can_verify_a_name_and_failed_polls_keep_safe_rows() {
    // Use a controlled relay to send stale name evidence and invalid discovery replies.
    let row = |id: &str| {
        json!({
            "execution_host":"devbox", "thread_id":id, "thread_name":"PRIVATE_TITLE",
            "session_host":"relay", "session_id":"feature", "session_name":"Feature", "status":"parked"
        })
    };
    let branch = json!([
        {"host":"relay", "parent":"laptop", "online":true, "threads":[],
         "public_thread_names":{"devbox/main":"PRIVATE_TITLE"}},
        {"host":"devbox", "parent":"relay", "online":true, "threads":[row("stale"), row("main")],
         "public_thread_names":{"devbox/stale":"PRIVATE_OLD"}}
    ]);
    let (reply, current) = watch::channel((StatusCode::OK, Json(branch.clone())));
    let app = Router::new().route(
        "/hosts",
        routing::get(move || async move { current.borrow().clone() }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut root = hosts::orb("laptop", &[]);
    let mut cfg = hosts::config(&root);
    cfg["children"] = json!([{
        "host":"relay", "address":listener.local_addr().unwrap(), "token":"test-relay-credential"
    }]);
    hosts::save(&root, cfg);
    let server = tokio::spawn(axum::serve(listener, app).into_future());
    root.start();
    get(&root, "/hosts").await.error_for_status().unwrap();
    let live = rows(&root).await;
    assert_eq!(live.len(), 3);
    assert_eq!(live[0]["thread_name"], "Thread main");
    assert_eq!(live[1]["thread_name"], "Thread stale");
    assert!(!json!(live).to_string().contains("PRIVATE"));
    let mut offline = live.clone();
    for row in &mut offline[..2] {
        assert_eq!(row["online"], true);
        row["online"] = json!(false);
    }
    for (status, body) in [
        (
            StatusCode::OK,
            json!([{"host":"wrong", "online":true, "threads":[]}]),
        ),
        (StatusCode::CONFLICT, json!({"error":"PRIVATE_CONFLICT"})),
    ] {
        reply.send((status, Json(body))).unwrap();
        get(&root, "/hosts").await.error_for_status().unwrap();
        assert_eq!(rows(&root).await, offline);
        reply.send((StatusCode::OK, Json(branch.clone()))).unwrap();
        get(&root, "/hosts").await.error_for_status().unwrap();
        assert_eq!(rows(&root).await, live);
    }
    server.abort();
}

#[tokio::test]
async fn conflicting_execution_hosts_in_the_local_snapshot_fail_the_whole_list() {
    let mut root = hosts::orb("laptop", &[]);
    let mut relay = hosts::orb("relay", &["laptop"]);
    let mut leaf = hosts::orb("PRIVATE_HOST", &["laptop", "relay"]);
    let mut direct = hosts::orb("PRIVATE_HOST", &["laptop"]);
    hosts::link(&relay, &leaf);
    hosts::link(&root, &relay);
    let mut cfg = hosts::config(&root);
    let duplicate = hosts::config(&direct);
    cfg["children"].as_array_mut().unwrap().push(json!({
        "host":"PRIVATE_HOST", "address":duplicate["listen"], "token":duplicate["parent"]["token"]
    }));
    hosts::save(&root, cfg);
    root.start();
    direct.start();
    leaf.start();
    relay.start();
    assert_eq!(get(&root, "/hosts").await.status(), StatusCode::CONFLICT);
    let body = response(get(&root, THREADS).await, StatusCode::CONFLICT).await;
    assert_eq!(body["error"]["code"], "ambiguous_host");
    assert!(!body.to_string().contains("PRIVATE_HOST"));
}
