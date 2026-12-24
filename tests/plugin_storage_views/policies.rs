//! A live view owns its resolver. Its peer and the independent review command
//! see only the ordinary daemon records produced by successful decisions.
use super::*;
use offline::{control, get, pending};

fn launch(client: &Orb, tm: &Tmux, name: &str, accept: &str) -> String {
    let pane = tm.dashboard(client, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(
        &pane,
        &format!("Plug storage merge.lua counters {name}.json"),
    );
    tm.shows(&pane, "Allow shared storage?");
    tm.keys(&pane, &[accept]);
    pane
}

fn install(authority: &Orb, client: &Orb, source: &str, scope: &str, name: &str) -> (Tmux, String) {
    let dir = plug::config(&client.dir);
    fs::write(dir.join("plugin/merge.lua"), source).unwrap();
    let id = source_id(client, "merge.lua");
    grant_profile(authority, &dir, &id, name, true, scope, name == "observer");
    let tm = plug::client(client, &client.dir);
    let pane = launch(client, &tm, name, "y");
    (tm, pane)
}

#[tokio::test]
async fn published_three_way_merge_matches_an_independent_manual_decision() {
    let mut authority = daemon();
    let client = daemon();
    let example = fs::read_to_string("examples/merge.orbmux/plugin/merge.lua").unwrap();
    let (tm, pane) = install(&authority, &client, &example, "workspace:Board", "writer");
    tm.shows(&pane, "merged missing r0");
    tm.shows(&pane, "manual missing r0");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "merged 0/0 r1");
    tm.shows(&pane, "manual 0/0 r1");
    authority.stop();
    tm.shows(&pane, "offline");
    tm.keys(&pane, &["l"]);
    tm.shows(&pane, "merged 1/0 r1 pending 1");
    tm.shows(&pane, "manual 1/0 r1 pending 1");
    tm.run(&["kill-pane", "-t", &pane]);

    authority.start();
    let (peer, mirror) = install(
        &authority,
        &authority,
        &example,
        "workspace:Board",
        "observer",
    );
    peer.shows(&mirror, "merged 0/0 r1");
    peer.shows(&mirror, "manual 0/0 r1");
    peer.keys(&mirror, &["r"]);
    peer.shows(&mirror, "merged 0/1 r2");
    peer.shows(&mirror, "manual 0/1 r2");

    let pane = launch(&client, &tm, "writer", "y");
    tm.shows(&pane, "merged 1/1 r3");
    tm.shows(&pane, "manual 1/0 r1 blocked");
    peer.shows(&mirror, "merged 1/1 r3");
    let work = pending(&client);
    assert_eq!(work.len(), 1);
    let id = work[0]["id"].as_str().unwrap();
    let review: Value =
        serde_json::from_slice(&control(&client, &["review", id, "writer.json"])).unwrap();
    assert_eq!(review["key"], "manual");
    assert_eq!(review["base"]["value"], json!({"left":0,"right":0}));
    assert_eq!(review["edits"][0]["value"], json!({"left":1,"right":0}));
    assert_eq!(review["remote"]["value"], json!({"left":0,"right":1}));
    let result = conflicts::resolve(&client, &review, "merge", r#"{"left":1,"right":1}"#);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    tm.shows(&pane, "manual 1/1 r3");
    peer.shows(&mirror, "manual 1/1 r3");
    assert!(pending(&client).is_empty());
    let observer = plug::config(&authority.dir);
    let merged = get(&observer, "merged").await;
    assert_eq!(merged["value"], json!({"left":1,"right":1}));
    assert_eq!(merged["revision"], 3);
    assert_eq!(merged["value"], get(&observer, "manual").await["value"]);
}

const POLICIES: &str = r#"
local db = orb.storage.daemon
orb.view.define("counters", function()
  local buf = orb.buf.get_or_create("policy", {editable=false})
  local keys = {"action","defer","delete","invalid","local","remote","timeout","winner"}
  local rows = {}
  assert(db.conflict_policy("local", "local"))
  assert(db.conflict_policy("remote", "remote"))
  assert(db.on_conflict(function(c)
    if c.key == "action" then
      orb.storage.daemon.set("leak", true, 0)
      return "unsafe"
    elseif c.key == "defer" then return nil
    elseif c.key == "delete" then return orb.storage.daemon.DELETE
    elseif c.key == "invalid" then return function() end
    elseif c.key == "timeout" then while true do end
    elseif c.key == "winner" and c.pending == 2 and c.base_revision == 0
      and c.remote_revision == 1 and c.local_value == "c" and c.remote_value == "d"
    then return false end
    return "unexpected"
  end))
  for _, key in ipairs(keys) do
    assert(db.watch(key, function(value, meta)
      rows[key] = tostring(value) .. " r" .. meta.revision .. " pending " .. meta.pending
    end))
  end
  for _, k in ipairs({"b","c","d"}) do
    orb.keymap.set(k, function()
      for _, key in ipairs(keys) do db.set(key, k, 0) end
    end, {buffer=buf, desc="Save"})
  end
  return buf, {regions=function(c)
    for i, key in ipairs(keys) do
      c:region(key, i, 1, c.width, 1)
      c:text(i, 1, key .. " " .. (rows[key] or "loading"))
    end
  end}
end)
"#;

#[tokio::test]
async fn explicit_policies_and_valid_results_progress_past_failing_daemon_scope_resolvers() {
    let mut authority = daemon();
    let client = daemon();
    let (tm, pane) = install(&authority, &client, POLICIES, "daemon", "writer");
    tm.shows(&pane, "winner nil r0 pending 0");
    authority.stop();
    tm.shows(&pane, "offline");
    tm.keys(&pane, &["b"]);
    tm.shows(&pane, "winner b r0 pending 1");
    tm.keys(&pane, &["c"]);
    tm.shows(&pane, "winner c r0 pending 2");
    tm.run(&["kill-pane", "-t", &pane]);
    let before = pending(&client);
    assert_eq!(before.len(), 8);

    authority.start();
    let (peer, mirror) = install(&authority, &authority, POLICIES, "daemon", "observer");
    peer.shows(&mirror, "winner nil r0 pending 0");
    peer.keys(&mirror, &["d"]);
    peer.shows(&mirror, "winner d r1 pending 0");

    // Reviewing the very same grant read-only cannot activate any choice.
    let pane = launch(&client, &tm, "writer", "r");
    tm.shows(&pane, "winner c r0 pending 2");
    tm.run(&["kill-pane", "-t", &pane]);
    assert_eq!(pending(&client), before);

    let pane = launch(&client, &tm, "writer", "y");
    tm.shows(&pane, "local c r2 pending 0");
    tm.shows(&pane, "remote d r1 pending 0");
    tm.shows(&pane, "delete nil r2 pending 0");
    tm.shows(&pane, "winner false r2 pending 0");
    let observer = plug::config(&authority.dir);
    assert_eq!(get(&observer, "delete").await["status"], "deleted");
    assert_eq!(get(&observer, "leak").await["status"], "missing");
    for key in ["action", "defer", "invalid", "timeout"] {
        tm.shows(&pane, &format!("{key} c r0 pending 2"));
        let remote = get(&observer, key).await;
        assert_eq!(remote["value"], "d");
        assert_eq!(remote["revision"], 1);
    }
    let unresolved = pending(&client);
    assert_eq!(unresolved.len(), 4);
    assert!(
        unresolved
            .iter()
            .all(|row| row["pending"] == 2 && row["blocked"] == "conflict")
    );
}
