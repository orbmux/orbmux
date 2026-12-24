//! An operator can resolve one exact sequence without loading its plugin.
//! The two profiles share a namespace, never credentials or client state.
use super::*;
use offline::{control, get, pending};
use std::io::Write;
use std::process::{Output, Stdio};

const CARDS: &str = r#"
local db = orb.storage.workspace
orb.view.define("board", function()
  local buf = orb.buf.get_or_create("cards", {editable=false})
  local key = "PRIVATE_79_card"
  local value, meta = db.get(key)
  assert(db.watch(key, function(v, m) value, meta = v, m end))
  local function map(k, next_value)
    orb.keymap.set(k, function()
      if next_value then db.set(key, next_value, meta.revision)
      else db.delete(key, meta.revision) end
      value, meta = db.get(key)
    end, {buffer=buf, desc="Edit"})
  end
  for _, k in ipairs({"a", "b", "c", "d"}) do map(k, "PRIVATE_79_" .. k) end
  map("x", nil)
  return buf, {regions=function(c)
    c:region("card", 1, 1, c.width, 1)
    c:text(1, 1, tostring(value) .. " r" .. meta.revision .. " pending " .. (meta.pending or 0))
  end}
end)
"#;

fn install(client: &Orb) -> (PathBuf, String) {
    let dir = plug::config(&client.dir);
    fs::write(dir.join("plugin/cards.lua"), CARDS).unwrap();
    (dir, source_id(client, "cards.lua"))
}

fn board(orb: &Orb, name: &str) -> (Tmux, String) {
    let tm = plug::client(orb, &orb.dir);
    let pane = tm.dashboard(orb, &[]);
    tm.shows(&pane, "[0] default");
    open(&tm, &pane, name);
    (tm, pane)
}

struct Conflict {
    // Drop the peer's tmux server before the daemon removes its directory.
    peer: Tmux,
    pane: String,
    client: Orb,
    authority: Orb,
    id: String,
}

impl Conflict {
    // When B already landed, the only pending edit is a deletion.
    fn stage(acknowledged_b: bool) -> Self {
        let client = daemon();
        let mut authority = daemon();
        let (dir, source) = install(&client);
        profile(&authority, &dir, &source, "writer", true);
        let (tm, pane) = board(&client, "writer");
        tm.shows(&pane, "nil r0 pending 0");
        tm.keys(&pane, &["a"]);
        tm.shows(&pane, "PRIVATE_79_a r1 pending 0");
        if acknowledged_b {
            tm.keys(&pane, &["b"]);
            tm.shows(&pane, "PRIVATE_79_b r2 pending 0");
        }
        authority.stop();
        tm.shows(&pane, "offline");
        if acknowledged_b {
            tm.keys(&pane, &["x"]);
            tm.shows(&pane, "nil r2 pending 1");
        } else {
            tm.keys(&pane, &["b"]);
            tm.shows(&pane, "PRIVATE_79_b r1 pending 1");
            tm.keys(&pane, &["c"]);
            tm.shows(&pane, "PRIVATE_79_c r1 pending 2");
        }
        tm.run(&["kill-pane", "-t", &pane]);
        fs::remove_file(dir.join("plugin/cards.lua")).unwrap();
        let work = pending(&client);
        assert_eq!(work.len(), 1);
        assert!(work[0]["blocked"].is_null());
        let id = work[0]["id"].as_str().unwrap().to_owned();

        authority.start();
        let (other, source) = install(&authority);
        grant_profile(
            &authority,
            &other,
            &source,
            "observer",
            true,
            "workspace:Board",
            true,
        );
        let (peer, pane) = board(&authority, "observer");
        let (base, revision) = if acknowledged_b { ("b", 2) } else { ("a", 1) };
        peer.shows(&pane, &format!("PRIVATE_79_{base} r{revision}"));
        peer.keys(&pane, &["d"]);
        peer.shows(&pane, &format!("PRIVATE_79_d r{}", revision + 1));
        Self {
            client,
            authority,
            peer,
            pane,
            id,
        }
    }

    fn review(&self) -> Value {
        let data = control(&self.client, &["review", &self.id, "writer.json"]);
        let review: Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(review["id"], self.id);
        assert_eq!(review["key"], "PRIVATE_79_card");
        assert!(!review["review"].as_str().unwrap().is_empty());
        review
    }

    async fn stored(&self) -> Value {
        get(&plug::config(&self.authority.dir), "PRIVATE_79_card").await
    }
}

pub(super) fn resolve(client: &Orb, review: &Value, choice: &str, input: &str) -> Output {
    let mut cmd = plug::shell(client);
    cmd.args([
        "plug",
        "storage-queue",
        "resolve",
        review["id"].as_str().unwrap(),
        "writer.json",
        review["review"].as_str().unwrap(),
        choice,
    ]);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn rejected(output: Output) {
    assert!(!output.status.success() && output.stdout.is_empty());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        !error.contains("orbint_") && !error.contains("PRIVATE_79_"),
        "{error}"
    );
}

fn accepted(output: Output, status: &str, revision: u64) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(data["status"], status);
    assert_eq!(data["revision"], revision);
}

#[tokio::test]
async fn pluginless_review_shows_the_whole_sequence_and_remote_retires_it_across_restart() {
    let case = Conflict::stage(false);
    // A copy of the reviewed profile is a different file even if its grant is unchanged.
    let dir = plug::config(&case.client.dir);
    fs::copy(dir.join("writer.json"), dir.join("copy.json")).unwrap();
    rejected(
        plug::shell(&case.client)
            .args(["plug", "storage-queue", "review", &case.id, "copy.json"])
            .output()
            .unwrap(),
    );
    let review = case.review();
    assert_eq!(review["base"]["value"], "PRIVATE_79_a");
    assert_eq!(review["base"]["revision"], 1);
    let edits = review["edits"].as_array().unwrap();
    assert_eq!(edits.len(), 2);
    assert_eq!(edits[0]["value"], "PRIVATE_79_b");
    assert_eq!(edits[1]["value"], "PRIVATE_79_c");
    assert_eq!(edits[1]["id"], case.id);
    assert_eq!(review["remote"]["value"], "PRIVATE_79_d");
    assert_eq!(review["remote"]["revision"], 2);
    assert_eq!(pending(&case.client)[0]["blocked"], "conflict");
    accepted(resolve(&case.client, &review, "remote", ""), "remote", 2);
    rejected(resolve(&case.client, &review, "local", ""));
    assert!(pending(&case.client).is_empty());

    install(&case.client);
    let (tm, pane) = board(&case.client, "writer");
    tm.shows(&pane, "PRIVATE_79_d r2 pending 0");
    assert_eq!(case.stored().await["revision"], 2);
}

#[tokio::test]
async fn changed_daemon_revision_requires_fresh_review_even_to_retire_local_edits() {
    let case = Conflict::stage(false);
    let stale = case.review();
    case.peer.keys(&case.pane, &["x"]);
    case.peer.shows(&case.pane, "nil r3 pending 0");
    for choice in ["remote", "local"] {
        rejected(resolve(&case.client, &stale, choice, ""));
    }
    let fresh = case.review();
    assert_eq!(fresh["edits"], stale["edits"]);
    assert_ne!(fresh["review"], stale["review"]);
    assert_eq!(fresh["remote"]["status"], "deleted");
    assert_eq!(fresh["remote"]["revision"], 3);
    accepted(resolve(&case.client, &fresh, "local", ""), "committed", 4);
    rejected(resolve(&case.client, &fresh, "local", ""));
    let stored = case.stored().await;
    assert_eq!(stored["value"], "PRIVATE_79_c");
    assert_eq!(stored["revision"], 4);
    assert!(pending(&case.client).is_empty());
}

#[tokio::test]
async fn acknowledged_edit_is_the_new_base_and_a_pending_deletion_is_explicit() {
    let case = Conflict::stage(true);
    let review = case.review();
    assert_eq!(review["base"]["revision"], 2);
    assert_eq!(review["base"]["value"], "PRIVATE_79_b");
    assert_eq!(review["edits"].as_array().unwrap().len(), 1);
    assert_eq!(review["edits"][0]["deleted"], true);
    assert_eq!(review["remote"]["revision"], 3);
    accepted(resolve(&case.client, &review, "delete", ""), "committed", 4);
    let stored = case.stored().await;
    assert_eq!(stored["status"], "deleted");
    assert_eq!(stored["revision"], 4);
    assert!(pending(&case.client).is_empty());
}

#[tokio::test]
async fn merge_reads_json_from_stdin_and_cannot_turn_null_into_a_delete() {
    let case = Conflict::stage(false);
    let review = case.review();
    rejected(resolve(&case.client, &review, "merge", "null"));
    let unchanged = case.review();
    assert_eq!(unchanged["edits"], review["edits"]);
    assert_eq!(unchanged["remote"], review["remote"]);
    let merged = json!({"summary":"PRIVATE_79_merged"});
    accepted(
        resolve(&case.client, &unchanged, "merge", &merged.to_string()),
        "committed",
        3,
    );
    let stored = case.stored().await;
    assert_eq!(stored["value"], merged);
    assert_eq!(stored["revision"], 3);
    assert!(pending(&case.client).is_empty());
}

#[tokio::test]
async fn revocation_blocks_both_review_and_a_previously_authorized_decision() {
    let case = Conflict::stage(false);
    let review = case.review();
    case.authority.run(&["integration", "revoke", "writer"]);
    rejected(resolve(&case.client, &review, "remote", ""));
    rejected(
        plug::shell(&case.client)
            .args(["plug", "storage-queue", "review", &case.id, "writer.json"])
            .output()
            .unwrap(),
    );
    let work = pending(&case.client);
    assert_eq!(work[0]["id"], case.id);
    assert_eq!(work[0]["pending"], 2);
    assert_eq!(case.stored().await["revision"], 2);
}

#[tokio::test]
async fn restoring_local_access_requires_fresh_review_even_when_the_plugin_is_absent() {
    let case = Conflict::stage(false);
    let prior = case.review();
    let grant = plug::config(&case.client.dir).join("writer.grant");
    for _ in 0..2 {
        let current = case.review();
        fs::set_permissions(&grant, fs::Permissions::from_mode(0o644)).unwrap();
        rejected(resolve(&case.client, &current, "remote", ""));
        fs::set_permissions(&grant, fs::Permissions::from_mode(0o600)).unwrap();
        rejected(resolve(&case.client, &current, "remote", ""));
    }
    let fresh = case.review();
    assert_eq!(prior["edits"], fresh["edits"]);
    assert_ne!(prior["review"], fresh["review"]);
    accepted(resolve(&case.client, &fresh, "local", ""), "committed", 3);
    assert!(pending(&case.client).is_empty());
}

#[tokio::test]
async fn releasing_a_conflict_with_a_new_grant_requires_a_fresh_decision() {
    let case = Conflict::stage(false);
    let old = case.review();
    case.authority.run(&["integration", "revoke", "writer"]);
    rejected(resolve(&case.client, &old, "local", ""));

    // Reinstall the same checkout and issue a new credential for the board.
    // Release authorizes a fresh review, never a replay of either edit.
    let (dir, source) = install(&case.client);
    profile(&case.authority, &dir, &source, "writer", true);
    control(
        &case.client,
        &["release", &case.id, "cards.lua", "writer.json"],
    );
    let work = pending(&case.client);
    assert_eq!(work.len(), 1);
    assert_eq!(work[0]["id"], case.id);
    assert_eq!(work[0]["pending"], 2);
    assert_eq!(work[0]["blocked"], "conflict");
    let fresh = case.review();
    assert_eq!(fresh["base"], old["base"]);
    assert_eq!(fresh["edits"], old["edits"]);
    assert_eq!(fresh["remote"], old["remote"]);
    assert_ne!(fresh["review"], old["review"]);
    rejected(resolve(&case.client, &old, "local", ""));
    accepted(resolve(&case.client, &fresh, "local", ""), "committed", 3);
    let stored = case.stored().await;
    assert_eq!(stored["value"], "PRIVATE_79_c");
    assert_eq!(stored["revision"], 3);
    assert!(pending(&case.client).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lost_replacement_reply_replays_only_the_same_receipt_after_restart() {
    use tokio::{
        net::TcpListener,
        time::{Duration, timeout},
    };

    let mut case = Conflict::stage(false);
    let review = case.review();

    // Put the daemon behind the proxy at its old address. Neither file of
    // the reviewed client profile changes, and no original write is in flight.
    case.peer.run(&["kill-pane", "-t", &case.pane]);
    case.authority.stop();
    let mut config: Value =
        serde_json::from_slice(&fs::read(&case.authority.config).unwrap()).unwrap();
    let listener = TcpListener::bind(config["listen"].as_str().unwrap())
        .await
        .unwrap();
    let upstream = format!("127.0.0.1:{}", common::port());
    config["listen"] = json!(upstream);
    fs::write(&case.authority.config, config.to_string()).unwrap();
    case.authority.start();
    let (server, mut replies) = offline::withhold_first_apply(listener, upstream);

    accepted(resolve(&case.client, &review, "local", ""), "pending", 2);
    let (request, reply) = timeout(Duration::from_secs(5), replies.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(request["expected_revision"], 2);
    assert_eq!(request["value"], "PRIVATE_79_c");
    assert_eq!(reply["data"]["revision"], 3);
    assert_eq!(reply["data"]["status"], "committed");
    for edit in review["edits"].as_array().unwrap() {
        assert_ne!(request["operation_id"], edit["id"]);
    }
    let work = pending(&case.client);
    assert_eq!(work.len(), 1);
    assert_eq!(work[0]["id"], request["operation_id"]);
    assert_eq!(work[0]["pending"], 1);

    // Both sides restart before recovery. The daemon must return the r3
    // receipt and the client must forget the superseded B and C operations.
    case.authority.stop();
    case.authority.start();
    install(&case.client);
    let (tm, pane) = board(&case.client, "writer");
    let retry = timeout(Duration::from_secs(5), replies.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(retry, (request, reply));
    tm.shows(&pane, "PRIVATE_79_c r3 pending 0");
    assert!(pending(&case.client).is_empty());
    assert_eq!(case.stored().await["revision"], 3);
    server.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pluginless_review_recovers_a_lost_head_receipt_before_comparing_the_remote_version() {
    use tokio::{
        net::TcpListener,
        time::{Duration, timeout},
    };

    let authority = daemon();
    let client = daemon();
    let (dir, source) = install(&client);
    profile(&authority, &dir, &source, "writer", true);
    let (other, source) = install(&authority);
    grant_profile(
        &authority,
        &other,
        &source,
        "observer",
        true,
        "workspace:Board",
        true,
    );
    let (peer, mirror) = board(&authority, "observer");
    peer.shows(&mirror, "nil r0 pending 0");
    peer.keys(&mirror, &["a"]);
    peer.shows(&mirror, "PRIVATE_79_a r1 pending 0");

    // Only the writer uses the proxy. The authority can still confirm B to
    // the peer while this client knows only about A and the attempted edit.
    let path = dir.join("writer.json");
    let mut profile: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let upstream = profile["address"].as_str().unwrap().to_owned();
    let address = format!("127.0.0.1:{}", common::port());
    profile["address"] = json!(address);
    fs::write(path, profile.to_string()).unwrap();
    let listener = TcpListener::bind(&address).await.unwrap();
    let (server, mut replies) = offline::withhold_first_apply(listener, upstream.clone());
    let (tm, pane) = board(&client, "writer");
    tm.shows(&pane, "PRIVATE_79_a r1 pending 0");
    tm.keys(&pane, &["b"]);
    let original = timeout(Duration::from_secs(5), replies.recv())
        .await
        .unwrap()
        .unwrap();
    tm.run(&["kill-pane", "-t", &pane]);
    server.abort();
    let _ = server.await;
    assert_eq!(original.0["value"], "PRIVATE_79_b");
    assert_eq!(original.1["data"]["revision"], 2);
    assert_eq!(original.1["data"]["status"], "committed");

    let pane = tm.dashboard(&client, &[]);
    tm.shows(&pane, "[0] default");
    open(&tm, &pane, "writer");
    tm.shows(&pane, "offline");
    tm.shows(&pane, "PRIVATE_79_b r1 pending 1");
    tm.keys(&pane, &["c"]);
    tm.shows(&pane, "PRIVATE_79_c r1 pending 2");
    tm.run(&["kill-pane", "-t", &pane]);
    fs::remove_file(dir.join("plugin/cards.lua")).unwrap();
    peer.shows(&mirror, "PRIVATE_79_b r2 pending 0");
    peer.keys(&mirror, &["d"]);
    peer.shows(&mirror, "PRIVATE_79_d r3 pending 0");

    // Losing the receipt again on the first review must not expose a false
    // conflict based on A. The second review gets B's original acknowledgement.
    let work = pending(&client);
    let id = work[0]["id"].as_str().unwrap();
    let listener = TcpListener::bind(&address).await.unwrap();
    let (server, mut replies) = offline::withhold_first_apply(listener, upstream);
    rejected(
        plug::shell(&client)
            .args(["plug", "storage-queue", "review", id, "writer.json"])
            .output()
            .unwrap(),
    );
    assert_eq!(pending(&client), work);
    let review: Value =
        serde_json::from_slice(&control(&client, &["review", id, "writer.json"])).unwrap();
    assert_eq!(replies.try_recv().unwrap(), original);
    assert_eq!(replies.try_recv().unwrap(), original);
    assert!(replies.is_empty());
    assert_eq!(review["base"]["value"], "PRIVATE_79_b");
    assert_eq!(review["base"]["revision"], 2);
    assert_eq!(review["edits"].as_array().unwrap().len(), 1);
    assert_eq!(review["edits"][0]["id"], id);
    assert_eq!(review["edits"][0]["value"], "PRIVATE_79_c");
    assert_eq!(review["remote"]["value"], "PRIVATE_79_d");
    assert_eq!(review["remote"]["revision"], 3);
    assert_eq!(get(&other, "PRIVATE_79_card").await["revision"], 3);
    server.abort();
}
