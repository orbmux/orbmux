//! Exercise public routing through real loopback orbs with separate grants per hop.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use hosts::{config, save};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::{Command, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use tokio::io::{AsyncBufReadExt, BufReader};
use uuid::Uuid;

const TARGET: &str = "dev/main";
const TEXT: &str = "PRIVATE 🦀\nreview only\n";
const WAIT: Duration = Duration::from_secs(10);

fn orb(host: &str) -> Orb {
    let orb = Orb::new();
    let mut cfg = config(&orb);
    cfg["thread"] = json!(format!("{host}/main"));
    cfg["peer"] = Value::Null;
    cfg["mesh"] = json!({"id":Uuid::new_v4(),"links":[]});
    save(&orb, cfg);
    orb
}

// Each link gets its own grant. Only its immediate neighbor receives the file.
fn link(from: &Orb, to: &Orb, scope: &str, compose: bool) -> Value {
    let name = Uuid::new_v4().to_string();
    let mut args = vec![
        "integration",
        "grant",
        &name,
        "--scope",
        scope,
        "--preset",
        "custom",
        "--allow",
        "routes.read",
        "--allow",
        "threads.list",
        "--allow",
        "conversations.read",
    ];
    if compose {
        args.extend(["--allow", "prompts.compose", "--allow", "prompts.submit"]);
    }
    let grant = to.run(&args);
    let file = format!("{name}.grant");
    fs::write(from.dir.join(&file), grant.to_string()).unwrap();
    let target = config(to);
    let host = target["thread"]
        .as_str()
        .unwrap()
        .split_once('/')
        .unwrap()
        .0;
    json!({"host":host,"id":target["mesh"]["id"],"address":target["listen"],"grant_file":file})
}

fn connect(from: &Orb, to: &Orb, scope: &str, compose: bool) {
    let mut cfg = config(from);
    cfg["mesh"]["links"]
        .as_array_mut()
        .unwrap()
        .push(link(from, to, scope, compose));
    save(from, cfg);
}

fn wait_for_routes(orb: &Orb, count: usize) -> Value {
    let until = Instant::now() + WAIT;
    loop {
        let routes = orb.run(&["routes", "--host", "dev"]);
        if let [route] = routes["data"]["routes"].as_array().unwrap().as_slice()
            && route["host"] == "dev"
            && route["online"] == true
            && route["paths"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|p| p["online"] == true)
                .count()
                == count
        {
            return route.clone();
        }
        assert!(Instant::now() < until, "missing routes: {routes}");
        sleep(Duration::from_millis(50));
    }
}

fn diamond(denied_by: Option<&str>) -> [Orb; 4] {
    let [mut root, mut alpha, mut beta, mut dev] =
        [orb("root"), orb("alpha"), orb("beta"), orb("dev")];
    connect(&alpha, &dev, "orb", denied_by != Some("dev"));
    connect(&beta, &dev, "orb", true);
    // Reverse the declaration order to exercise the equal-cost tie break.
    connect(&root, &beta, "orb", true);
    connect(&root, &alpha, "orb", denied_by != Some("alpha"));
    for node in [&mut dev, &mut alpha, &mut beta, &mut root] {
        node.start();
    }
    let route = wait_for_routes(&root, 2);
    assert_eq!(route["id"], config(&dev)["mesh"]["id"]);
    assert_eq!(route["selected"], json!(["root", "alpha", "dev"]));
    for relay in ["alpha", "beta"] {
        assert!(
            route["paths"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["path"] == json!(["root", relay, "dev"]))
        );
    }
    assert!(!route.to_string().contains("orbint_"));
    assert!(!route.to_string().contains("127.0.0.1"));
    [root, alpha, beta, dev]
}

fn compose(command: &mut Command) -> Output {
    let mut child = command
        .args(["--thread", TARGET, "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(TEXT.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn draft_saved(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let receipt: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        receipt,
        json!({"version":1,"data":{"thread":TARGET,"state":"draft"}})
    );
}

fn denied(output: Output, exit: i32) {
    let message = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(exit), "{message}");
    assert!(output.stdout.is_empty() && !message.is_empty());
    assert!(!message.contains("PRIVATE") && !message.contains("orbint_"));
}

#[tokio::test]
async fn two_authorized_paths_select_one_route_and_publish_one_summary() {
    let [root, alpha, beta, dev] = diamond(None);
    draft_saved(compose(root.command().arg("compose")));
    assert_eq!(dev.run(&["status"])["draft"], TEXT);
    denied(compose(root.command().arg("compose")), 6);
    for other in [&root, &alpha, &beta] {
        assert!(other.run(&["status"])["draft"].is_null());
    }
    assert!(!dev.dir.join("launches").exists());
    let conversation = root.run(&["conversation", "--thread", TARGET]);
    assert_eq!(conversation["data"], json!({"thread":TARGET,"messages":[]}));

    let listed = root.run(&["threads", "list"]);
    let rows = &listed["data"]["threads"];
    let remote: Vec<_> = rows
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["thread"] == TARGET)
        .collect();
    assert_eq!(remote.len(), 1);
    assert_eq!(
        remote[0],
        &json!({"thread":TARGET,"session":TARGET,"thread_name":"main","provider":null,
        "status":"parked","online":true,"pending_request":null})
    );

    let mut events = tokio::process::Command::from(root.command())
        .args(["events", "subscribe", "--snapshot"])
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(events.stdout.take().unwrap()).lines();
    let first = tokio::time::timeout(WAIT, lines.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let snapshot: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(snapshot["data"]["threads"], *rows);
    events.kill().await.unwrap();
}

#[test]
fn denial_by_either_hop_cannot_be_bypassed_using_the_other_path() {
    for issuer in ["alpha", "dev"] {
        let [root, _alpha, _beta, dev] = diamond(Some(issuer));
        denied(compose(root.command().arg("compose")), 4);
        assert!(dev.run(&["status"])["draft"].is_null());
        // The same route can still read data that exists only at the destination.
        dev.run(&["say", "Run both suites"]);
        let until = Instant::now() + WAIT;
        while dev.run(&["threads", "list"])["data"]["threads"][0]["status"] != "turn_finished" {
            assert!(Instant::now() < until, "fixture turn did not finish");
            sleep(Duration::from_millis(25));
        }
        let conversation = root.run(&["conversation", "--thread", TARGET]);
        assert_eq!(conversation, dev.run(&["conversation"]));
        assert_eq!(
            conversation["data"]["messages"][1]["text"],
            "Now checking integration."
        );
    }
}

#[test]
fn relay_and_local_grants_both_limit_visibility_and_targeting() {
    let (mut root, mut relay, mut dev) = (orb("root"), orb("relay"), orb("dev"));
    connect(&relay, &dev, "session:dev/main", true);
    connect(&root, &relay, "thread:dev/main", true);
    dev.start();
    relay.start();
    root.start();
    wait_for_routes(&root, 1);
    let list = root.run(&["threads", "list"]);
    let keys: Vec<_> = list["data"]["threads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["thread"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["dev/main", "root/main"]);

    let local = link(&root, &root, "thread:root/main", true);
    let scoped = |cmd: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_orbmux"));
        command
            .arg(cmd)
            .arg("--address")
            .arg(local["address"].as_str().unwrap())
            .arg("--grant-file")
            .arg(root.dir.join(local["grant_file"].as_str().unwrap()));
        command
    };
    denied(compose(&mut scoped("compose")), 5);
    assert!(dev.run(&["status"])["draft"].is_null());
    draft_saved(compose(root.command().arg("compose")));
    assert_eq!(dev.run(&["status"])["draft"], TEXT);
}

#[test]
fn direct_access_requires_the_profile_and_matching_identity() {
    let (mut root, mut dev) = (orb("root"), orb("dev"));
    let profile = link(&root, &dev, "thread:dev/main", true);
    let path = root.dir.join("direct.json");
    fs::write(&path, profile.to_string()).unwrap();
    root.start();
    dev.start();
    assert!(!compose(root.command().arg("compose")).status.success());
    assert!(dev.run(&["status"])["draft"].is_null());

    let direct = || {
        compose(
            Command::new(env!("CARGO_BIN_EXE_orbmux"))
                .env_remove("HOME")
                .env_remove("XDG_CONFIG_HOME")
                .args(["compose", "--profile"])
                .arg(&path),
        )
    };
    let mut wrong = profile.clone();
    wrong["id"] = json!(Uuid::new_v4());
    fs::write(&path, wrong.to_string()).unwrap();
    denied(direct(), 6);
    assert!(dev.run(&["status"])["draft"].is_null());
    fs::write(&path, profile.to_string()).unwrap();
    draft_saved(direct());
    assert_eq!(dev.run(&["status"])["draft"], TEXT);
    assert_eq!(
        root.run(&["routes", "--host", "dev"])["data"]["routes"],
        json!([])
    );
}

#[test]
fn same_host_name_with_distinct_identities_is_not_a_second_path() {
    let [mut root, mut a, mut b, mut d1, mut d2] =
        [orb("root"), orb("a"), orb("b"), orb("dev"), orb("dev")];
    connect(&a, &d1, "orb", true);
    connect(&b, &d2, "orb", true);
    connect(&root, &a, "orb", true);
    connect(&root, &b, "orb", true);
    for node in [&mut d1, &mut d2, &mut a, &mut b, &mut root] {
        node.start();
    }
    let until = Instant::now() + WAIT;
    loop {
        let output = root.command().arg("routes").output().unwrap();
        if !output.status.success() {
            denied(output, 6);
            break;
        }
        assert!(
            Instant::now() < until,
            "duplicate dev identities never rejected"
        );
        sleep(Duration::from_millis(50));
    }
    denied(
        root.command().args(["threads", "list"]).output().unwrap(),
        6,
    );
    denied(compose(root.command().arg("compose")), 6);
    denied(root.command().arg("conversation").output().unwrap(), 6);
    for dev in [d1, d2] {
        assert!(dev.run(&["status"])["draft"].is_null());
    }
}

#[test]
fn revoked_link_withdraws_its_rows_and_rotated_grant_allows_a_submission() {
    let (mut root, mut relay, mut dev) = (orb("root"), orb("relay"), orb("dev"));
    connect(&root, &relay, "orb", true);
    connect(&relay, &dev, "orb", true);
    let cfg = config(&relay);
    let file = cfg["mesh"]["links"][0]["grant_file"].as_str().unwrap();
    let grant: Value = serde_json::from_slice(&fs::read(relay.dir.join(file)).unwrap()).unwrap();
    for host in [&mut dev, &mut relay, &mut root] {
        host.start();
    }
    wait_for_routes(&root, 1);
    dev.run(&["integration", "revoke", grant["name"].as_str().unwrap()]);
    let until = Instant::now() + WAIT;
    while root.run(&["routes", "--host", "dev"])["data"]["routes"] != json!([]) {
        assert!(Instant::now() < until, "revoked route still visible");
        sleep(Duration::from_millis(50));
    }
    assert!(!root.run(&["threads", "list"]).to_string().contains(TARGET));
    denied(compose(root.command().arg("submit")), 5);
    assert!(!dev.dir.join("launches").exists());

    let new = link(&relay, &dev, "thread:dev/main", true);
    fs::rename(
        relay.dir.join(new["grant_file"].as_str().unwrap()),
        relay.dir.join(file),
    )
    .unwrap();
    wait_for_routes(&root, 1);
    let sent = compose(root.command().arg("submit"));
    assert!(
        sent.status.success(),
        "{}",
        String::from_utf8_lossy(&sent.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<Value>(&sent.stdout).unwrap(),
        json!({"version":1,"data":{"thread":TARGET,"state":"queued"}})
    );
    let until = Instant::now() + WAIT;
    loop {
        let history = root.run(&["conversation", "--thread", TARGET]);
        if history["data"]["messages"][0]["text"] == TEXT {
            break;
        }
        assert!(Instant::now() < until, "missing submitted text");
        sleep(Duration::from_millis(50));
    }
    for host in [root, relay] {
        assert!(!host.dir.join("launches").exists());
    }
}

#[test]
fn unreachable_link_is_offline_then_expires_without_accepting_writes() {
    let (mut root, mut dev) = (orb("root"), orb("dev"));
    connect(&root, &dev, "orb", true);
    dev.start();
    root.start();
    wait_for_routes(&root, 1);
    dev.stop();
    let until = Instant::now() + WAIT;
    loop {
        let route = root.run(&["routes", "--host", "dev"]);
        if route["data"]["routes"][0]["online"] == false {
            let item = &route["data"]["routes"][0];
            assert_eq!(item["selected"], Value::Null);
            assert_eq!(
                item["paths"],
                json!([{"path":["root","dev"],"online":false}])
            );
            break;
        }
        assert!(Instant::now() < until, "missing offline observation");
        sleep(Duration::from_millis(50));
    }
    let list = root.run(&["threads", "list"]);
    assert_eq!(list["data"]["threads"][0]["thread"], TARGET);
    assert_eq!(list["data"]["threads"][0]["online"], false);
    denied(compose(root.command().arg("compose")), 7);
    while root.run(&["routes", "--host", "dev"])["data"]["routes"] != json!([]) {
        assert!(Instant::now() < until, "offline route never expired");
        sleep(Duration::from_millis(150));
    }
    assert!(!root.run(&["threads", "list"]).to_string().contains(TARGET));
    dev.start();
    wait_for_routes(&root, 1);
    assert!(dev.run(&["status"])["draft"].is_null());
}

#[tokio::test]
async fn stale_session_or_path_cannot_redirect_a_request() {
    let [root, alpha, _beta, dev] = diamond(None);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    for orb in [&root, &alpha, &dev] {
        let cfg = config(orb);
        let id = cfg["mesh"]["id"].as_str().unwrap();
        let correct = [&root, &alpha, &dev]
            .iter()
            .skip_while(|o| o.dir != orb.dir)
            .map(|o| config(o)["mesh"]["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
            .join("/");
        for (route, session) in [(correct.as_str(), "dev/reassigned"), ("wrong/path", TARGET)] {
            let reply = client
                .post(format!(
                    "http://{}/api/v1/compose",
                    cfg["listen"].as_str().unwrap()
                ))
                .bearer_auth(cfg["control_token"].as_str().unwrap())
                .header("x-orbmux-expected-id", id)
                .header("x-orbmux-route", route)
                .header("x-orbmux-session", session)
                .json(&json!({"thread":TARGET,"text":TEXT}))
                .send()
                .await
                .unwrap();
            assert_eq!(reply.status(), 503);
            assert_eq!(
                reply.json::<Value>().await.unwrap()["error"]["code"],
                "route_unavailable"
            );
        }
    }
    assert!(dev.run(&["status"])["draft"].is_null());
}

#[tokio::test]
async fn routes_are_opt_in_and_only_a_link_can_fetch_both_paths_and_rows() {
    let (mut root, mut dev) = (orb("root"), orb("dev"));
    connect(&root, &dev, "orb", true);
    dev.start();
    root.start();
    wait_for_routes(&root, 1);
    let observer = root.run(&["integration", "grant", "observer", "--scope", "orb"]);
    let routes = root.run(&[
        "integration",
        "grant",
        "viewer",
        "--scope",
        "thread:dev/main",
        "--preset",
        "custom",
        "--allow",
        "routes.read",
    ]);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let addr = config(&root)["listen"].as_str().unwrap().to_owned();
    let get = async |grant: &Value, path: &str| {
        client
            .get(format!("http://{addr}/api/v1/{path}"))
            .bearer_auth(grant["token"].as_str().unwrap())
            .send()
            .await
            .unwrap()
    };
    for path in ["mesh", "routes"] {
        assert_eq!(get(&observer, path).await.status(), 403);
    }
    assert_eq!(get(&routes, "mesh").await.status(), 403);
    let reply = get(&routes, "routes").await.json::<Value>().await.unwrap();
    let visible = reply["data"]["routes"].as_array().unwrap();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0]["host"], "dev");
    assert!(!reply.to_string().contains(TARGET));
}

// A relay can lose its reply after receiving the body. The other route
// remains usable, but replaying a write here could cause a second turn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lost_reply_never_replays_a_write_on_an_alternate_route() {
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::{get, post},
    };
    use std::sync::{Arc, Mutex};

    let (mut root, alpha, mut beta, mut dev) = (orb("root"), orb("alpha"), orb("beta"), orb("dev"));
    connect(&root, &alpha, "orb", true);
    connect(&root, &beta, "orb", true);
    connect(&beta, &dev, "orb", true);
    let listener = tokio::net::TcpListener::bind(config(&alpha)["listen"].as_str().unwrap())
        .await
        .unwrap();
    let node = |host: &str, orb: &Orb| json!({"host":host,"id":config(orb)["mesh"]["id"]});
    let source = node("alpha", &alpha);
    let target = node("dev", &dev);
    let caps = json!({"version":1,"data":{"orb":source,"operations":[
        "capabilities.read","routes.read","threads.list","prompts.compose","future.operation"
    ]}});
    let ad = json!({"version":1,"data":{"source":source,"destinations":[{
        "path":[source,target],
        "rows":[{"thread":TARGET,"session":TARGET,"thread_name":"main","provider":null,
            "status":"parked","online":true,"pending_request":null}]
    }]}});
    let received = Arc::new(Mutex::new(Vec::new()));
    let writes = received.clone();
    let app = Router::new()
        .route(
            "/api/v1/capabilities",
            get(move || async move { Json(caps) }),
        )
        .route("/api/v1/mesh", get(move || async move { Json(ad) }))
        .route(
            "/api/v1/compose",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    writes.lock().unwrap().push((headers, body));
                    (StatusCode::SERVICE_UNAVAILABLE, "PRIVATE relay error")
                },
            ),
        );
    let server = tokio::spawn(axum::serve(listener, app).into_future());
    dev.start();
    beta.start();
    root.start();
    let route = wait_for_routes(&root, 2);
    assert_eq!(route["selected"], json!(["root", "alpha", "dev"]));
    denied(compose(root.command().arg("compose")), 7);
    let issued = config(&root)["mesh"]["links"][0]["grant_file"]
        .as_str()
        .unwrap()
        .to_owned();
    let grant: Value = serde_json::from_slice(&fs::read(root.dir.join(issued)).unwrap()).unwrap();
    let requests = received.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let (headers, body) = &requests[0];
    assert_eq!(
        headers["authorization"],
        format!("Bearer {}", grant["token"].as_str().unwrap())
    );
    assert_eq!(headers["x-orbmux-session"], TARGET);
    assert_eq!(
        headers["x-orbmux-route"],
        format!(
            "{}/{}",
            source["id"].as_str().unwrap(),
            target["id"].as_str().unwrap()
        )
    );
    assert_eq!(*body, json!({"thread":TARGET,"text":TEXT}));
    assert!(dev.run(&["status"])["draft"].is_null());
    server.abort();
}

#[path = "mesh_routing/external.rs"]
mod external;

#[path = "mesh_routing/failover.rs"]
mod failover;

#[path = "mesh_routing/offline.rs"]
mod offline;

#[tokio::test]
async fn queue_id_is_reserved_for_release_even_after_cancellation() {
    let (mut root, mut dev) = (orb("root"), orb("dev"));
    connect(&root, &dev, "orb", true);
    dev.start();
    root.start();
    wait_for_routes(&root, 1);
    let id = Uuid::new_v4().to_string();
    let held = compose(root.command().args(["queue", "add", "--operation-id", &id]));
    assert!(
        held.status.success(),
        "{}",
        String::from_utf8_lossy(&held.stderr)
    );
    for action in ["submit", "compose"] {
        denied(
            compose(root.command().args([action, "--operation-id", &id])),
            6,
        );
    }
    let cancelled = root.run(&["queue", "cancel", "--operation-id", &id]);
    assert_eq!(cancelled["data"]["state"], "cancelled");
    assert!(
        root.run(&["queue", "show", "--operation-id", &id])["data"]
            .get("text")
            .is_none()
    );
    assert!(
        !fs::read_to_string(root.dir.join("state.json"))
            .unwrap()
            .contains("PRIVATE")
    );
    root.stop();
    root.start();
    wait_for_routes(&root, 1);
    denied(
        compose(root.command().args(["submit", "--operation-id", &id])),
        6,
    );
    let repeated = compose(root.command().args(["queue", "add", "--operation-id", &id]));
    assert_eq!(
        serde_json::from_slice::<Value>(&repeated.stdout).unwrap(),
        cancelled
    );
    assert!(dev.run(&["status"])["draft"].is_null());
    assert!(!dev.dir.join("launches").exists());
}

#[tokio::test]
async fn project_binding_follows_authorized_paths_and_rejects_replacement_execution_orbs() {
    let [mut root, mut alpha, _beta, dev] = diamond(None);
    let cfg = config(&root);
    // Do not reuse the stopped origin's pooled connection across restart.
    let client = reqwest::Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .timeout(WAIT)
        .build()
        .unwrap();
    let post = |action: &str| {
        client
            .post(format!(
                "http://{}/api/v1/{action}",
                cfg["listen"].as_str().unwrap()
            ))
            .bearer_auth(cfg["control_token"].as_str().unwrap())
    };
    let project = "1".repeat(64);
    let set = post("bindings/set")
        .json(&json!({"project":project,"thread":TARGET}))
        .send()
        .await
        .unwrap();
    assert_eq!(set.status(), 200);
    let data = set.json::<Value>().await.unwrap()["data"].clone();
    assert_eq!(data["thread"], TARGET);
    assert_eq!(data["session"], TARGET);
    let body = json!({"binding":data["binding"],"thread":TARGET,"project":project,"text":TEXT});
    alpha.stop();
    wait_for_routes(&root, 1);
    let reply = post("compose").json(&body).send().await.unwrap();
    assert_eq!(reply.status(), 200);
    assert_eq!(dev.run(&["status"])["draft"], TEXT);

    root.stop();
    let mut replacement = orb("dev");
    let mut updated = cfg.clone();
    updated["mesh"]["links"] = json!([link(&root, &replacement, "orb", true)]);
    save(&root, updated);
    replacement.start();
    root.start();
    wait_for_routes(&root, 1);
    for (action, input) in [
        ("bindings/resolve", json!({"project":project})),
        ("bindings/resolve", json!({"binding":data["binding"]})),
        ("submit", body),
    ] {
        let reply = post(action).json(&input).send().await.unwrap();
        assert_eq!(reply.status(), 409, "{action}");
        assert_eq!(
            reply.json::<Value>().await.unwrap()["error"]["code"],
            "binding_conflict"
        );
    }
    assert!(replacement.run(&["status"])["draft"].is_null());
    assert!(!replacement.dir.join("launches").exists());
}
