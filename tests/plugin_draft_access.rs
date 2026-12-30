//! Exercise the private draft API through real host input and separate clients.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use serde_json::{Value, json};
use std::fs;
use tmux::Tmux;

const SCRIPT: &str = r#"
local remembered
local random, seed = math.random, math.randomseed
orb.command("FormatSelection", function()
  local d = assert(orb.draft.current())
  local a, b = d:selection()
  local text = assert(d:read(a,b))
  assert(d:replace(a, b, text:upper()))
  assert(not d:submit())
end)
orb.command("ReadOnly", function()
  local d = assert(orb.draft.current())
  -- The private VM must never expose Lua 5.1's shared process RNG.
  assert(random == nil and seed == nil)
  remembered = assert(d:read())
  assert(not d:replace(0,0,"unexpected"))
  assert(not d:submit())
end)
orb.command("InsertOnly", function()
  local d = assert(orb.draft.current())
  assert(not d:read() and not d:selection() and not d:submit())
  assert(d:insert(0, "blind "))
end)
orb.command("SendOnly", function()
  local d = assert(orb.draft.current())
  assert(not d:read() and not d:insert(0, "unexpected"))
  assert(d:submit())
end)
orb.command("PublicProbe", function()
  assert(not orb.draft.current() and not remembered)
  assert(random and seed)
  orb.ui.threads({title="No private access", filter=function() return true end})
end)
orb.command("Remember", function()
  remembered = assert(orb.draft.current()):read()
end)
orb.command("StorePrivate", function()
  local marker = assert(orb.draft.current()):read()
  local db = orb.storage
  assert(db.set("draft", marker).status == "rejected")
  assert(db.delete("details", 1).status == "rejected")
  assert(not db.watch(marker, function() error(marker) end))
  local value, meta = db.get("details")
  assert(value == nil and meta.status == "unavailable")
  orb.log.info(marker)
end)
orb.command("SaveDetails", function()
  assert(orb.storage.set("details", false).status == "committed")
  orb.ui.threads({title="Details saved", filter=function() return true end})
end)
orb.command("Expose", function()
  local d = assert(orb.draft.current())
  remembered = d:read()
  d:insert(0, "partial ")
  error(remembered)
end)
orb.command("Smuggle", function()
  orb.ui.threads({title=remembered, filter=function() return true end})
end)
orb.command("Broadcast", function()
  orb.emit("private.lua:Leak", {message=remembered})
end)
orb.command("Relay", function()
  orb.call("other", "receive", {message=remembered})
end)
orb.command("FailLater", function() error(remembered) end)
orb.on("ThreadSelected", function() assert(not orb.draft.current()) end)
orb.keymap.set("<prefix>U", "<cmd>FormatSelection<cr>")
"#;

fn setup() -> (Orb, Tmux, String) {
    let mut orb = Orb::new();
    orb.start();
    fs::write(plug::config(&orb.dir).join("plugin/private.lua"), SCRIPT).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "i compose");
    (orb, tm, pane)
}

fn command(tm: &Tmux, pane: &str, name: &str) {
    tm.keys(pane, &["C-o"]);
    tm.run(&["send-keys", "-t", pane, "-l", name]);
    tm.keys(pane, &["Enter"]);
}

fn grant(tm: &Tmux, pane: &str, ops: &str) {
    command(tm, pane, &format!("Plug draft private.lua {ops}"));
    tm.shows(pane, "Allow private draft access?");
    tm.shows(pane, "private.lua");
    tm.shows(pane, "sha256");
    tm.shows(pane, "devbox/default");
    tm.shows(pane, "y allow");
    tm.keys(pane, &["y"]);
    tm.shows(pane, "Draft access granted");
}

#[test]
fn with_draft_access_storage_and_messages_cannot_export_the_text() {
    let (orb, tm, pane) = setup();
    tm.command(&pane, "SaveDetails");
    tm.shows(&pane, "Details saved");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "i compose");
    let snapshot = || {
        let mut files = Vec::new();
        for plugin in fs::read_dir(orb.dir.join("data/orbmux/plugin-data")).unwrap() {
            for entry in fs::read_dir(plugin.unwrap().path()).unwrap() {
                let path = entry.unwrap().path();
                files.push((path.clone(), fs::read(path).unwrap()));
            }
        }
        files
    };
    let original = snapshot();
    assert_eq!(original.len(), 1);
    let marker = "DRAFT_NO_STORAGE_75";
    tm.keys(&pane, &["i", marker]);
    grant(&tm, &pane, "read");
    command(&tm, &pane, "StorePrivate");
    tm.shows(&pane, "Draft command complete");
    for action in ["Messages", "checkhealth"] {
        command(&tm, &pane, action);
        tm.shows(
            &pane,
            if action == "Messages" {
                "Messages"
            } else {
                ":StorePrivate · private.lua"
            },
        );
        assert!(!tm.capture(&pane).contains(marker));
        tm.keys(&pane, &["q"]);
        tm.shows(&pane, marker);
    }
    assert_eq!(snapshot(), original);
}

#[test]
fn checking_health_preserves_an_active_draft_grant_without_displaying_the_draft() {
    let (_orb, tm, pane) = setup();
    tm.keys(&pane, &["i", "DRAFT_HEALTH_SECRET"]);
    grant(&tm, &pane, "read");
    for action in ["checkhealth", "Plug health"] {
        command(&tm, &pane, action);
        tm.shows(&pane, ":ReadOnly · private.lua");
        assert!(!tm.capture(&pane).contains("DRAFT_HEALTH_SECRET"));
        tm.keys(&pane, &["q"]);
        tm.shows(&pane, "DRAFT_HEALTH_SECRET");
        command(&tm, &pane, "ReadOnly");
        tm.shows(&pane, "Draft command complete");
    }
}

#[test]
fn format_a_selection_and_revoke_edit_without_granting_send() {
    let (orb, tm, pane) = setup();
    tm.keys(
        &pane,
        &[
            "i", "α hello", "S-Left", "S-Left", "S-Left", "S-Left", "S-Left",
        ],
    );
    tm.shows(&pane, "› α hello");
    command(&tm, &pane, "FormatSelection");
    tm.shows(&pane, "No draft grant");
    grant(&tm, &pane, "read edit");
    command(&tm, &pane, "FormatSelection");
    tm.shows(&pane, "› α HELLO");
    tm.keys(&pane, &["C-z"]);
    tm.shows(&pane, "› α hello");
    command(&tm, &pane, "Plug undraft private.lua edit");
    tm.shows(&pane, "Draft access revoked");
    command(&tm, &pane, "ReadOnly");
    tm.shows(&pane, "Draft command complete");
    command(&tm, &pane, "FormatSelection");
    tm.shows(&pane, "Private draft callback failed");
    tm.shows(&pane, "› α hello");
    command(&tm, &pane, "Plug undraft private.lua");
    tm.shows(&pane, "Draft access revoked");
    command(&tm, &pane, "FormatSelection");
    tm.shows(&pane, "No draft grant");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn edit_alone_cannot_read_and_submit_alone_sends_the_exact_foreground_draft() {
    let (orb, tm, pane) = setup();
    tm.keys(&pane, &["i", "test"]);
    grant(&tm, &pane, "edit");
    command(&tm, &pane, "InsertOnly");
    tm.shows(&pane, "› blind test");
    tm.keys(&pane, &["C-u", "Open command session"]);
    grant(&tm, &pane, "submit");
    command(&tm, &pane, "SendOnly");
    tm.shows(&pane, "Turn finished");
    let status = orb.run(&["status"]);
    assert_eq!(status["turns"].as_array().unwrap().len(), 1);
    assert_eq!(status["turns"][0]["input"]["text"], "Open command session");
    tm.keys(&pane, &["i", "Resume command session", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.command(&pane, "Plug draft private.lua submit");
    tm.shows(&pane, "Allow private draft access?");
    tm.shows(&pane, "Reply · devbox/default");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Draft access granted");
    tm.command(&pane, "SendOnly");
    tm.shows(&pane, "│ Resume command session");
    let status = orb.run(&["status"]);
    assert_eq!(status["turns"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn callbacks_cannot_export_private_values_via_panels_errors_events_or_later_calls() {
    use tokio::io::{AsyncBufReadExt, BufReader};

    let (orb, tm, pane) = setup();
    let marker = "DRAFT_SECRET_58";
    tm.keys(&pane, &["i", marker]);
    grant(&tm, &pane, "read edit");
    for name in ["Expose", "FailLater", "Smuggle", "Broadcast", "Relay"] {
        command(&tm, &pane, name);
        tm.shows(&pane, "Private draft callback failed");
        let frame = tm.capture(&pane);
        assert_eq!(frame.matches(marker).count(), 1, "{frame}");
        assert!(!frame.contains("partial "));
        command(&tm, &pane, "Remember");
        tm.shows(&pane, "Draft command complete");
    }
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i compose");
    tm.command(&pane, "PublicProbe");
    tm.shows(&pane, "No private access");
    assert!(!tm.capture(&pane).contains(marker));
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "git version");
    assert!(!tm.capture(&pane).contains(marker));
    assert!(!orb.run(&["status"]).to_string().contains(marker));

    // Inspect the same snapshot consumed by examples/notify_waiting.py.
    let mut events = tokio::process::Command::from(orb.command())
        .args(["events", "subscribe", "--snapshot", "--format", "jsonl"])
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(events.stdout.take().unwrap()).lines();
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), lines.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    events.kill().await.unwrap();
    assert!(frame.contains("devbox/default"));
    assert!(!frame.contains(marker));
}

#[test]
fn revoking_before_a_send_completes_cancels_the_pending_command() {
    let (orb, tm, pane) = setup();
    tm.keys(&pane, &["i", "Open command session"]);
    grant(&tm, &pane, "submit");
    // Queue revocation in the same terminal input as the command, before
    // the worker can return both the callback and its source verification.
    tm.keys(
        &pane,
        &[
            "C-o",
            "SendOnly",
            "Enter",
            "C-o",
            "Plug undraft private.lua",
            "Enter",
        ],
    );
    tm.shows(&pane, "Draft access revoked");
    command(&tm, &pane, "SendOnly");
    tm.shows(&pane, "No draft grant");
    tm.shows(&pane, "› Open command session");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn pending_approval_and_answer_require_operator_decisions() {
    let mut orb = Orb::new();
    let mut cfg: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    cfg["provider"] = json!("codex");
    cfg["worker"] = json!([
        "python3",
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/codex_stdio.py")
    ]);
    fs::write(&orb.config, cfg.to_string()).unwrap();
    orb.start();
    fs::write(plug::config(&orb.dir).join("plugin/private.lua"), SCRIPT).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["i", "Permission scope"]);
    grant(&tm, &pane, "submit");
    command(&tm, &pane, "SendOnly");
    tm.shows(&pane, "Which suite?");
    tm.keys(&pane, &["i", "local answer"]);
    command(&tm, &pane, "Plug draft private.lua submit");
    tm.shows(&pane, "Host action required");
    tm.shows(&pane, "› local answer");
    grant(&tm, &pane, "read edit");
    command(&tm, &pane, "SendOnly");
    tm.shows(&pane, "Private draft callback failed");
    assert_eq!(orb.run(&["status"])["summary"]["pending_request"]["id"], -4);
    tm.keys(&pane, &["C-u", "unit", "Enter"]);
    tm.shows(&pane, "1 Allow once");
    let before = orb.run(&["status"]);
    tm.command(&pane, "Plug draft private.lua submit");
    tm.shows(&pane, "Open a draft");
    assert_eq!(
        orb.run(&["status"])["summary"]["pending_request"],
        before["summary"]["pending_request"]
    );
}

#[test]
fn shipped_formatter_works_from_a_prefix_and_loses_access_on_reload_or_editor_handoff() {
    let mut orb = Orb::new();
    orb.start();
    let home = plug::config(&orb.dir);
    fs::write(
        home.join("plugin/format.lua"),
        format!(
            "{}\n{}",
            include_str!("../examples/draft-format.orbmux/plugin/format.lua"),
            r#"orb.keymap.set("<prefix>U", "<cmd>FormatDraft<cr>")"#
        ),
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    tm.run(&["set-environment", "-g", "EDITOR", "true"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["i", "hello"]);
    for key in ["reload", "editor", "revoke"] {
        command(&tm, &pane, "Plug draft format.lua read edit");
        tm.shows(&pane, "y allow");
        tm.keys(&pane, &["y"]);
        tm.shows(&pane, "Draft access granted");
        tm.keys(&pane, &["C-a", "U"]);
        tm.shows(&pane, "› HELLO");
        tm.keys(&pane, &["C-z"]);
        tm.shows(&pane, "› hello");
        match key {
            "reload" => {
                command(&tm, &pane, "Plug reload");
                tm.shows(&pane, "Reloaded");
            }
            "editor" => tm.keys(&pane, &["C-g"]),
            _ => {
                command(&tm, &pane, "Plug undraft format.lua");
                tm.shows(&pane, "Draft access revoked");
            }
        }
        command(&tm, &pane, "FormatDraft");
        tm.shows(&pane, "No draft grant");
        tm.shows(&pane, "› hello");
    }
}

#[test]
fn background_input_cannot_run_a_granted_send() {
    let (orb, tm, pane) = setup();
    tm.keys(&pane, &["i", "Open command session"]);
    grant(&tm, &pane, "submit");
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[O"]);
    command(&tm, &pane, "SendOnly");
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[I"]);
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "› Open command session!");
}

#[test]
fn restoring_an_archived_session_does_not_restore_draft_access() {
    let (orb, tm, _) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n", "note"]);
    tm.shows(&pane, "› note");
    grant(&tm, &pane, "edit");
    orb.run(&["archive-session", "devbox/default"]);
    command(&tm, &pane, "InsertOnly");
    tm.shows(&pane, "Original session unavailable");
    orb.run(&["restore-session", "devbox/default"]);
    command(&tm, &pane, "InsertOnly");
    tm.shows(&pane, "No draft grant");
    tm.shows(&pane, "› note");
}
