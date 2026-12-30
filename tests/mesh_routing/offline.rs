//! Exercise explicit offline submissions through the public HTTP contract.
//! Only the operator's deliberate review can reveal a pending prompt.
use super::*;
use reqwest::Client;

const PROMPT: &str = "Run both suites";

fn disconnected(policy: Option<Value>) -> (Orb, Orb) {
    let (mut root, mut dev) = (orb("root"), orb("dev"));
    if let Some(policy) = policy {
        let mut cfg = config(&root);
        cfg["offline"] = policy;
        save(&root, cfg);
    }
    connect(&root, &dev, "thread:dev/main", true);
    dev.start();
    root.start();
    wait_for_routes(&root, 1);
    dev.stop();
    let until = Instant::now() + WAIT;
    while root.run(&["routes", "--host", "dev"])["data"]["routes"][0]["online"] != false {
        assert!(Instant::now() < until, "destination still online");
        sleep(Duration::from_millis(40));
    }
    (root, dev)
}

fn operator(root: &Orb) -> String {
    config(root)["control_token"].as_str().unwrap().to_owned()
}

fn sender(root: &Orb, name: &str) -> String {
    root.run(&[
        "integration",
        "grant",
        name,
        "--scope",
        "thread:dev/main",
        "--preset",
        "custom",
        "--allow",
        "queue.manage",
        "--allow",
        "prompts.submit",
    ])["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn task(id: Uuid) -> Value {
    json!({"operation_id":id,"thread":TARGET,"text":PROMPT})
}

async fn queue(root: &Orb, token: &str, action: &str, body: Value, expected: u16) -> Value {
    let client = Client::builder().no_proxy().timeout(WAIT).build().unwrap();
    let base = format!(
        "http://{}/api/v1/queue",
        config(root)["listen"].as_str().unwrap()
    );
    let request = match action {
        "list" => client.get(base),
        "add" => client.post(base).json(&body),
        _ => client.post(format!("{base}/{action}")).json(&body),
    };
    let reply = request.bearer_auth(token).send().await.unwrap();
    let status = reply.status().as_u16();
    if action == "show" && status == 200 {
        assert_eq!(reply.headers()["cache-control"], "no-store");
    }
    let raw = reply.text().await.unwrap();
    assert!(!raw.contains(token) && !raw.contains("orbint_"));
    if action != "show" || expected != 200 {
        assert!(!raw.contains("PRIVATE") && !raw.contains(PROMPT));
    }
    assert_eq!(status, expected, "queue {action}: {raw}");
    let envelope: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(envelope["version"], 1);
    if expected != 200 {
        assert!(envelope.get("data").is_none());
        return envelope["error"]["code"].clone();
    }
    assert!(envelope.get("error").is_none());
    envelope["data"].clone()
}

async fn list(root: &Orb, token: &str) -> Vec<Value> {
    queue(root, token, "list", Value::Null, 200).await["items"]
        .as_array()
        .unwrap()
        .clone()
}

async fn await_state(root: &Orb, id: Uuid, expected: &str) {
    let until = Instant::now() + WAIT;
    let token = operator(root);
    loop {
        let rows = list(root, &token).await;
        if rows
            .iter()
            .any(|r| r["operation_id"] == json!(id) && r["state"] == expected)
        {
            return;
        }
        assert!(
            Instant::now() < until,
            "missing {expected} for {id}: {rows:?}"
        );
        tokio::time::sleep(Duration::from_millis(60)).await;
    }
}

fn one_turn(dev: &Orb) {
    let until = Instant::now() + WAIT;
    while dev.run(&["threads", "list"])["data"]["threads"][0]["status"] != "turn_finished" {
        assert!(Instant::now() < until, "worker never finished");
        sleep(Duration::from_millis(40));
    }
    assert_eq!(dev.run(&["status"])["turns"].as_array().unwrap().len(), 1);
    let launches = fs::read_to_string(dev.dir.join("launches")).unwrap();
    assert_eq!(launches.lines().count(), 1);
    assert_eq!(serde_json::from_str::<Value>(&launches).unwrap()[1], PROMPT);
}

#[tokio::test]
async fn explicit_queue_survives_restart_and_waits_for_review() {
    let (mut root, mut dev) = disconnected(None);
    let admin = operator(&root);
    denied(compose(root.command().arg("submit")), 7);
    assert!(list(&root, &admin).await.is_empty());

    let token = sender(&root, "sender");
    let id = Uuid::new_v4();
    let action = json!({"operation_id":id});
    let row = queue(&root, &token, "add", task(id), 200).await;
    assert_eq!(row["state"], "held");
    assert_eq!(row["policy"], "review");
    assert_eq!(row["operation_id"], json!(id));
    assert_eq!(row["destination_id"], config(&dev)["mesh"]["id"]);
    assert_eq!(row["thread"], TARGET);
    assert_eq!(row["session"], TARGET);
    assert_eq!(
        row["expires_at"].as_u64().unwrap() - row["created_at"].as_u64().unwrap(),
        86400
    );
    assert_eq!(queue(&root, &token, "add", task(id), 200).await, row);
    for (field, changed) in [
        ("text", json!(TEXT)),
        ("thread", json!("dev/other")),
        ("ttl_seconds", json!(42)),
    ] {
        let mut other = task(id);
        other[field] = changed;
        assert_eq!(
            queue(&root, &token, "add", other, 409).await,
            "operation_conflict"
        );
    }

    root.stop();
    root.start();
    assert_eq!(list(&root, &token).await, vec![row.clone()]);
    dev.start();
    wait_for_routes(&root, 1);
    assert_eq!(list(&root, &admin).await, vec![row]);
    assert!(!dev.dir.join("launches").exists());
    assert_eq!(
        queue(&root, &admin, "show", action.clone(), 200).await["text"],
        PROMPT
    );
    let released = queue(&root, &admin, "release", action.clone(), 200).await;
    assert_eq!(released["state"], "delivered");
    assert_eq!(released["operation_id"], json!(id));
    assert_eq!(queue(&root, &admin, "show", action, 200).await, released);
    one_turn(&dev);
    root.stop();
    root.start();
    assert_eq!(list(&root, &token).await, vec![released]);
}

#[tokio::test]
async fn policy_changes_revoke_auto_delivery_without_promoting_held_work() {
    let (mut root, mut dev) = disconnected(Some(json!({"default":"auto"})));
    let token = sender(&root, "sender");
    let id = Uuid::new_v4();
    assert_eq!(
        queue(&root, &token, "add", task(id), 200).await["state"],
        "pending"
    );
    for policy in ["review", "auto"] {
        root.stop();
        let mut cfg = config(&root);
        cfg["offline"]["default"] = json!(policy);
        save(&root, cfg);
        root.start();
        assert_eq!(list(&root, &token).await[0]["state"], "held");
    }
    dev.start();
    wait_for_routes(&root, 1);
    assert_eq!(list(&root, &token).await[0]["state"], "held");
    assert!(!dev.dir.join("launches").exists());
}

#[tokio::test]
async fn queue_rejects_unknown_or_local_addresses_and_out_of_range_lifetimes() {
    let (root, _dev) = disconnected(None);
    let admin = operator(&root);
    for address in ["root/main", "dev/unknown", "unknown/main"] {
        let mut body = task(Uuid::new_v4());
        body["thread"] = json!(address);
        assert_eq!(
            queue(&root, &admin, "add", body, 404).await,
            "queue_unavailable"
        );
    }
    for lifetime in [0, 2592001] {
        let mut body = task(Uuid::new_v4());
        body["ttl_seconds"] = json!(lifetime);
        assert_eq!(
            queue(&root, &admin, "add", body, 400).await,
            "invalid_request"
        );
    }
    assert!(list(&root, &admin).await.is_empty());
}

#[tokio::test]
async fn per_host_override_can_deliver_or_reject_explicit_work() {
    let (mut root, mut dev) =
        disconnected(Some(json!({"default":"reject","hosts":{"dev":"auto"}})));
    let token = sender(&root, "sender");
    let id = Uuid::new_v4();
    let pending = queue(&root, &token, "add", task(id), 200).await;
    assert_eq!(pending["state"], "pending");
    assert_eq!(pending["policy"], "auto");
    root.stop();
    root.start();
    assert_eq!(list(&root, &token).await, vec![pending]);
    dev.start();
    await_state(&root, id, "delivered").await;
    one_turn(&dev);
    let (root, _dev) = disconnected(Some(json!({"default":"auto","hosts":{"dev":"reject"}})));
    let admin = operator(&root);
    assert_eq!(
        queue(&root, &admin, "add", task(Uuid::new_v4()), 403).await,
        "queue_rejected"
    );
    assert!(list(&root, &admin).await.is_empty());
}

#[tokio::test]
async fn cancel_and_expiry_survive_restart_and_prevent_auto_delivery() {
    let (mut root, mut dev) = disconnected(Some(json!({"default":"auto"})));
    let token = sender(&root, "sender");
    let cancel = Uuid::new_v4();
    let expire = Uuid::new_v4();
    let request = json!({"operation_id":cancel});
    queue(&root, &token, "add", task(cancel), 200).await;
    let cancelled = queue(&root, &token, "cancel", request, 200).await;
    assert_eq!(cancelled["state"], "cancelled");
    let mut short = task(expire);
    short["ttl_seconds"] = json!(1);
    let pending = queue(&root, &token, "add", short, 200).await;
    assert_eq!(
        pending["expires_at"].as_u64().unwrap() - pending["created_at"].as_u64().unwrap(),
        1
    );
    root.stop();
    tokio::time::sleep(Duration::from_millis(1150)).await;
    dev.start();
    root.start();
    wait_for_routes(&root, 1);
    await_state(&root, cancel, "cancelled").await;
    await_state(&root, expire, "expired").await;
    for id in [expire, cancel] {
        assert_eq!(
            queue(&root, &token, "release", json!({"operation_id":id}), 409).await,
            "queue_conflict"
        );
    }
    assert!(!dev.dir.join("launches").exists());
    assert!(dev.run(&["status"])["turns"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn queue_is_private_to_the_issuer_and_operator_review_is_explicit() {
    let (root, dev) = disconnected(None);
    let owner = sender(&root, "owner");
    let other = sender(&root, "same-scope");
    let editor = root.run(&[
        "integration",
        "grant",
        "editor",
        "--scope",
        "orb",
        "--preset",
        "editor",
    ]);
    let admin = operator(&root);
    let id = Uuid::new_v4();
    let request = json!({"operation_id":id});
    let body = json!({"operation_id":id,"text":TEXT,"thread":TARGET});
    let held = queue(&root, &owner, "add", body, 200).await;
    assert_eq!(list(&root, &owner).await, vec![held.clone()]);
    assert_eq!(list(&root, &admin).await, vec![held]);
    assert!(list(&root, &other).await.is_empty());
    for action in ["release", "cancel"] {
        assert_eq!(
            queue(&root, &other, action, request.clone(), 404).await,
            "queue_unavailable"
        );
    }
    assert_eq!(
        queue(&root, &owner, "show", request.clone(), 403).await,
        "forbidden"
    );
    assert_eq!(
        queue(&root, &admin, "show", request, 200).await["text"],
        TEXT
    );
    let editor = editor["token"].as_str().unwrap();
    assert_eq!(
        queue(&root, editor, "list", Value::Null, 403).await,
        "forbidden"
    );
    assert_eq!(
        queue(&root, editor, "add", task(Uuid::new_v4()), 403).await,
        "forbidden"
    );
    assert!(
        !root
            .run(&["threads", "list"])
            .to_string()
            .contains("PRIVATE")
    );
    assert!(!dev.dir.join("launches").exists());
}

#[tokio::test]
async fn revocation_and_reissuing_the_same_name_cannot_authorize_pending_work() {
    let (root, mut dev) = disconnected(Some(json!({"default":"auto"})));
    let token = sender(&root, "sender");
    let id = Uuid::new_v4();
    queue(&root, &token, "add", task(id), 200).await;
    root.run(&["integration", "revoke", "sender"]);
    let replacement = sender(&root, "sender");
    dev.start();
    wait_for_routes(&root, 1);
    await_state(&root, id, "blocked").await;
    assert_eq!(
        queue(&root, &token, "list", Value::Null, 401).await,
        "unauthorized"
    );
    assert!(list(&root, &replacement).await.is_empty());
    assert_eq!(
        queue(
            &root,
            &operator(&root),
            "release",
            json!({"operation_id":id}),
            403
        )
        .await,
        "forbidden"
    );
    assert!(!dev.dir.join("launches").exists());
}

#[tokio::test]
async fn replacement_execution_orb_cannot_receive_another_destinations_prompt() {
    let (mut root, original) = disconnected(Some(json!({"default":"auto"})));
    let token = sender(&root, "sender");
    let id = Uuid::new_v4();
    let entry = queue(&root, &token, "add", task(id), 200).await;
    root.stop();
    let mut replacement = orb("dev");
    let mut cfg = config(&root);
    cfg["mesh"]["links"][0] = link(&root, &replacement, "thread:dev/main", true);
    save(&root, cfg);
    replacement.start();
    root.start();
    let now = wait_for_routes(&root, 1);
    assert_ne!(now["id"], entry["destination_id"]);
    await_state(&root, id, "blocked").await;
    assert_eq!(
        list(&root, &token).await[0]["destination_id"],
        config(&original)["mesh"]["id"]
    );
    assert_eq!(
        queue(
            &root,
            &operator(&root),
            "release",
            json!({"operation_id":id}),
            409
        )
        .await,
        "operation_conflict"
    );
    assert!(!replacement.dir.join("launches").exists());
}

// Pause a successful preflight before the origin can claim the send. The
// cancellation must win even though the peer is ready to accept the prompt.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancellation_during_preflight_prevents_the_submission_post() {
    use axum::{
        Json, Router,
        http::{HeaderMap, Method, StatusCode, Uri},
    };
    use tokio::sync::{mpsc, oneshot};

    let (mut root, mut dev) = (orb("root"), orb("dev"));
    connect(&root, &dev, "thread:dev/main", true);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut cfg = config(&root);
    let address = cfg["mesh"]["links"][0]["address"]
        .as_str()
        .unwrap()
        .to_owned();
    cfg["mesh"]["links"][0]["address"] = json!(listener.local_addr().unwrap());
    save(&root, cfg);

    let (pause, mut preflight) = mpsc::unbounded_channel();
    let (writes, mut observed) = mpsc::unbounded_channel();
    let http = Client::builder().no_proxy().timeout(WAIT).build().unwrap();
    let proxy = Router::new().fallback(move |method: Method, uri: Uri, headers: HeaderMap| {
        let pause = pause.clone();
        let writes = writes.clone();
        let request = http.get(format!("http://{address}{uri}")).headers(headers);
        async move {
            if method == Method::POST {
                writes.send(uri).unwrap();
                return (StatusCode::INTERNAL_SERVER_ERROR, Json(Value::Null));
            }
            let reply = request.send().await.unwrap().error_for_status().unwrap();
            let data = reply.json::<Value>().await.unwrap();
            if uri.path() == "/api/v1/capabilities" {
                assert_eq!(data["data"]["prompt_operation_ids"], true);
                let (resume, wait) = oneshot::channel();
                pause.send(resume).unwrap();
                wait.await.unwrap();
            }
            (StatusCode::OK, Json(data))
        }
    });
    let server = tokio::spawn(axum::serve(listener, proxy).into_future());
    dev.start();
    root.start();
    wait_for_routes(&root, 1);
    let token = sender(&root, "sender");
    let id = Uuid::new_v4();
    let action = json!({"operation_id":id});
    queue(&root, &token, "add", task(id), 200).await;
    let release = queue(&root, &token, "release", action.clone(), 409);
    let (error, cancelled) = tokio::join!(release, async {
        let resume = tokio::time::timeout(WAIT, preflight.recv())
            .await
            .unwrap()
            .unwrap();
        let row = queue(&root, &token, "cancel", action, 200).await;
        resume.send(()).unwrap();
        row
    });
    assert_eq!(error, "queue_conflict");
    assert_eq!(cancelled["state"], "cancelled");
    assert_eq!(list(&root, &token).await, vec![cancelled]);
    assert_eq!(observed.try_recv(), Err(mpsc::error::TryRecvError::Empty));
    assert!(!dev.dir.join("launches").exists());
    server.abort();
}

// Let the real execution orb start a turn, then drop the sole relay's
// receipt. The origin may reconcile using that ID, but cannot undo the turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uncertain_release_is_reconciled_after_restart_without_a_second_turn() {
    let [mut root, mut relay, mut dev] = [orb("root"), orb("relay"), orb("dev")];
    connect(&relay, &dev, "orb", true);
    let (attempts, received) = std::sync::mpsc::channel();
    let proxy =
        failover::observe_path(&root, &relay, Some(dev.dir.join("launches")), attempts).await;
    dev.start();
    relay.start();
    root.start();
    wait_for_routes(&root, 1);
    let token = sender(&root, "sender");
    let id = Uuid::new_v4();
    let action = json!({"operation_id":id});
    queue(&root, &token, "add", task(id), 200).await;
    let uncertain = queue(&root, &token, "release", action.clone(), 200).await;
    assert_eq!(uncertain["state"], "uncertain");
    let (_, body, receipt) = received.try_recv().unwrap();
    assert_eq!(body, task(id));
    assert_eq!(receipt["data"]["operation_id"], json!(id));
    assert_eq!(receipt["data"]["state"], "queued");
    one_turn(&dev);
    root.stop();
    proxy.abort();

    let mut cfg = config(&root);
    cfg["mesh"]["links"][0]["address"] = config(&relay)["listen"].clone();
    save(&root, cfg);
    root.start();
    wait_for_routes(&root, 1);
    assert_eq!(list(&root, &token).await, vec![uncertain]);
    assert_eq!(
        queue(&root, &token, "cancel", action.clone(), 409).await,
        "queue_conflict"
    );
    let reconciled = queue(&root, &token, "release", action, 200).await;
    assert_eq!(reconciled["state"], "delivered");
    assert_eq!(reconciled["operation_id"], json!(id));
    one_turn(&dev);
}

#[tokio::test]
async fn prior_target_survives_loss_of_live_discovery_without_becoming_a_route() {
    let (mut root, dev) = disconnected(None);
    let token = sender(&root, "sender");
    let until = Instant::now() + WAIT;
    while root.run(&["routes", "--host", "dev"])["data"]["routes"] != json!([]) {
        assert!(Instant::now() < until, "offline route never expired");
        sleep(Duration::from_millis(150));
    }
    let held = queue(&root, &token, "add", task(Uuid::new_v4()), 200).await;
    assert_eq!(held["state"], "held");
    assert_eq!(held["destination_id"], config(&dev)["mesh"]["id"]);
    root.stop();
    root.start();
    assert_eq!(
        root.run(&["routes", "--host", "dev"])["data"]["routes"],
        json!([])
    );
    let second = queue(&root, &token, "add", task(Uuid::new_v4()), 200).await;
    assert_eq!(second["state"], "held");
    assert_eq!(second["destination_id"], held["destination_id"]);
    assert_eq!(second["session"], held["session"]);
    assert!(!root.run(&["threads", "list"]).to_string().contains(TARGET));
    assert!(!dev.dir.join("launches").exists());
}
