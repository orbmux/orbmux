//! Exercise host-owned forms from a Lua home, with no native dashboard.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;
#[allow(dead_code)]
#[path = "common/native.rs"]
mod native;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use native::{session_named, until};
use serde_json::json;
use std::fs;
use tmux::Tmux;

fn open(orb: &Orb, script: &str) -> (Tmux, String) {
    let dir = plug::config(&orb.dir);
    fs::write(
        dir.join("init.lua"),
        r#"require("plug").dashboard({plugin="actions.lua",view="sessions"})"#,
    )
    .unwrap();
    fs::write(dir.join("plugin/actions.lua"), script).unwrap();
    let tm = plug::client(orb, &orb.dir);
    let pane = tm.dashboard(orb, &[]);
    (tm, pane)
}

#[test]
fn foreground_command_opens_the_session_form_without_a_default_dashboard() {
    let mut orb = Orb::new();
    orb.start();
    let (tm, pane) = open(
        &orb,
        r#"
        orb.ui.dashboard("sessions", function()
          return orb.buf.get_or_create("home", {editable=false, text="Actions only"})
        end)
        orb.command("AddSession", function() orb.dashboard.request("session.create") end)
    "#,
    );
    tm.shows(&pane, "Actions only");
    tm.command(&pane, "AddSession");
    tm.shows(&pane, "Session name");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Actions only");
    assert_eq!(orb.run(&["list-sessions"]).as_array().unwrap().len(), 1);
}

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/dashboard-actions.orbmux"
);

fn dashboard(orb: &Orb) -> (Tmux, String) {
    let source = fs::read_to_string(format!("{EXAMPLE}/plugin/actions.lua")).unwrap();
    let (tm, pane) = open(orb, &source);
    tm.shows(&pane, "Active · All sessions");
    tm.shows(&pane, "> Session  default");
    assert!(!tm.capture(&pane).contains("n new thread"));
    (tm, pane)
}

#[test]
fn create_and_rename_an_empty_workspace_and_session_then_compose_without_sending() {
    let mut orb = Orb::new();
    orb.start();
    let (tm, pane) = dashboard(&orb);
    tm.command(&pane, "NewWorkspace");
    tm.shows(&pane, "Workspace name");
    tm.keys(&pane, &["Studio", "Enter"]);
    tm.shows(&pane, "Active · Studio");
    tm.shows(&pane, "No rows");
    assert!(!tm.capture(&pane).contains("devbox/default"));
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "Session name");
    tm.keys(&pane, &["Inbox", "Enter"]);
    tm.shows(&pane, "Session  Inbox");
    let session = session_named(&orb, "Inbox");
    let id = session["session_id"].as_str().unwrap();
    tm.shows(&pane, &format!("Current  devbox/{id}"));
    tm.keys(&pane, &["k"]);
    tm.shows(&pane, "> Session  Inbox");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "Rename session");
    tm.keys(&pane, &["C-u", "Planning", "Enter"]);
    tm.shows(&pane, "> Session  Planning");
    assert_eq!(session_named(&orb, "Planning")["session_id"], id);
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "New thread / Planning");
    tm.shows(&pane, "Host · devbox");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "> Session  Planning");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
    tm.command(&pane, "RenameWorkspace");
    tm.shows(&pane, "Rename workspace");
    tm.keys(&pane, &["C-u", "Design", "Enter"]);
    tm.shows(&pane, "Active · Design");
    tm.shows(&pane, "Session  Planning");
    tm.keys(&pane, &["w"]);
    tm.shows(&pane, "All sessions");
    tm.keys(&pane, &["Home", "Enter"]);
    tm.shows(&pane, "Active · All sessions");
    tm.shows(&pane, "Session  default");
}

#[test]
fn membership_uses_the_bound_session_and_a_host_chooser() {
    let mut orb = Orb::new();
    orb.start();
    fs::write(orb.dir.join("workspaces.json"), r#"{"Studio":[]}"#).unwrap();
    let (tm, pane) = dashboard(&orb);
    tm.keys(&pane, &["m"]);
    tm.shows(&pane, "Workspaces");
    tm.keys(&pane, &["Home", "Down", "Down"]);
    tm.shows(&pane, "m add current session");
    tm.keys(&pane, &["m"]);
    tm.shows(&pane, "Active · Studio");
    tm.shows(&pane, "Session  default");
    let projects: serde_json::Value =
        serde_json::from_slice(&fs::read(orb.dir.join("workspaces.json")).unwrap()).unwrap();
    assert_eq!(projects["Studio"], json!(["devbox/default"]));
}

#[test]
fn prefix_mapping_needs_user_confirmation_to_enter_a_workspace() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/reports", "Reports"]);
    fs::write(
        orb.dir.join("workspaces.json"),
        r#"{"Studio":["devbox/reports"]}"#,
    )
    .unwrap();
    let mut source = fs::read_to_string(format!("{EXAMPLE}/plugin/actions.lua")).unwrap();
    source.push_str(
        r#"
        orb.keymap.set("<prefix>U", function()
          for _, row in ipairs(orb.dashboard.snapshot().workspaces) do
            if row.name == "Studio" then
              orb.dashboard.request("workspace.select", row)
              return
            end
          end
        end)
    "#,
    );
    let (tm, pane) = open(&orb, &source);
    tm.shows(&pane, "Active · All sessions");
    tm.keys(&pane, &["C-b", "U"]);
    tm.shows(&pane, "Switch workspace");
    tm.shows(&pane, "Studio");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Session  default");
    tm.keys(&pane, &["C-b", "U"]);
    tm.shows(&pane, "Switch workspace");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Active · Studio");
    tm.shows(&pane, "> Session  Reports");
    assert!(!tm.capture(&pane).contains("devbox/default"));
    tm.keys(&pane, &["o"]);
    tm.shows(&pane, "Current  devbox/reports");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
}

#[test]
fn rename_open_archive_and_restore_the_exact_thread_from_a_region() {
    let mut orb = Orb::new();
    orb.start();
    let (tm, pane) = dashboard(&orb);
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Thread   devbox/default");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "Rename thread");
    tm.keys(&pane, &["C-u", "Ticket", "Enter"]);
    tm.shows(&pane, "Ticket");
    assert_eq!(orb.run(&["status"])["summary"]["thread_name"], "Ticket");
    tm.keys(&pane, &["o"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> Thread   devbox/default");
    tm.keys(&pane, &["a"]);
    tm.shows(&pane, "Archive thread");
    assert_ne!(orb.run(&["status"])["summary"]["archived"], true);
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Active · All sessions");
    tm.keys(&pane, &["A"]);
    tm.shows(&pane, "Archived · All sessions");
    tm.shows(&pane, "Ticket");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Thread   devbox/default");
    tm.keys(&pane, &["r"]);
    tm.shows(&pane, "Restore thread");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "No rows");
    tm.keys(&pane, &["A"]);
    tm.shows(&pane, "Active · All sessions");
    tm.shows(&pane, "Ticket");
    assert_ne!(orb.run(&["status"])["summary"]["archived"], true);
}

#[test]
fn pair_picker_waits_for_the_operator_and_renders_private_titles_only_in_the_client() {
    let mut orb = Orb::new();
    orb.start();
    // The operator's title comes from the first line of a parked prompt.
    // Check both sides of the boundary on the same live row.
    let mut source = fs::read_to_string(format!("{EXAMPLE}/plugin/actions.lua")).unwrap();
    source.push_str(
        r#"
        orb.command("OpenNeutralTitle", function()
          for _, row in ipairs(orb.dashboard.snapshot().threads) do
            if row.thread_name == "Thread " .. row.thread_id:sub(1, 8) then
              orb.dashboard.request("thread.open", row)
              return
            end
          end
        end)
    "#,
    );
    let (tm, pane) = open(&orb, &source);
    tm.shows(&pane, "> Session  default");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "New thread / default");
    tm.keys(&pane, &["PRIVATE_TITLE_59", "F5"]);
    tm.shows(&pane, "Active · All sessions");
    tm.shows(&pane, "PRIVATE_TITLE_59");
    let rows = orb.run(&["list"]);
    let other = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["thread_name"] == "PRIVATE_TITLE_59")
        .unwrap();
    let id = other["thread_id"].as_str().unwrap();
    tm.command(&pane, "OpenNeutralTitle");
    tm.shows(&pane, "Enter send draft");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> Session  default");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Thread   devbox/");
    if !tm.capture(&pane).contains("> Thread   devbox/default") {
        tm.keys(&pane, &["j"]);
    }
    tm.shows(&pane, "> Thread   devbox/default");
    let before = orb.run(&["status"])["peers"].clone();
    tm.keys(&pane, &["p"]);
    tm.shows(&pane, "Pairs for devbox/default");
    tm.shows(&pane, id);
    assert_eq!(orb.run(&["status"])["peers"], before);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "> Thread   devbox/default");
    until(
        || orb.run(&["status"]),
        |s| {
            s["peers"]
                .as_array()
                .unwrap()
                .contains(&json!(format!("devbox/{id}")))
        },
    );
    tm.keys(&pane, &["p"]);
    tm.shows(&pane, "u unpair");
    tm.keys(&pane, &["u"]);
    tm.shows(&pane, "Active · All sessions");
    assert_eq!(orb.run(&["status"])["peers"], before);
}

#[test]
fn archive_review_and_cancel_first_deletion_leave_the_session_recoverable() {
    let mut orb = Orb::new();
    orb.start();
    let (tm, pane) = dashboard(&orb);
    tm.keys(&pane, &["a"]);
    tm.shows(&pane, "Archive session");
    tm.shows(&pane, "y confirm");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "> Session  default");
    tm.keys(&pane, &["a"]);
    tm.shows(&pane, "Archive session");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "No rows");
    tm.keys(&pane, &["A"]);
    tm.shows(&pane, "Archived · All sessions");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Session  default");
    tm.keys(&pane, &["d"]);
    tm.shows(&pane, "Delete session default on devbox?");
    tm.shows(&pane, "› Cancel");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "> Session  default");
    assert_eq!(orb.run(&["session", "devbox/default"])["archived"], true);
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    tm.keys(&pane, &["r"]);
    tm.shows(&pane, "Restore session");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "No rows");
    tm.keys(&pane, &["A"]);
    tm.shows(&pane, "Active · All sessions");
    tm.shows(&pane, "Thread   devbox/default");
}

#[test]
fn shipped_fixture_requests_a_composer_for_the_empty_session_on_the_chosen_host() {
    let orb = Orb::new();
    let report = orb.run(&[
        "plug",
        "test",
        EXAMPLE,
        "--dashboard",
        "sessions",
        "--fixture",
        &format!("{EXAMPLE}/compose.json"),
    ]);
    assert_eq!(report["kind"], "dashboard_action");
    assert_eq!(report["action"], "thread_create");
    assert_eq!(report["target"][0]["session_host"], "devbox");
    assert_eq!(report["target"][0]["session_id"], "empty");
    assert_eq!(report["target"][1]["host"], "buildbox");
}

#[test]
fn host_choice_is_independent_of_the_session_owner_when_ids_repeat() {
    let mut local = hosts::orb("devbox", &[]);
    let mut remote = hosts::orb("remote", &["devbox"]);
    hosts::link(&local, &remote);
    remote.start();
    local.start();
    let source = fs::read_to_string(format!("{EXAMPLE}/plugin/actions.lua")).unwrap();
    let (tm, pane) = open(&local, &source);
    tm.shows(&pane, "> Session  main  devbox/main");
    tm.shows(&pane, "Session  main  remote/main");
    tm.shows(&pane, "h host  devbox");
    tm.keys(&pane, &["h"]);
    tm.shows(&pane, "h host  remote");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "New thread / main");
    tm.shows(&pane, "Host · remote");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Current  devbox/main");
    assert_eq!(local.run(&["list"]).as_array().unwrap().len(), 2);
    assert_eq!(remote.run(&["list"]).as_array().unwrap().len(), 1);
    assert_eq!(remote.run(&["status"])["turns"], json!([]));
}
