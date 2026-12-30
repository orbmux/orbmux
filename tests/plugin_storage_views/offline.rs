//! Keep the client's own orb running while its shared storage authority goes
//! away. Every grant, client and tmux socket belongs to the test.
use super::*;
use std::time::Duration;

const DRAFT: &str = "UNSENT_PRIVATE_DRAFT_78";

pub(super) fn control(orb: &Orb, args: &[&str]) -> Vec<u8> {
    let output = plug::shell(orb)
        .args(["plug", "storage-queue"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let response = String::from_utf8_lossy(&output.stdout);
    assert!(!response.contains("orbint_") && !response.contains(DRAFT));
    output.stdout
}

pub(super) fn pending(orb: &Orb) -> Vec<Value> {
    let rows: Vec<Value> = serde_json::from_slice(&control(orb, &["list"])).unwrap();
    for row in &rows {
        for field in ["key", "value", "base", "edits", "token"] {
            assert!(row.get(field).is_none(), "operator list exposed {field}");
        }
    }
    rows
}

fn check_private_files(path: &Path) {
    for entry in fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check_private_files(&path);
        } else {
            let bytes = fs::read(&path).unwrap();
            let text = String::from_utf8_lossy(&bytes);
            for marker in [
                "orbint_",
                DRAFT,
                "Open command session",
                "paired-test-token",
            ] {
                assert!(!text.contains(marker), "unexpected {marker} in {path:?}");
            }
        }
    }
}

fn reopen(client: &Orb, tm: &Tmux) -> String {
    let pane = tm.dashboard(client, &[]);
    tm.shows(&pane, "[0] default");
    open(tm, &pane, "writer");
    pane
}

pub(super) async fn get(dir: &Path, key: &str) -> Value {
    let profile: Value =
        serde_json::from_slice(&fs::read(dir.join("observer.json")).unwrap()).unwrap();
    let grant: Value =
        serde_json::from_slice(&fs::read(dir.join("observer.grant")).unwrap()).unwrap();
    let url = format!(
        "http://{}/api/v1/plugin-data/get",
        profile["address"].as_str().unwrap()
    );
    let response: Value = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
        .post(url)
        .bearer_auth(grant["token"].as_str().unwrap())
        .json(&json!({"key": key, "binding":grant["plugin_data"]}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    response["data"].clone()
}

#[tokio::test]
async fn offline_board_survives_client_restart_and_delivers_each_edit_once_in_order() {
    let mut authority = daemon();
    let client = daemon();
    client.run(&["say", "Open command session"]);
    let (dir, id, tm, board) = example(&client, &["--thread", "devbox/default"]);
    profile(&authority, &dir, &id, "writer", true);
    tm.keys(&board, &["i", DRAFT, "F5"]);
    tm.shows(&board, "Local draft");
    open(&tm, &board, "writer");
    tm.shows(&board, "> [ ] Review changes · r0");
    tm.keys(&board, &["j"]);
    tm.shows(&board, "> [ ] Run tests · r0");
    tm.keys(&board, &["x"]);
    tm.shows(&board, "> [x] Run tests · r1");

    authority.stop();
    tm.shows(&board, "offline");
    tm.keys(&board, &["k"]);
    tm.shows(&board, "> [ ] Review changes · r0");
    tm.keys(&board, &["x"]);
    tm.shows(&board, "[x] Review changes · r0 · pending 1");
    tm.keys(&board, &["x"]);
    tm.shows(&board, "[ ] Review changes · r0 · pending 2");
    tm.keys(&board, &["j"]);
    tm.shows(&board, "> [x] Run tests · r1");
    tm.keys(&board, &["d"]);
    tm.shows(&board, "[ ] Run tests · r1 · pending 1");
    tm.shows(&board, "pending 3");

    // Hard-stop the dashboard with all three local acknowledgements visible.
    tm.run(&["kill-pane", "-t", &board]);
    let work = pending(&client);
    assert_eq!(work.len(), 2);
    assert!(work.iter().all(|row| row["blocked"].is_null()));
    assert!(
        work.iter()
            .any(|row| row["pending"] == 2 && row["revision"] == 0)
    );
    assert!(
        work.iter()
            .any(|row| row["pending"] == 1 && row["revision"] == 1)
    );
    check_private_files(&client.dir.join("state/orbmux/plug/plugin-offline"));

    let board = reopen(&client, &tm);
    tm.shows(&board, "offline");
    tm.shows(&board, "[ ] Review changes · r0 · pending 2");
    tm.shows(&board, "[ ] Run tests · r1 · pending 1");
    tm.keys(&board, &["j"]);
    tm.shows(&board, "> [ ] Run tests · r1");

    // No refresh or retry keys. Check values on an independent installation
    // because a tombstone and a stored false both look unchecked on the board.
    authority.start();
    tm.shows(&board, "[ ] Review changes · r2");
    tm.shows(&board, "> [ ] Run tests · r2");
    assert!(pending(&client).is_empty());
    let (other, source, reader, mirror) = example(&authority, &[]);
    grant_profile(
        &authority,
        &other,
        &source,
        "observer",
        false,
        "workspace:Board",
        true,
    );
    open(&reader, &mirror, "observer");
    reader.shows(&mirror, "[ ] Review changes · r2");
    reader.shows(&mirror, "[ ] Run tests · r2");
    let reviewed = get(&other, "reviewed").await;
    assert_eq!(reviewed["status"], "present");
    assert_eq!(reviewed["value"], false);
    assert_eq!(reviewed["revision"], 2);
    let tested = get(&other, "tested").await;
    assert_eq!(tested["status"], "deleted");
    assert_eq!(tested["revision"], 2);
    assert_eq!(
        client.run(&["status"])["turns"].as_array().unwrap().len(),
        1
    );
}

// Both sequences start at r0. The repeated key must stay together if either
// the grant or the value changes before the first send.
fn edit_two_keys(authority: &mut Orb, client: &Orb) -> (Tmux, String) {
    let (dir, id, tm, board) = example(client, &[]);
    profile(authority, &dir, &id, "writer", true);
    open(&tm, &board, "writer");
    tm.shows(&board, "> [ ] Review changes · r0");
    tm.shows(&board, "[ ] Run tests · r0");
    authority.stop();
    tm.shows(&board, "offline");
    tm.keys(&board, &["x"]);
    tm.shows(&board, "[x] Review changes · r0 · pending 1");
    tm.keys(&board, &["x"]);
    tm.shows(&board, "[ ] Review changes · r0 · pending 2");
    tm.keys(&board, &["j"]);
    tm.shows(&board, "> [ ] Run tests · r0");
    tm.keys(&board, &["x"]);
    tm.shows(&board, "[x] Run tests · r0 · pending 1");
    (tm, board)
}

#[test]
fn revoked_edits_need_explicit_discard_or_release_even_after_the_same_grant_is_reissued() {
    let mut authority = daemon();
    let client = daemon();
    let (tm, board) = edit_two_keys(&mut authority, &client);
    authority.run(&["integration", "revoke", "writer"]);
    authority.start();
    tm.shows(&board, "Storage access ended");
    let frame = tm.capture(&board);
    assert!(!frame.contains("Run tests") && !frame.contains("Review changes"));
    let blocked = pending(&client);
    assert_eq!(blocked.len(), 2);
    assert!(blocked.iter().all(|row| row["blocked"].is_string()));
    let sequence = |count: u64| {
        blocked.iter().find(|row| row["pending"] == count).unwrap()["id"]
            .as_str()
            .unwrap()
    };

    let dir = plug::config(&client.dir);
    let source = source_id(&client, "cards.lua");
    profile(&authority, &dir, &source, "writer", true);
    tm.keys(&board, &["q"]);
    open(&tm, &board, "writer");
    tm.shows(&board, "[ ] Review changes · r0");
    tm.shows(&board, "[ ] Run tests · r0");
    tm.keys(&board, &["q"]);
    tm.shows(&board, "[0] default");
    assert_eq!(pending(&client), blocked);

    control(&client, &["discard", sequence(1)]);
    let remaining = pending(&client);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0]["id"], sequence(2));
    control(
        &client,
        &[
            "release",
            sequence(2),
            "cards.lua",
            dir.join("writer.json").to_str().unwrap(),
        ],
    );
    open(&tm, &board, "writer");
    tm.shows(&board, "[ ] Review changes · r2");
    tm.shows(&board, "[ ] Run tests · r0");
    assert!(pending(&client).is_empty());
}

#[test]
fn a_competing_revision_freezes_every_edit_to_that_key_and_allows_others_through() {
    let mut authority = daemon();
    let client = daemon();
    let (tm, board) = edit_two_keys(&mut authority, &client);
    tm.run(&["kill-pane", "-t", &board]);

    // While this client is closed, commit a different version on another profile.
    authority.start();
    let (other, source, peer, mirror) = example(&authority, &[]);
    grant_profile(
        &authority,
        &other,
        &source,
        "peer",
        true,
        "workspace:Board",
        true,
    );
    open(&peer, &mirror, "peer");
    peer.shows(&mirror, "> [ ] Review changes · r0");
    peer.keys(&mirror, &["x"]);
    peer.shows(&mirror, "[x] Review changes · r1");

    let board = reopen(&client, &tm);
    tm.shows(&board, "blocked");
    peer.shows(&mirror, "[x] Run tests · r1");
    tm.shows(&board, "[x] Run tests · r1");
    let work = pending(&client);
    assert_eq!(work.len(), 1);
    assert_eq!(work[0]["pending"], 2);
    assert_eq!(work[0]["revision"], 0);
    assert_eq!(work[0]["blocked"], "conflict");
    tm.keys(&board, &["x"]);
    tm.shows(
        &board,
        "Review blocked edits with orbmux plug storage-queue list",
    );
    tm.keys(&board, &["q"]);
    open(&tm, &board, "writer");
    tm.shows(&board, "blocked");
    assert_eq!(pending(&client), work);
    assert!(peer.capture(&mirror).contains("[x] Review changes · r1"));
}

#[test]
fn replacing_a_profile_with_an_unseen_same_named_workspace_cannot_claim_cached_edits() {
    let mut authority = daemon();
    let client = daemon();
    let (tm, board) = edit_two_keys(&mut authority, &client);
    let mut replacement = daemon();
    let dir = plug::config(&client.dir);
    let source = source_id(&client, "cards.lua");
    profile(&replacement, &dir, &source, "writer", true);
    replacement.stop();

    tm.shows(&board, "Storage access ended");
    let before = pending(&client);
    assert_eq!(before.len(), 2);
    assert!(before.iter().all(|row| row["blocked"].is_string()));
    tm.keys(&board, &["q"]);
    tm.command(&board, "Plug storage cards.lua board writer.json");
    tm.shows(&board, "No authorized offline snapshot");
    assert!(!tm.capture(&board).contains("Run tests"));

    // Even an operator cannot use release to redirect work to another daemon.
    replacement.start();
    let output = plug::shell(&client)
        .args([
            "plug",
            "storage-queue",
            "release",
            before[0]["id"].as_str().unwrap(),
            "cards.lua",
        ])
        .arg(dir.join("writer.json"))
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("orbint_"));
    tm.keys(&board, &["q"]);
    open(&tm, &board, "writer");
    tm.shows(&board, "[ ] Review changes · r0");
    tm.shows(&board, "[ ] Run tests · r0");
    assert_eq!(pending(&client), before);
}

type ApplyReplies = tokio::sync::mpsc::Receiver<(Value, Value)>;

// Forward to the private daemon and withhold only the first apply reply.
pub(super) fn withhold_first_apply(
    listener: tokio::net::TcpListener,
    upstream: String,
) -> (tokio::task::JoinHandle<std::io::Result<()>>, ApplyReplies) {
    use axum::{
        Router,
        body::Bytes,
        http::{HeaderMap, Method, Uri},
    };
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let http = reqwest::Client::builder().no_proxy().build().unwrap();
    let first = Arc::new(AtomicBool::new(true));
    let (tx, replies) = tokio::sync::mpsc::channel(4);
    let proxy = Router::new().fallback(
        move |method: Method, uri: Uri, headers: HeaderMap, body: Bytes| {
            let target = format!("http://{upstream}{}", uri.path());
            let (http, first, tx) = (http.clone(), first.clone(), tx.clone());
            async move {
                let response = http
                    .request(method, target)
                    .headers(headers)
                    .body(body.clone())
                    .send()
                    .await
                    .unwrap();
                let status = response.status();
                let bytes = response.bytes().await.unwrap();
                if uri.path() == "/api/v1/plugin-data/apply" {
                    let request: Value = serde_json::from_slice(&body).unwrap();
                    let reply: Value = serde_json::from_slice(&bytes).unwrap();
                    tx.send((request, reply)).await.unwrap();
                    if first.swap(false, Ordering::SeqCst) {
                        std::future::pending::<()>().await;
                    }
                }
                (status, bytes)
            }
        },
    );
    let server = tokio::spawn(axum::serve(listener, proxy).into_future());
    (server, replies)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lost_acknowledgement_is_reconciled_before_comparing_a_newer_remote_revision() {
    use tokio::{net::TcpListener, time::timeout};

    let mut authority = daemon();
    let client = daemon();
    let (dir, id, tm, board) = example(&client, &[]);
    profile(&authority, &dir, &id, "writer", true);

    // Keep the reviewed address stable across client and authority restarts.
    let path = dir.join("writer.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let upstream = config["address"].as_str().unwrap().to_owned();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    config["address"] = json!(listener.local_addr().unwrap());
    fs::write(path, config.to_string()).unwrap();
    let (server, mut replies) = withhold_first_apply(listener, upstream);
    open(&tm, &board, "writer");
    tm.shows(&board, "[ ] Review changes · r0");
    tm.keys(&board, &["x"]);
    let (sent, original) = timeout(Duration::from_secs(5), replies.recv())
        .await
        .unwrap()
        .unwrap();
    tm.run(&["kill-pane", "-t", &board]);
    assert_eq!(original["data"]["status"], "committed");
    assert_eq!(original["data"]["revision"], 1);
    let work = pending(&client);
    assert_eq!(work.len(), 1);
    assert_eq!(work[0]["id"], sent["operation_id"]);
    assert_eq!(work[0]["revision"], 0);

    // The competing write commits after the lost acknowledgement. A stale
    // comparison of r0 with r2 would incorrectly freeze the first edit.
    authority.stop();
    authority.start();
    let (other, source, peer, mirror) = example(&authority, &[]);
    grant_profile(
        &authority,
        &other,
        &source,
        "peer",
        true,
        "workspace:Board",
        true,
    );
    open(&peer, &mirror, "peer");
    peer.shows(&mirror, "[x] Review changes · r1");
    peer.keys(&mirror, &["x"]);
    peer.shows(&mirror, "[ ] Review changes · r2");
    let board = reopen(&client, &tm);
    let (retry, receipt) = timeout(Duration::from_secs(5), replies.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(retry, sent);
    assert_eq!(receipt, original);
    tm.shows(&board, "[ ] Review changes · r2");
    assert!(pending(&client).is_empty());
    assert!(!tm.capture(&board).contains("blocked"));
    server.abort();
}

#[test]
fn discard_restores_the_confirmed_value_and_keeps_the_key_editable_offline() {
    let mut authority = daemon();
    let client = daemon();
    let (tm, board) = edit_two_keys(&mut authority, &client);
    let work = pending(&client);
    let id = work.iter().find(|r| r["pending"] == 1).unwrap()["id"]
        .as_str()
        .unwrap();
    control(&client, &["discard", id]);
    tm.shows(&board, "> [ ] Run tests · r0 · stale");
    tm.keys(&board, &["x"]);
    tm.shows(&board, "> [x] Run tests · r0 · pending 1");
    assert!(pending(&client).iter().all(|r| r["id"] != id));
}

#[test]
fn inspecting_a_read_only_grant_and_declining_still_remembers_the_downgrade() {
    let mut authority = daemon();
    let client = daemon();
    let (dir, id, tm, board) = example(&client, &[]);
    profile(&authority, &dir, &id, "writer", true);
    open(&tm, &board, "writer");
    tm.shows(&board, "Review changes · r0");
    tm.keys(&board, &["q"]);
    authority.run(&["integration", "read-only", "writer"]);
    tm.command(&board, "Plug storage cards.lua board writer.json");
    tm.shows(&board, "read-only");
    tm.keys(&board, &["Escape"]);
    authority.stop();
    open(&tm, &board, "writer");
    tm.shows(&board, "offline");
    tm.shows(&board, "Review changes · r0");
    tm.keys(&board, &["x"]);
    tm.shows(&board, "Shared writes require");
    assert!(pending(&client).is_empty());
}

#[test]
fn restoring_private_file_permissions_requires_explicit_release_of_each_sequence() {
    let mut authority = daemon();
    let client = daemon();
    let (tm, board) = edit_two_keys(&mut authority, &client);
    let dir = plug::config(&client.dir);
    let credential = dir.join("writer.grant");
    fs::set_permissions(&credential, fs::Permissions::from_mode(0o644)).unwrap();
    tm.shows(&board, "Storage access ended");
    let work = pending(&client);
    assert_eq!(work.len(), 2);
    assert!(work.iter().all(|r| r["blocked"] == "access"));
    fs::set_permissions(&credential, fs::Permissions::from_mode(0o600)).unwrap();
    authority.start();
    let row = work.iter().find(|r| r["pending"] == 1).unwrap();
    control(
        &client,
        &[
            "release",
            row["id"].as_str().unwrap(),
            "cards.lua",
            "writer.json",
        ],
    );
    tm.keys(&board, &["q"]);
    open(&tm, &board, "writer");
    tm.shows(&board, "[x] Run tests · r1");
    tm.shows(&board, "blocked 2");
    let entries = pending(&client);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["blocked"], "access");
}
