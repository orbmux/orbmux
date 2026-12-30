//! Public grant files cross process boundaries. No test imports server types.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use hosts::{config, save};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

const WORKSPACE: &str = "workspace:Release";
const LEGACY: &str = r#"{"Release":["devbox/default"],"Other":[]}"#;
const READ: &str = "plugin-data.read";
const WRITE: &str = "plugin-data.write";
const MARKER: &str = "PRIVATE_STORAGE_VALUE";

fn checkout() -> String {
    format!("local:{}", Uuid::new_v4())
}

fn grant_args<'a>(name: &'a str, scope: &'a str, source: &'a str) -> Vec<&'a str> {
    vec![
        "integration",
        "grant",
        name,
        "--scope",
        scope,
        "--preset",
        "custom",
        "--source",
        source,
        "--namespace",
        "board",
        "--allow",
        READ,
    ]
}

fn grant(orb: &Orb, name: &str, scope: &str, source: &str, extra: &[&str]) -> Value {
    let mut args = grant_args(name, scope, source);
    args.extend(extra);
    let result = orb.run(&args);
    let binding = &result["plugin_data"];
    assert_eq!(binding["scope"], scope);
    assert_eq!(binding["source"], source);
    assert_eq!(binding["namespace"], "board");
    for field in ["daemon_id", "epoch"] {
        assert!(
            !Uuid::parse_str(binding[field].as_str().unwrap())
                .unwrap()
                .is_nil()
        );
    }
    result
}

fn rejected(orb: &Orb, args: &[&str]) {
    let out = orb.command().args(args).output().unwrap();
    assert!(!out.status.success() && out.stdout.is_empty(), "{args:?}");
    assert!(!String::from_utf8_lossy(&out.stderr).contains("orbint_"));
}

fn request(orb: &Orb, grant: &Value, path: &str) -> RequestBuilder {
    let url = format!(
        "http://{}/api/v1/{path}",
        config(orb)["listen"].as_str().unwrap()
    );
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    if path.starts_with("plugin-data/") {
        client.post(url)
    } else {
        client.get(url)
    }
    .bearer_auth(grant["token"].as_str().unwrap())
}

async fn reply(request: RequestBuilder, expected: StatusCode) -> Value {
    let response = request.send().await.unwrap();
    let status = response.status();
    let body: Value = response.json().await.unwrap();
    assert_eq!(status, expected, "{body}");
    assert_eq!(body["version"], 1);
    assert!(!body.to_string().contains("orbint_"));
    if expected.is_success() {
        assert!(body["data"].is_object() && body.get("error").is_none());
    } else {
        assert!(body.get("data").is_none() && body["error"].is_object());
        assert!(!body.to_string().contains(MARKER));
    }
    body["data"].clone()
}

async fn ok(request: RequestBuilder) -> Value {
    reply(request, StatusCode::OK).await
}

fn operation(orb: &Orb, grant: &Value, op: &str, mut input: Value) -> RequestBuilder {
    if input.get("binding").is_none() {
        input["binding"] = grant["plugin_data"].clone();
    }
    request(orb, grant, &format!("plugin-data/{op}")).json(&input)
}

fn get(orb: &Orb, grant: &Value) -> RequestBuilder {
    operation(orb, grant, "get", json!({"key":"item"}))
}

fn watch(orb: &Orb, grant: &Value, cursors: Value) -> RequestBuilder {
    operation(orb, grant, "watch", json!({"cursors":cursors}))
}

fn get_bound(orb: &Orb, grant: &Value, binding: &Value) -> RequestBuilder {
    operation(orb, grant, "get", json!({"key":"item","binding":binding}))
}

fn delete(orb: &Orb, grant: &Value) -> RequestBuilder {
    operation(
        orb,
        grant,
        "delete",
        json!({"key":"item","expected_revision":1}),
    )
}

fn set(orb: &Orb, grant: &Value) -> RequestBuilder {
    operation(
        orb,
        grant,
        "set",
        json!({"key":"item","value":MARKER,"expected_revision":0}),
    )
}

#[tokio::test]
async fn migration_survives_restart_but_a_recreated_workspace_gets_new_data() {
    let mut orb = Orb::new();
    let path = orb.dir.join("workspaces.json");
    fs::write(&path, LEGACY).unwrap();
    let observer = orb.run(&["integration", "grant", "old", "--scope", WORKSPACE]);
    let source = checkout();
    let board = grant(&orb, "board", WORKSPACE, &source, &["--allow", WRITE]);
    let migrated: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        migrated["Release"]["id"],
        board["plugin_data"]["workspace_id"]
    );
    assert_eq!(migrated["Release"]["sessions"], json!(["devbox/default"]));
    assert_eq!(migrated["Other"], json!([]));
    orb.start();
    assert_eq!(ok(set(&orb, &board)).await["revision"], 1);
    orb.stop();
    orb.start();
    assert_eq!(ok(get(&orb, &board)).await["value"], MARKER);
    assert_eq!(
        ok(request(&orb, &observer, "threads")).await["threads"][0]["thread"],
        "devbox/default"
    );
    reply(
        get_bound(&orb, &observer, &board["plugin_data"]),
        StatusCode::FORBIDDEN,
    )
    .await;

    let old = ok(request(&orb, &observer, "capabilities")).await;
    assert!(old.get("plugin_data").is_none() && old.get("plugin_operations").is_none());
    assert!(old.get("plugin_watch").is_none());
    assert!(old.get("plugin_receipts").is_none());
    let queued = delete(&orb, &board);
    fs::write(&path, "{}").unwrap();
    reply(get(&orb, &board), StatusCode::FORBIDDEN).await;
    reply(
        watch(&orb, &board, json!([{"key":"item"}])),
        StatusCode::FORBIDDEN,
    )
    .await;
    fs::write(&path, LEGACY).unwrap();
    reply(get(&orb, &board), StatusCode::FORBIDDEN).await;
    assert_eq!(fs::read_to_string(&path).unwrap(), LEGACY);
    let replacement = grant(&orb, "new", WORKSPACE, &source, &["--allow", WRITE]);
    assert_ne!(
        replacement["plugin_data"]["workspace_id"],
        board["plugin_data"]["workspace_id"]
    );
    assert_eq!(ok(get(&orb, &replacement)).await["status"], "missing");
    ok(set(&orb, &replacement)).await;
    reply(queued, StatusCode::FORBIDDEN).await;
    assert_eq!(ok(get(&orb, &replacement)).await["value"], MARKER);
}

#[tokio::test]
async fn namespace_membership_downgrade_and_revocation_are_separate_reviews() {
    let mut orb = Orb::new();
    orb.start();
    let first = checkout();
    let second = checkout();
    let mut write_only = grant_args("writer", "daemon", &first);
    assert_eq!(write_only.pop(), Some(READ));
    write_only.push(WRITE);
    rejected(&orb, &write_only);
    assert_eq!(orb.run(&["integration", "list"]), json!([]));
    let writer = grant(&orb, "writer", "daemon", &first, &["--allow", WRITE]);
    ok(set(&orb, &writer)).await;
    rejected(&orb, &grant_args("reader", "daemon", &second));
    let reader = grant(&orb, "reader", "daemon", &second, &["--share"]);
    assert_eq!(ok(get(&orb, &reader)).await["value"], MARKER);
    reply(request(&orb, &reader, "threads"), StatusCode::FORBIDDEN).await;
    // Both clients now know the revision. The downgrade must also block
    // a mutation prepared with a previously valid write grant.
    let queued = delete(&orb, &writer);
    orb.run(&["integration", "read-only", "writer"]);
    reply(queued, StatusCode::FORBIDDEN).await;
    for grant in [&reader, &writer] {
        let caps = ok(request(&orb, grant, "capabilities")).await;
        assert_eq!(caps["operations"], json!(["capabilities.read", READ]));
        assert_eq!(caps["plugin_data"], grant["plugin_data"]);
        assert_eq!(caps["plugin_operations"], json!([READ, WRITE]));
        assert_eq!(caps["plugin_watch"], true);
        assert_eq!(caps["plugin_receipts"], true);
        reply(
            operation(&orb, grant, "apply", edit()),
            StatusCode::FORBIDDEN,
        )
        .await;
        reply(set(&orb, grant), StatusCode::FORBIDDEN).await;
        for op in ["watch", "resume", "write", "resolve"] {
            let expected = if matches!(op, "watch" | "resume") {
                StatusCode::OK
            } else {
                StatusCode::FORBIDDEN
            };
            reply(
                operation(&orb, grant, "authorize", json!({"operation":op})),
                expected,
            )
            .await;
        }
    }

    orb.run(&["integration", "revoke", "writer"]);
    reply(get(&orb, &writer), StatusCode::UNAUTHORIZED).await;
    assert_eq!(ok(get(&orb, &reader)).await["value"], MARKER);
    let renewed = grant(&orb, "writer", "daemon", &first, &["--allow", WRITE]);
    assert_ne!(
        renewed["plugin_data"]["epoch"],
        writer["plugin_data"]["epoch"]
    );
    let stale = json!({"operation":"resume","binding":writer["plugin_data"]});
    reply(
        operation(&orb, &renewed, "authorize", stale),
        StatusCode::FORBIDDEN,
    )
    .await;
    let deleted = ok(delete(&orb, &renewed)).await;
    assert_eq!(deleted["revision"], 2);
    let now = ok(get(&orb, &reader)).await;
    assert_eq!(now["status"], "deleted");
    assert_eq!(now["revision"], 2);
    assert!(now["value"].is_null());
}

#[tokio::test]
async fn watch_racing_two_conditional_writers_converges_through_a_gap_and_deletion() {
    let mut orb = Orb::new();
    orb.start();
    let source = checkout();
    let first = grant(&orb, "first", "daemon", &source, &["--allow", WRITE]);
    let second = grant(&orb, "second", "daemon", &source, &["--allow", WRITE]);
    let reader = grant(&orb, "reader", "daemon", &checkout(), &["--share"]);
    let initial = json!([{"key":"item"}, {"key":"empty","after":null}]);
    let read = |after| watch(&orb, &reader, json!([{"key":"item","after":after}]));
    let (observed, a, b) = tokio::join!(
        ok(watch(&orb, &reader, initial.clone())),
        ok(set(&orb, &first)),
        ok(set(&orb, &second))
    );
    assert_eq!(observed["binding"], reader["plugin_data"]);
    assert_eq!(observed["status"], "ok");
    assert_eq!(
        observed["updates"][1],
        json!({"key":"empty","status":"missing","revision":0})
    );
    assert_eq!(a["revision"], 1);
    assert_eq!(b["revision"], 1);
    assert!(matches!(
        (a["status"].as_str(), b["status"].as_str()),
        (Some("committed"), Some("conflict")) | (Some("conflict"), Some("committed"))
    ));
    let first_update = &observed["updates"][0];
    let latest = if first_update["revision"] == 0 {
        assert_eq!(first_update["status"], "missing");
        ok(read(0)).await["updates"][0].clone()
    } else {
        first_update.clone()
    };
    assert_eq!(
        latest,
        json!({"key":"item","status":"present","value":MARKER,"revision":1})
    );
    assert_eq!(
        ok(read(1)).await["updates"][0],
        json!({"key":"item","status":"unchanged","revision":1})
    );

    ok(delete(&orb, &second)).await;
    assert_eq!(
        ok(read(1)).await["updates"][0],
        json!({"key":"item","status":"deleted","revision":2})
    );
    assert_eq!(
        ok(read(0)).await["updates"][0],
        json!({"key":"item","status":"gap","revision":2})
    );
    assert_eq!(
        ok(watch(&orb, &reader, initial.clone())).await["updates"][0],
        json!({"key":"item","status":"deleted","revision":2})
    );

    // Sharing a namespace never allows a different source's binding or epoch.
    let forged = json!({"binding":first["plugin_data"],"cursors":initial});
    reply(
        operation(&orb, &reader, "watch", forged),
        StatusCode::FORBIDDEN,
    )
    .await;
    reply(
        request(&orb, &reader, "events?mode=live"),
        StatusCode::FORBIDDEN,
    )
    .await;
    orb.run(&["integration", "revoke", "reader"]);
    reply(read(2), StatusCode::UNAUTHORIZED).await;
}

fn edit() -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    json!({
        "key":"item", "expected_revision":0, "value":MARKER,
        "operation_id":Uuid::new_v4(), "issued_at":now,
    })
}

#[tokio::test]
async fn lost_receipt_replays_after_another_write_and_daemon_restart() {
    let mut orb = Orb::new();
    orb.start();
    let writer = grant(&orb, "writer", "daemon", &checkout(), &["--allow", WRITE]);
    let other = grant(
        &orb,
        "other",
        "daemon",
        &checkout(),
        &["--share", "--allow", WRITE],
    );
    let input = edit();
    // Discard the first response without parsing or recording its receipt.
    drop(
        operation(&orb, &writer, "apply", input.clone())
            .send()
            .await
            .unwrap(),
    );
    assert_eq!(ok(get(&orb, &writer)).await["value"], MARKER);
    assert_eq!(ok(delete(&orb, &other)).await["revision"], 2);
    orb.stop();
    orb.start();
    let retry = ok(operation(&orb, &writer, "apply", input.clone())).await;
    assert_eq!(
        retry,
        json!({
            "operation_id":input["operation_id"], "issued_at":input["issued_at"],
            "binding":writer["plugin_data"], "status":"committed","revision":1
        })
    );
    assert_eq!(ok(get(&orb, &writer)).await["status"], "deleted");
    for (field, value) in [
        ("expected_revision", json!(2)),
        ("key", json!("different")),
        ("issued_at", json!(input["issued_at"].as_u64().unwrap() - 1)),
        ("value", json!(true)),
    ] {
        let mut changed = input.clone();
        changed[field] = value;
        let result = ok(operation(&orb, &writer, "apply", changed)).await;
        assert_eq!(result["status"], "mismatch", "{field}");
        assert_eq!(result["revision"], 0);
    }
    let result = ok(operation(&orb, &other, "apply", input.clone())).await;
    assert_eq!(result["status"], "mismatch");
    let conflict = ok(operation(&orb, &writer, "apply", edit())).await;
    assert_eq!(conflict["status"], "conflict");
    assert_eq!(conflict["revision"], 2);
    let mut deletion = input.clone();
    deletion.as_object_mut().unwrap().remove("value");
    assert_eq!(
        ok(operation(&orb, &writer, "apply", deletion.clone())).await["status"],
        "mismatch"
    );
    deletion["expected_revision"] = json!(2);
    deletion["operation_id"] = json!(Uuid::new_v4());
    let (a, b) = tokio::join!(
        ok(operation(&orb, &writer, "apply", deletion.clone())),
        ok(operation(&orb, &writer, "apply", deletion.clone()))
    );
    assert_eq!(a, b);
    assert_eq!(a["status"], "committed");
    assert_eq!(a["revision"], 3);
    assert_eq!(ok(get(&orb, &writer)).await["revision"], 3);
    orb.run(&["integration", "revoke", "writer"]);
    reply(
        operation(&orb, &writer, "apply", input),
        StatusCode::UNAUTHORIZED,
    )
    .await;
}

#[tokio::test]
async fn expired_and_invalid_receipts_never_start_a_mutation() {
    let mut orb = Orb::new();
    orb.start();
    let writer = grant(&orb, "writer", "daemon", &checkout(), &["--allow", WRITE]);
    let input = edit();
    let issued = input["issued_at"].as_u64().unwrap();
    for timestamp in [issued - 604800, issued + 600, u64::MAX] {
        let mut expired = input.clone();
        expired["issued_at"] = json!(timestamp);
        let receipt = ok(operation(&orb, &writer, "apply", expired)).await;
        assert_eq!(receipt["status"], "expired");
        assert_eq!(receipt["revision"], 0);
    }
    for (field, value) in [
        ("operation_id", json!(Uuid::nil())),
        ("issued_at", json!("1")),
        ("key", json!("")),
        ("value", Value::Null),
        ("expected_revision", json!(1u64 << 53)),
        ("prompt", json!("must never run")),
    ] {
        let mut invalid = input.clone();
        invalid[field] = value;
        reply(
            operation(&orb, &writer, "apply", invalid),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    let mut oversized = input.clone();
    oversized["value"] = json!("a".repeat(16384));
    let rejected = ok(operation(&orb, &writer, "apply", oversized)).await;
    assert_eq!(rejected["status"], "rejected");
    assert_eq!(rejected["revision"], 0);
    assert_eq!(ok(get(&orb, &writer)).await["status"], "missing");
}

#[tokio::test]
async fn expiry_and_lost_authority_stop_operations_without_creating_a_new_destination() {
    let mut orb = Orb::new();
    orb.start();
    let source = checkout();
    for ttl in ["0", "31536001"] {
        let mut args = grant_args("bad", "daemon", &source);
        args.extend(["--ttl", ttl]);
        rejected(&orb, &args);
    }
    let long = grant(&orb, "long", "daemon", &source, &["--allow", WRITE]);
    ok(set(&orb, &long)).await;
    let short = grant(
        &orb,
        "short",
        "daemon",
        &source,
        &["--allow", WRITE, "--ttl", "1"],
    );
    let expires = short["plugin_data"]["expires_at"].as_u64().unwrap();
    let deadline = UNIX_EPOCH + Duration::from_secs(expires);
    let wait = deadline
        .duration_since(SystemTime::now())
        .unwrap_or_default();
    assert!(wait <= Duration::from_secs(2));
    tokio::time::sleep(wait + Duration::from_millis(25)).await;
    reply(request(&orb, &short, "capabilities"), StatusCode::FORBIDDEN).await;
    reply(get(&orb, &short), StatusCode::FORBIDDEN).await;
    reply(set(&orb, &short), StatusCode::FORBIDDEN).await;
    assert_eq!(ok(get(&orb, &long)).await["value"], MARKER);

    let authority = orb.dir.join("plugin-authority.json");
    fs::rename(&authority, orb.dir.join("lost.json")).unwrap();
    reply(get(&orb, &long), StatusCode::FORBIDDEN).await;
    reply(set(&orb, &long), StatusCode::FORBIDDEN).await;
    assert!(!authority.exists());
}

#[tokio::test]
async fn malformed_and_oversized_requests_never_change_existing_records() {
    let mut orb = Orb::new();
    orb.start();
    let grant = grant(&orb, "writer", "daemon", &checkout(), &["--allow", WRITE]);
    ok(set(&orb, &grant)).await;
    reply(
        request(&orb, &grant, "plugin-data/get").json(&json!({"key":"item"})),
        StatusCode::BAD_REQUEST,
    )
    .await;
    for (op, body) in [
        ("authorize", json!({"operation":"all"})),
        ("get", json!({"key":"bad\nname"})),
        ("watch", json!({"cursors":[]})),
        (
            "watch",
            json!({"cursors":[{"key":"item"},{"key":"item","after":0}]}),
        ),
        (
            "watch",
            json!({"cursors":[{"key":"item"},{"key":"bad\nname"}]}),
        ),
        (
            "watch",
            json!({"cursors":[{"key":"item","after":9007199254740992_u64}]}),
        ),
        ("watch", json!({"cursors":[{"key":"item","extra":0}]})),
        (
            "watch",
            json!({"cursors":(0..9).map(|key| json!({"key":key.to_string()})).collect::<Vec<_>>()}),
        ),
        (
            "delete",
            json!({"key":"item","expected_revision":9007199254740992_u64}),
        ),
        (
            "set",
            json!({"key":"item","value":"x".repeat(65536),"expected_revision":1}),
        ),
    ] {
        reply(operation(&orb, &grant, op, body), StatusCode::BAD_REQUEST).await;
    }
    let oversized = json!({"key":"item","value":"x".repeat(16385),"expected_revision":1});
    let rejected = ok(operation(&orb, &grant, "set", oversized)).await;
    assert_eq!(rejected["status"], "rejected");
    let current = ok(get(&orb, &grant)).await;
    assert_eq!(current["revision"], 1);
    assert_eq!(current["value"], MARKER);
}

#[tokio::test]
async fn revocation_discards_requests_that_already_passed_authentication() {
    let mut overwrite = edit();
    overwrite["expected_revision"] = json!(1);
    overwrite["value"] = json!("must not publish");
    for (action, body) in [
        ("get", json!({"key":"item"})),
        ("watch", json!({"cursors":[{"key":"item"}]})),
        ("apply", overwrite),
    ] {
        revoke_during_request(action, body).await;
    }
}

async fn revoke_during_request(action: &str, mut input: Value) {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpStream,
    };
    let mut orb = Orb::new();
    orb.start();
    let source = checkout();
    let board = grant(&orb, "board", "daemon", &source, &["--allow", WRITE]);
    let observer = grant(&orb, "observer", "daemon", &source, &[]);
    ok(set(&orb, &board)).await;
    input["binding"] = board["plugin_data"].clone();
    let body = input.to_string();
    let cfg = config(&orb);
    let address = cfg["listen"].as_str().unwrap();
    let token = board["token"].as_str().unwrap();
    let mut socket = TcpStream::connect(address).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        socket,
        "POST /api/v1/plugin-data/{action} HTTP/1.1\r\nHost: {address}\r\n\
        Authorization: Bearer {token}\r\nContent-Type: application/json\r\n\
        Content-Length: {}\r\nConnection: close\r\nExpect: 100-continue\r\n\r\n",
        body.len()
    )
    .unwrap();

    // Hyper only responds with Continue when the authorized handler polls the body.
    let mut stream = BufReader::new(socket);
    let mut line = String::new();
    stream.read_line(&mut line).unwrap();
    assert!(line.starts_with("HTTP/1.1 100 "), "{line}");
    orb.run(&["integration", "revoke", "board"]);
    stream.get_mut().write_all(body.as_bytes()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.contains("HTTP/1.1 401 "));
    assert!(!response.contains(MARKER) && !response.contains(token));
    let current = ok(get(&orb, &observer)).await;
    assert_eq!(current["revision"], 1);
    assert_eq!(current["value"], MARKER);
}

#[tokio::test]
async fn a_discovered_neighbor_with_the_same_workspace_never_supplies_storage_access() {
    let mut hub = hosts::orb("hub", &[]);
    let mut peer = hosts::orb("peer", &[]);
    for orb in [&hub, &peer] {
        fs::write(orb.dir.join("workspaces.json"), r#"{"Release":[]}"#).unwrap();
    }
    let relay = peer.run(&[
        "integration",
        "grant",
        "relay",
        "--scope",
        "orb",
        "--preset",
        "custom",
        "--allow",
        "routes.read",
        "--allow",
        "threads.list",
    ]);
    fs::write(hub.dir.join("peer.grant"), relay.to_string()).unwrap();
    let mut remote = config(&peer);
    remote["mesh"] = json!({"id":Uuid::new_v4(),"links":[]});
    let mut local = config(&hub);
    local["mesh"] = json!({"id":Uuid::new_v4(),"links":[{
        "host":"peer","id":remote["mesh"]["id"],"address":remote["listen"],"grant_file":"peer.grant"
    }]});
    save(&peer, remote);
    save(&hub, local);
    peer.start();
    hub.start();
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            let routes = hub.run(&["routes", "--host", "peer"]);
            if routes["data"]["routes"][0]["online"] == true {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("expected an authenticated route to peer");
    let source = checkout();
    let writer = grant(&peer, "board", WORKSPACE, &source, &["--allow", WRITE]);
    let local = grant(&hub, "board", WORKSPACE, &source, &["--allow", WRITE]);
    let destination = &writer["plugin_data"];
    assert_ne!(destination["daemon_id"], local["plugin_data"]["daemon_id"]);
    assert_ne!(
        destination["workspace_id"],
        local["plugin_data"]["workspace_id"]
    );
    ok(set(&peer, &writer)).await;
    reply(get(&hub, &writer), StatusCode::UNAUTHORIZED).await;
    reply(get_bound(&hub, &local, destination), StatusCode::FORBIDDEN).await;
    assert_eq!(ok(get(&hub, &local)).await["status"], "missing");
    reply(
        get(&peer, &writer).header("x-orbmux-expected-id", Uuid::new_v4().to_string()),
        StatusCode::CONFLICT,
    )
    .await;
    for header in ["x-orbmux-route", "x-orbmux-session"] {
        reply(
            get(&peer, &writer).header(header, "hub"),
            StatusCode::BAD_REQUEST,
        )
        .await;
    }
    for op in ["read", "write", "watch", "resume", "resolve"] {
        let body = json!({"operation":op,"binding":destination});
        reply(
            operation(&peer, &relay, "authorize", body),
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    reply(get_bound(&peer, &relay, destination), StatusCode::FORBIDDEN).await;
    assert_eq!(ok(get(&peer, &writer)).await["value"], MARKER);
}
