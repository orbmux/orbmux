mod common;
#[allow(dead_code)]
#[path = "common/native.rs"]
mod native;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use native::Rig;
use std::fs;

fn profile(orb: &Orb, script: &str) {
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        include_str!("../examples/attachment/init.lua"),
    )
    .unwrap();
    fs::write(config.join("plugin/attach.lua"), script).unwrap();
}

const COUNTER: &str = r#"
local calls, last = 0, "none"
orb.on("OrbAttached", function(event)
  calls = calls + 1
  last = event.reason .. " " .. tostring(event.can_resume) .. " " .. tostring(event.waiting)
  -- Deliberately ask for a dashboard even when the snapshot is unavailable.
  if event.waiting ~= 0 then return "dashboard" end
  return "resume"
end)
orb.ui.statusline(function(counts, width)
  return "calls " .. calls .. " " .. last .. " width " .. width .. " waiting " .. counts.waiting_for_you
end)
"#;

fn rig(orb: &Orb) -> Rig {
    let rig = Rig::start(orb);
    for (name, dir) in [
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_DATA_HOME", "data"),
    ] {
        rig.terminals.run(&[
            "set-environment",
            "-g",
            name,
            orb.dir.join(dir).to_str().unwrap(),
        ]);
    }
    rig.server.run(&["set", "-g", "prefix", "C-a"]);
    rig.server.run(&["set", "-g", "@orbmux-key", "F2"]);
    rig.install();
    rig
}

// A new width forces the status line to read the Lua counter again.
fn check_counter(rig: &Rig, client: &native::Client<'_>, width: &str, expected: &str) {
    let tm = &rig.terminals;
    tm.run(&["resize-window", "-t", &client.pane, "-x", width]);
    tm.shows(&client.pane, &format!("calls {expected} width {width}"));
}

#[test]
fn decisions_belong_to_one_client_and_only_successful_foreground_transitions() {
    let mut orb = Orb::new();
    orb.start();
    profile(&orb, COUNTER);
    let rig = rig(&orb);
    let tm = &rig.terminals;
    tm.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        r#"sh -c 'echo edited > "$1"' editor"#,
    ]);
    rig.server.run(&["new-session", "-ds", "other", "/bin/sh"]);
    let a = rig.attach("plain");
    let b = rig.attach("other");
    let source = a.where_am_i();
    a.keys(&["C-a", "F2"]);
    a.show_all_threads();
    a.shows("calls 1 initial false 0");
    b.keys(&["C-a", "F2"]);
    b.show_all_threads();
    b.shows("calls 1 initial false 0");

    a.keys(&["Enter", "i", "C-g"]);
    a.shows("› edited");
    check_counter(&rig, &a, "104", "1 initial false 0");
    for (calls, prefix, width) in [(2, "C-a", "105"), (3, "C-x", "106")] {
        a.keys(&[prefix, "F2"]);
        a.at(&source);
        rig.server.run(&["set", "-g", "prefix", "C-x"]);
        a.keys(&["C-x", "F2"]);
        a.shows("› edited");
        check_counter(&rig, &a, width, &format!("{calls} tmux true 0"));
    }
    check_counter(&rig, &b, "108", "1 initial false 0");
    tm.command(&b.pane, "Plug reload");
    b.shows("calls 0 none");
    orb.stop();
    b.shows("Disconnected");
    orb.start();
    orb.run(&["rename-thread", "Reconnected"]);
    b.shows("Reconnected");
    a.shows("Reconnected");
    check_counter(&rig, &b, "109", "0 none");

    // Only the private server goes away. The terminal stays with the same client.
    rig.server.run(&["kill-server"]);
    a.keys(&["C-x", "F2"]);
    tm.shows(&a.pane, "the original tmux server has closed");
    check_counter(&rig, &a, "107", "3 tmux true 0");
    tm.shows(&a.pane, "› edited");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

fn waiting_thread(orb: &Orb, session: &str) -> String {
    let row = orb.run(&["park", "Review", "--session", session, "--name", "Review"]);
    let key = format!("devbox/{}", row["thread_id"].as_str().unwrap());
    orb.run(&["--thread", &key, "send"]);
    native::until(
        || orb.run(&["--thread", &key, "status"]),
        |s| s["summary"]["activity"] == "Checking fixtures",
    );
    key
}

#[test]
fn return_counts_only_the_focused_workspace_and_resumes_if_the_snapshot_fails() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/hidden", "Outside"]);
    let workspace = orb.dir.join("workspaces.json");
    let valid = r#"{"Focus":["devbox/default"]}"#;
    fs::write(&workspace, valid).unwrap();
    profile(&orb, COUNTER);
    let rig = rig(&orb);
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-a", "F2"]);
    client.shows("calls 1 initial false 0");
    client.keys(&["C-a", "w"]);
    client.shows("[2] Focus");
    client.keys(&["2"]);
    client.shows("Enter open");
    client.keys(&["Enter", "i"]);
    client.text("in progress");
    client.shows("› in progress");
    client.keys(&["C-a", "F2"]);
    client.at(&source);
    waiting_thread(&orb, "devbox/hidden");
    client.keys(&["C-a", "F2"]);
    client.shows("› in progress");
    check_counter(&rig, &client, "104", "2 tmux true 0");

    client.keys(&["C-a", "F2"]);
    client.at(&source);
    native::until(
        || rig.terminals.capture(&client.pane),
        |frame| !frame.contains("› in progress"),
    );
    fs::write(&workspace, "{").unwrap();
    client.keys(&["C-a", "F2"]);
    client.shows("› in progress");
    // Let refresh recover before reading the callback's recorded argument.
    fs::write(&workspace, valid).unwrap();
    check_counter(&rig, &client, "105", "3 tmux true nil");
    client.text("!");
    client.shows("› in progress!");
}

#[test]
fn example_uses_fresh_waiting_count_before_paint_and_resumes_the_exact_draft() {
    let mut orb = Orb::new();
    orb.start();
    profile(
        &orb,
        include_str!("../examples/attachment/plugin/attach.lua"),
    );
    let rig = rig(&orb);
    let tm = &rig.terminals;
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-a", "F2"]);
    client.show_all_threads();
    client.shows("Enter open");
    client.keys(&["C-a", "%"]);
    client.shows("▶ Pane 2");
    client.keys(&["Enter", "i"]);
    client.text("private reply");
    client.shows("› private reply");

    // Nothing to review yet. Return directly to the second pane.
    client.keys(&["C-a", "F2"]);
    client.at(&source);
    client.keys(&["C-a", "F2"]);
    client.shows("› private reply");
    client.shows("▶ Pane 2");
    client.keys(&["C-a", "F2"]);
    client.at(&source);

    let key = waiting_thread(&orb, "devbox/default");
    let pending = || orb.run(&["--thread", &key, "status"]);
    let before = pending();
    assert_eq!(before["summary"]["pending_request"]["kind"], "approval");
    client.at(&source);

    // A final capture would miss even a full frame of the suspended draft.
    let trace = orb.dir.join("frames");
    tm.run(&[
        "pipe-pane",
        "-t",
        &client.pane,
        &format!("cat > '{}'", trace.display()),
    ]);
    client.keys(&["C-a", "F2"]);
    let first = native::until(
        || {
            let output = fs::read_to_string(&trace).ok()?;
            let (_, rows) = output.split_once("\x1b[1;1H\x1b[2K")?;
            let (first, _) = rows.split_once("\x1b[?25")?;
            Some(first.to_owned())
        },
        Option::is_some,
    )
    .unwrap();
    tm.run(&["pipe-pane", "-t", &client.pane]);
    assert!(first.contains("Waiting for you"), "{first:?}");
    assert!(!first.contains("private reply"), "{first:?}");
    client.shows("Waiting for you");
    client.shows("Tab 2 ·");
    client.shows(":Tab resume");
    tm.command(&client.pane, "Tab rename inbox");
    client.shows("Tab 2 · inbox");
    tm.command(&client.pane, "Tab resume");
    client.shows("▶ Pane 2");
    client.shows("› private reply");
    client.text("!");
    client.shows("› private reply!");

    // Rename the target from its other pane without leaving the draft editor.
    client.keys(&["C-a", "Left"]);
    client.shows("▶ Pane 1");
    tm.command(&client.pane, "Tab rename work");
    client.shows("Tab 1 · work");
    client.keys(&["C-a", "Right"]);
    client.shows("▶ Pane 2");
    client.keys(&["C-a", "F2"]);
    client.at(&source);
    client.keys(&["C-a", "F2"]);
    client.shows("Tab 2 · inbox");
    client.shows("Waiting for you");
    tm.command(&client.pane, "Tab resume");
    client.shows("Tab 1 · work");
    client.shows("▶ Pane 2");
    client.shows("› private reply!");
    client.text("!");
    client.shows("› private reply!!");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
    let after = pending();
    assert_eq!(
        after["summary"]["pending_request"],
        before["summary"]["pending_request"]
    );
    assert_eq!(after["turns"], before["turns"]);
}

#[test]
fn explicit_and_dedicated_readers_bypass_policy_even_with_a_waiting_thread() {
    let mut orb = Orb::new();
    orb.start();
    profile(&orb, COUNTER);
    orb.run(&["create-session", "devbox/review", "Review queue"]);
    waiting_thread(&orb, "devbox/review");
    fs::write(orb.dir.join("last-session.json"), r#""devbox/default""#).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let explicit = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    let reader = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        env!("CARGO_BIN_EXE_orbmux"),
        "-c",
        orb.config.to_str().unwrap(),
        "tmux",
        "read",
        "devbox/default",
    ]);
    for pane in [explicit, reader] {
        tm.shows(&pane, "Write a prompt");
        tm.shows(&pane, "calls 0 none width 100 waiting 1");
    }
    let clean = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&clean, "Active sessions");
    assert!(!tm.capture(&clean).contains("calls "));
    tm.keys(&clean, &["Enter"]);
    tm.shows(&clean, "Enter open");
    assert!(!tm.capture(&clean).contains("Waiting for you"));
    // Choosing the dashboard explicitly must reveal work outside the saved session.
    let normal = tm.dashboard(&orb, &[]);
    tm.shows(&normal, "calls 1 initial false 1");
    tm.shows(&normal, "Waiting for you");
    tm.shows(&normal, "Review queue");
}

#[test]
fn named_layout_over_buffer_limit_resumes_draft_without_consuming_the_last_slot() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"
        require("plug").attach({script="attach.lua", layouts={
          inbox={columns={
            {name="projects", plugin="attach.lua", view="project"},
            {name="requests", plugin="attach.lua", view="pending"},
          }},
        }})
        "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/attach.lua"),
        r#"
        local next_id = 0
        orb.command("More", function()
          next_id = next_id + 1
          orb.view.open(orb.buf.get_or_create("slot " .. next_id))
        end)
        for _, name in ipairs({"project", "pending"}) do
          orb.ui.dashboard(name, function()
            return orb.buf.get_or_create(name, {editable=false, text="Mounted " .. name})
          end)
        end
        orb.on("OrbAttached", function(event)
          if event.can_resume then return {layout="inbox"} end
          return "resume"
        end)
        "#,
    )
    .unwrap();
    let rig = rig(&orb);
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-a", "F2"]);
    client.show_all_threads();
    client.shows("Enter open");
    // Closing a view keeps its document in this client's 64-buffer store.
    for index in 1..=63 {
        rig.terminals.command(&client.pane, "More");
        client.shows(&format!("slot {index} · attach.lua"));
        client.keys(&["q"]);
    }
    client.shows("Enter open");
    client.keys(&["Enter", "i"]);
    client.text("Draft at capacity");
    client.shows("› Draft at capacity");
    client.keys(&["C-a", "F2"]);
    client.at(&source);
    client.keys(&["C-a", "F2"]);
    client.shows("OrbAttached");
    client.shows("› Draft at capacity");
    client.text("!");
    client.shows("› Draft at capacity!");
    client.keys(&["F5"]);
    client.shows("Saved draft");
    rig.terminals.command(&client.pane, "More");
    client.shows("slot 64 · attach.lua");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn manual_resume_can_recover_the_editor_after_a_disconnect() {
    let mut orb = Orb::new();
    orb.start();
    profile(
        &orb,
        include_str!("../examples/attachment/plugin/attach.lua"),
    );
    let rig = rig(&orb);
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-a", "F2"]);
    client.show_all_threads();
    client.shows("Enter open");
    client.keys(&["Enter", "i"]);
    client.text("Offline draft");
    client.shows("› Offline draft");
    client.keys(&["C-a", "F2"]);
    client.at(&source);
    waiting_thread(&orb, "devbox/default");
    client.keys(&["C-a", "F2"]);
    client.shows(":Tab resume");
    orb.stop();
    client.shows("Disconnected");
    rig.terminals.command(&client.pane, "Tab resume");
    client.shows("› Offline draft");
    client.text("!");
    client.shows("› Offline draft!");
    orb.start();
    client.shows("› Offline draft!");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}
