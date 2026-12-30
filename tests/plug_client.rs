mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
const WAITING: &str = include_str!("../examples/waiting.orbmux/plugin/waiting.lua");
const TEAM: &str = include_str!("../examples/team.orbmux/plugin/team.lua");
const STATUSLINE: &str = include_str!("../examples/statusline.orbmux/plugin/statusline.lua");
const FINDER: &str = include_str!("../examples/finder.orbmux/plugin/finder.lua");

fn personal(orb: &Orb, script: &str) {
    fs::write(plug::config(&orb.dir).join("plugin/waiting.lua"), script).unwrap();
}

#[test]
fn callback_health_survives_dismissal_and_clears_after_repair_at_50_columns() {
    let mut orb = Orb::new();
    orb.start();
    let scripts = plug::config(&orb.dir).join("plugin");
    let finder = scripts.join("finder.lua");
    let statusline = scripts.join("statusline.lua");
    fs::write(
        &finder,
        FINDER.replace("query = query:lower()", "error('finder broke')"),
    )
    .unwrap();
    fs::write(
        &statusline,
        STATUSLINE.replace(
            "local working, waiting = counts.working, counts.waiting_for_you",
            "error('formatter broke')",
        ),
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.run(&["resize-window", "-t", &pane, "-x", "50", "-y", "32"]);
    tm.keys(&pane, &["i", "private draft", "F5"]);
    tm.shows(&pane, "private draft");
    tm.shows(&pane, "Status line error");
    for _ in 0..2 {
        tm.command(&pane, "Find");
        tm.shows(&pane, "thread_picker.items");
        tm.keys(&pane, &["Escape"]);
        tm.shows(&pane, "private draft");
    }

    tm.command(&pane, "Plug health");
    tm.shows(&pane, "git version");
    let health = tm.capture(&pane);
    for text in [
        "finder.lua · thread_picker.items",
        "plugin/finder.lua:15",
        "finder broke",
        "statusline.lua · statusline",
        "plugin/statusline.lua:4",
        "formatter broke",
    ] {
        assert_eq!(health.matches(text).count(), 1, "{health}");
    }
    assert!(!health.contains("private draft"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "private draft");

    fs::write(finder, FINDER).unwrap();
    fs::write(statusline, STATUSLINE).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "0 working · 0 waiting");
    tm.command(&pane, "Find");
    tm.shows(&pane, "default · devbox");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "private draft");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "git version");
    let repaired = tm.capture(&pane);
    assert!(
        !repaired.contains("broke") && !repaired.contains("Callback errors"),
        "{repaired}"
    );
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "private draft");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn statusline_counts_by_workspace_and_resizes_without_answering_an_approval() {
    let mut orb = hosts::orb("laptop", &[]);
    orb.start();
    fs::write(orb.dir.join("work/step-approval"), "").unwrap();
    orb.run(&["say", "Run the callback check"]);
    fs::write(orb.dir.join("workspaces.json"), r#"{"Empty":[]}"#).unwrap();
    personal(&orb, STATUSLINE);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "laptop/main"]);
    tm.shows(&pane, "Permission requested");
    tm.shows(&pane, "0 working · 1 waiting");
    let before = orb.run(&["status"]);

    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "Pane 2");
    tm.keys(&pane, &["C-b", "w"]);
    tm.shows(&pane, "Empty");
    tm.keys(&pane, &["2"]);
    tm.shows(&pane, "0 working · 0 waiting");
    tm.shows(&pane, "0 working · 1 waiting");
    let frame = tm.capture(&pane);
    let line = frame.lines().last().unwrap();
    assert_eq!(
        line.split('│').map(str::trim).collect::<Vec<_>>(),
        ["0 working · 1 waiting", "0 working · 0 waiting"]
    );
    tm.keys(&pane, &["C-b", "x", "y"]);
    tm.shows(&pane, "Permission requested");
    tm.run(&["resize-window", "-t", &pane, "-x", "16", "-y", "16"]);
    tm.shows(&pane, "W0 ?1");
    tm.run(&["resize-window", "-t", &pane, "-x", "100", "-y", "32"]);
    tm.shows(&pane, "0 working · 1 waiting");
    tm.command(&pane, "Counts");
    tm.shows(&pane, "Online threads");
    tm.shows(&pane, "0 working  1 waiting");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "0 working · 1 waiting");
    let after = orb.run(&["status"]);
    assert_eq!(
        after["summary"]["pending_request"],
        before["summary"]["pending_request"]
    );
    assert_eq!(after["turns"], before["turns"]);
}

#[test]
fn statusline_uses_cell_width_inside_each_split_without_changing_tmux() {
    let mut orb = Orb::new();
    orb.start();
    personal(
        &orb,
        r#"
        orb.ui.statusline(function(_, width)
          return width .. ":" .. string.rep("界", width)
        end)
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let status = || tm.run(&["show-options", "-gv", "status-right"]);
    let original = status();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "100:界");
    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "50:界");
    tm.shows(&pane, "49:界");
    let frame = tm.capture(&pane);
    let (left, right) = frame.lines().last().unwrap().split_once('│').unwrap();
    assert_eq!(left, format!("50:{}…", "界".repeat(23)));
    assert_eq!(right.trim_start(), format!("49:{}…", "界".repeat(22)));
    assert_eq!(status(), original);
}

#[test]
fn statusline_follows_remote_activity_archive_and_reconnect() {
    let mut orb = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&orb, &dev);
    dev.start();
    orb.start();
    personal(&orb, STATUSLINE);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "0 working · 0 waiting");
    dev.run(&["say", "Run the callback check"]);
    tm.shows(&pane, "1 working · 0 waiting");
    fs::write(dev.dir.join("work/step-approval"), "").unwrap();
    tm.shows(&pane, "0 working · 1 waiting");
    dev.run(&["archive-thread"]);
    tm.shows(&pane, "0 working · 0 waiting");
    dev.run(&["restore-thread"]);
    tm.shows(&pane, "0 working · 1 waiting");
    dev.stop();
    tm.shows(&pane, "offline");
    tm.shows(&pane, "0 working · 0 waiting");
    dev.start();
    dev.run(&["say", "Permission scope"]);
    tm.shows(&pane, "0 working · 1 waiting");
}

#[test]
fn statusline_timeout_and_reload_preserve_reader_input() {
    let mut orb = Orb::new();
    orb.start();
    personal(
        &orb,
        r#"
        orb.ui.statusline(function(_, width)
          if width < 50 then while true do end end
          return "Original formatter"
        end)
        orb.command("AfterTimeout", function()
          orb.ui.threads({title="Still responsive", filter=function() return true end})
        end)
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Original formatter");
    tm.run(&["resize-window", "-t", &pane, "-x", "40", "-y", "20"]);
    tm.keys(&pane, &["i", "private draft", "F5"]);
    tm.shows(&pane, "private draft");
    tm.shows(&pane, "Status line error");
    tm.command(&pane, "AfterTimeout");
    tm.shows(&pane, "Still responsive");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "private draft");
    personal(
        &orb,
        r#"orb.ui.statusline(function() return "Replacement" end)"#,
    );
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Replacement");
    assert!(!tm.capture(&pane).contains("Original formatter"));
    personal(&orb, "");
    // Let the command line replace the first reload's notice before waiting again.
    tm.keys(&pane, &[":Plug reload"]);
    tm.shows(&pane, ":Plug reload");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Reloaded");
    tm.shows(&pane, "private draft");
    assert!(!tm.capture(&pane).contains("Replacement"));
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

fn assert_no_team_created(orb: &Orb, threads: usize) {
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), threads);
    let state = orb.run(&["status"]);
    assert_eq!(state["peers"], serde_json::json!([]));
    assert_eq!(state["turns"], serde_json::json!([]));
    assert!(state["active"].is_null());
}

#[test]
fn team_preview_from_the_palette_preserves_the_reader_and_never_launches() {
    let mut orb = hosts::orb("laptop", &[]);
    orb.start();
    let sessions = orb.run(&["list-sessions"]);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "laptop/main"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "private draft", "F5"]);
    tm.shows(&pane, "private draft");
    fs::write(plug::config(&orb.dir).join("plugin/team.lua"), TEAM).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Commands");
    tm.keys(&pane, &["team"]);
    tm.shows(&pane, "› :Team");
    tm.shows(&pane, "team.lua");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Team preview");
    tm.shows(&pane, "Session · main (laptop/main)");
    tm.shows(&pane, "Developer ↔ Reviewer");
    tm.shows(&pane, "Fix the retry bug and add a regression test.");
    tm.shows(
        &pane,
        "Check that retrying the same request creates only one thread.",
    );
    // A direct reader can load its first plugin before the first host refresh.
    tm.shows(&pane, "Provider · Codex (default)");
    let frame = tm.capture(&pane);
    assert_eq!(frame.matches("Host · laptop").count(), 2, "{frame}");
    assert_eq!(frame.matches("Provider · Codex").count(), 2, "{frame}");
    assert!(!frame.contains("private draft"));
    assert_no_team_created(&orb, 1);
    tm.keys(&pane, &["Enter", "y", "F5", "Escape"]);
    tm.shows(&pane, "private draft");
    assert_eq!(orb.run(&["list-sessions"]), sessions);
    assert_no_team_created(&orb, 1);
}

#[test]
fn team_preview_tracks_the_selected_host_without_substituting_a_local_agent() {
    let mut orb = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("buildbox", &["laptop"]);
    hosts::link(&orb, &dev);
    dev.start();
    orb.start();
    let script = TEAM
        .replace("-- host =", "host =")
        .replace("-- provider =", "provider =");
    fs::write(plug::config(&orb.dir).join("plugin/team.lua"), script).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "buildbox / main");
    tm.command(&pane, "Team");
    tm.shows(&pane, "Team preview");
    tm.shows(&pane, "Host · buildbox");
    tm.shows(&pane, "Provider · Pi");
    tm.shows(&pane, "Provider · Codex");
    assert_no_team_created(&orb, 2);
    assert_no_team_created(&dev, 1);
    dev.stop();
    tm.shows(&pane, "buildbox (unavailable)");
    tm.keys(&pane, &["Enter", "Escape"]);
    tm.shows(&pane, "offline");
    tm.command(&pane, "Team");
    tm.shows(&pane, "buildbox (unavailable)");
    dev.start();
    tm.shows(&pane, "buildbox (online)");
    tm.run(&["resize-window", "-t", &pane, "-x", "26", "-y", "9"]);
    tm.keys(&pane, &["End"]);
    tm.shows(&pane, "one thread.");
    tm.keys(&pane, &["q"]);
    tm.run(&["resize-window", "-t", &pane, "-x", "100", "-y", "32"]);
    tm.shows(&pane, "buildbox / main");
    assert_no_team_created(&orb, 2);
    assert_no_team_created(&dev, 1);
}

#[test]
fn team_preview_from_a_mapping_never_borrows_a_host_default_or_a_hidden_session() {
    let mut orb = hosts::orb("laptop", &[]);
    orb.start();
    let sessions = orb.run(&["list-sessions"]);
    fs::write(orb.dir.join("workspaces.json"), r#"{"Empty":[]}"#).unwrap();
    fs::write(
        plug::config(&orb.dir).join("plugin/team.lua"),
        r#"
        orb.keymap.set("<prefix>T", function()
          orb.team.preview({
            developer = { work = "Fix" },
            reviewer = { host = "missing", work = "Check" },
          })
        end)
        "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] main");
    tm.keys(&pane, &["C-b", "T"]);
    tm.shows(&pane, "Host · missing (unavailable)");
    tm.shows(&pane, "Provider · host default unknown");
    tm.keys(&pane, &["q", "C-b", "w"]);
    tm.shows(&pane, "Empty");
    tm.keys(&pane, &["2", "C-b", "T"]);
    tm.shows(&pane, "Select a session to preview a team");
    assert!(!tm.capture(&pane).contains("laptop/main"));
    assert_eq!(orb.run(&["list-sessions"]), sessions);
    assert_no_team_created(&orb, 1);
}

#[test]
fn thread_new_opens_the_same_empty_composer_as_the_prefix_in_clean_mode() {
    let mut orb = Orb::new();
    orb.start();
    let sessions = orb.run(&["list-sessions"]);
    let threads = orb.run(&["list"]);
    let unchanged = || {
        assert_eq!(orb.run(&["list-sessions"]), sessions);
        assert_eq!(orb.run(&["list"]), threads);
        assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
        assert!(!orb.dir.join("launches").exists());
    };
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set-environment", "-gu", "NO_COLOR"]);
    let pane = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&pane, "[0] default");
    assert!(!tm.capture(&pane).contains('⣿'));
    tm.keys(&pane, &["C-b", "c"]);
    tm.shows(&pane, "New thread / default");
    let original = tm.capture(&pane);
    assert!(original.contains("⣿⣿"), "{original}");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &[":ThreadN", "Tab"]);
    tm.shows(&pane, ":ThreadNew");
    assert!(!tm.capture(&pane).contains('⣿'));
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "New thread / default");
    assert_eq!(tm.capture(&pane), original);
    tm.shows(&pane, "Host · devbox");
    tm.shows(&pane, "F2 provider");
    unchanged();
    tm.keys(&pane, &["unsent :ThreadNew", "Escape"]);
    tm.shows(&pane, "[0] default");
    unchanged();
    tm.command(&pane, "Commands");
    tm.keys(&pane, &["threadnew"]);
    tm.shows(&pane, "› :ThreadNew");
    tm.shows(&pane, "Ctrl+b c");
    assert!(!tm.capture(&pane).contains('⣿'));
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "New thread / default");
    unchanged();
    tm.keys(&pane, &["park this", "F5"]);
    tm.shows(&pane, "Active sessions");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "park this");
    tm.shows(&pane, "n new thread");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 2);
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn plugin_title_unchanged_rename_form_cannot_republish_a_stale_draft() {
    let mut orb = Orb::new();
    orb.start();
    fs::write(plug::config(&orb.dir).join("plugin/finder.lua"), FINDER).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "ThreadNew");
    tm.shows(&pane, "New thread / default");
    tm.keys(&pane, &["PRIVATE_TITLE", "F5"]);
    tm.shows_row(&pane, "PRIVATE_TITLE Parked");
    tm.keys(&pane, &["C-b", ","]);
    tm.shows(&pane, "Rename thread");
    tm.shows(&pane, "› PRIVATE_TITLE");

    let rows = orb.run(&["list"]);
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["thread_name"] == "PRIVATE_TITLE")
        .unwrap();
    let key = format!("devbox/{}", row["thread_id"].as_str().unwrap());
    orb.run(&["--thread", &key, "rename-thread", "Shared"]);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Find");
    tm.shows(&pane, "1 / 2");
    let frame = tm.capture(&pane);
    assert!(!frame.contains("PRIVATE_TITLE"), "{frame}");
    assert!(frame.contains("Shared · devbox"), "{frame}");
}

#[test]
fn plugin_title_stays_private_across_reload_and_send_until_renamed() {
    let mut orb = Orb::new();
    orb.start();
    fs::write(plug::config(&orb.dir).join("plugin/finder.lua"), FINDER).unwrap();
    personal(
        &orb,
        r#"
        local event = "None"
        orb.on("ThreadEnter", function(t) event = "Entered " .. t.thread_name end)
        orb.on("ThreadStatusChanged", function(t)
            if t.status == "turn_finished" then event = "Finished " .. t.thread_name end
        end)
        orb.command("Seen", function()
            orb.ui.threads({title = event, filter = function(t)
                return t.thread_id ~= "default" and t.thread_name == "Thread " .. t.thread_id:sub(1, 8)
            end})
        end)
        "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "ThreadNew");
    tm.shows(&pane, "New thread / default");
    tm.keys(&pane, &["SYNTHETIC_38", "F5"]);
    tm.shows_row(&pane, "SYNTHETIC_38 Parked");
    let rows = orb.run(&["list"]);
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["thread_name"] == "SYNTHETIC_38")
        .unwrap();
    let id = row["thread_id"].as_str().unwrap();
    let key = format!("devbox/{id}");
    let label = format!("Thread {:.8}", id);
    for reload in [false, true] {
        if reload {
            tm.command(&pane, "Plug reload");
            tm.shows(&pane, "Reloaded");
        }
        tm.command(&pane, "Find");
        tm.shows(&pane, "1 / 2");
        let frame = tm.capture(&pane);
        assert!(!frame.contains("SYNTHETIC_38"), "{frame}");
        tm.keys(&pane, &[&id[..8]]);
        tm.shows(&pane, &format!("› {label} · devbox"));
        tm.keys(&pane, &["Enter"]);
        tm.shows(&pane, "SYNTHETIC_38 / default");
        tm.shows(&pane, "Enter send draft");
        tm.command(&pane, "Seen");
        tm.shows(&pane, &format!("Entered {label} · 1"));
        tm.shows(&pane, &key);
        tm.keys(&pane, &["q", "BSpace"]);
        tm.shows_row(&pane, "SYNTHETIC_38 Parked");
    }
    let parked = orb.run(&["--thread", &key, "status"]);
    assert_eq!(parked["draft"], "SYNTHETIC_38");
    assert_eq!(parked["turns"], serde_json::json!([]));

    // Replace the saved prompt without changing the original generated title.
    orb.stop();
    let path = orb.dir.join("state.json");
    let mut saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    saved["threads"][&key]["draft"] = serde_json::json!("Open command session");
    fs::write(path, saved.to_string()).unwrap();
    orb.start();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows_row(&pane, "SYNTHETIC_38 Parked");
    tm.command(&pane, "Seen");
    tm.shows(&pane, "None · 1");
    tm.keys(&pane, &["q"]);
    orb.run(&["--thread", &key, "send"]);
    tm.shows_row(&pane, "SYNTHETIC_38 Turn finished");
    tm.command(&pane, "Seen");
    tm.shows(&pane, &format!("Finished {label} · 1"));
    tm.keys(&pane, &["q"]);
    orb.run(&["--thread", &key, "rename-thread", "Public title"]);
    tm.shows_row(&pane, "Public title Turn finished");
    tm.command(&pane, "Find");
    tm.shows(&pane, "Public title · devbox");
}

#[test]
fn f3_leaves_the_prompt_in_the_composer_and_ctrl_g_edits_without_sending() {
    let mut orb = Orb::new();
    orb.start();
    let threads = orb.run(&["list"]);
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        r#"sh -c 'echo Checklist >> "$1"' editor"#,
    ]);
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["?"]);
    tm.shows(&pane, "Ctrl+G edit prompt");
    assert!(!tm.capture(&pane).contains("F3"));
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "ThreadNew");
    tm.shows(&pane, "New thread / default");
    tm.shows(&pane, "Ctrl+G editor");
    assert!(!tm.capture(&pane).contains("F3"));
    tm.keys(&pane, &["Build docs", "F3", " now"]);
    tm.shows(&pane, "› Build docs now");
    tm.keys(&pane, &["C-g"]);
    tm.shows(&pane, "Checklist");
    tm.shows(&pane, "› Build docs now");
    assert_eq!(orb.run(&["list"]), threads);
    let launches = orb.dir.join("launches");
    assert!(!launches.exists());

    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Proceed?");
    let launch: serde_json::Value = serde_json::from_slice(&fs::read(launches).unwrap()).unwrap();
    assert_eq!(launch[1], "Build docs now\nChecklist");
    let state = orb.run(&["--thread", launch[0].as_str().unwrap(), "status"]);
    assert_eq!(state["turns"].as_array().unwrap().len(), 1);
    fs::write(orb.dir.join("finish"), "").unwrap();
}

#[test]
fn prompt_pastes_literally_and_parks_on_the_chosen_host_without_sending() {
    let mut orb = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&orb, &dev);
    dev.start();
    orb.start();
    let threads = orb.run(&["list"]);
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set-environment", "-gu", "NO_COLOR"]);
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "ThreadNew");
    tm.shows(&pane, "New thread / main");
    tm.shows(&pane, "⣿⣿");

    // tmux paste-buffer can rewrite ESC. Send the exact bracketed terminal input.
    let paste = "Inspect docs\r\n:ThreadNew\rdd \x1b[2J<F5>";
    let paste = format!("\x1b[200~{paste}\x1b[201~");
    tm.run(&["send-keys", "-t", &pane, "-l", &paste]);
    tm.shows(&pane, "<F5>");
    let edited = tm.capture(&pane);
    assert!(
        edited.contains("Inspect docs") && edited.contains(":ThreadNew"),
        "{edited}"
    );
    assert!(!edited.contains('⣿'));
    tm.keys(&pane, &["C-u"]);
    tm.shows(&pane, "⣿⣿");
    let empty = tm.capture(&pane);
    for line in ["Inspect docs", ":ThreadNew", "<F5>"] {
        assert!(!empty.contains(line), "{empty}");
    }
    tm.run(&["send-keys", "-t", &pane, "-l", &paste]);
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "<F5>!");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "Run this thread on");
    assert!(!tm.capture(&pane).contains('⣿'));
    tm.keys(&pane, &["Down"]);
    tm.shows(&pane, "› devbox");
    assert_eq!(orb.run(&["list"]), threads);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "n new thread");
    tm.shows(&pane, "Inspect docs");
    let rows = dev.run(&["list"]);
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["thread_name"] == "Inspect docs")
        .unwrap();
    let key = format!("devbox/{}", row["thread_id"].as_str().unwrap());
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Enter send draft");
    tm.shows(&pane, "<F5>!");
    let parked = dev.run(&["--thread", &key, "status"]);
    assert_eq!(parked["draft"], "Inspect docs\n:ThreadNew\ndd \x1b[2J<F5>!");
    assert_eq!(parked["turns"], serde_json::json!([]));
    assert!(!dev.dir.join("work/processes").exists());
}

#[test]
fn f3_keeps_the_command_picker_open_without_running_a_command() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Open command session"]);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["/comm", "F3", "ands"]);
    tm.shows(&pane, "› /commands");
    tm.shows(&pane, "Tab complete");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i or Enter to reply");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn prompt_keeps_the_caret_in_the_last_row_when_a_notice_is_pending() {
    use std::time::{Duration, Instant};

    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n", "draft"]);
    tm.shows(&pane, "› draft");
    tm.run(&["resize-window", "-t", &pane, "-x", "40", "-y", "6"]);
    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "Pane too small to split");
    tm.run(&["resize-window", "-t", &pane, "-x", "24", "-y", "1"]);
    tm.keys(&pane, &["C-b", "%"]);
    // tmux can briefly show the old cursor while the client reflows.
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let frame = tm.capture(&pane);
        let cursor = tm.run(&[
            "display-message",
            "-p",
            "-t",
            &pane,
            "#{cursor_flag} #{cursor_y} #{cursor_x}",
        ]);
        if frame == "› draft" && cursor == "1 0 7" {
            break;
        }
        assert!(Instant::now() < deadline, "{frame:?}, cursor {cursor}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn thread_new_from_lua_preserves_the_reader_and_agent_while_choosing_a_host() {
    let mut orb = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&orb, &dev);
    dev.start();
    orb.start();
    orb.run(&["say", "Permission scope"]);
    personal(
        &orb,
        include_str!("../examples/compose.orbmux/plugin/compose.lua"),
    );
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-g"]);
    let pane = tm.dashboard(&orb, &["--thread", "laptop/main"]);
    tm.shows(&pane, "Which suite?");
    tm.keys(&pane, &["i", "unsent answer", "F5"]);
    tm.shows(&pane, "unsent answer");
    let before = orb.run(&["status"]);
    assert!(before["active"]["id"].is_string());
    assert!(!before["summary"]["pending_request"].is_null());
    let sessions = orb.run(&["list-sessions"]);
    let threads = orb.run(&["list"]);
    let unchanged = || {
        let current = orb.run(&["status"]);
        assert_eq!(current["active"]["id"], before["active"]["id"]);
        assert_eq!(
            current["summary"]["pending_request"],
            before["summary"]["pending_request"]
        );
        assert_eq!(current["turns"], before["turns"]);
        assert_eq!(orb.run(&["list-sessions"]), sessions);
        assert_eq!(orb.run(&["list"]), threads);
        assert_eq!(dev.run(&["status"])["turns"], serde_json::json!([]));
    };
    tm.command(&pane, "Draft");
    tm.shows(&pane, "New thread / main");
    tm.shows(&pane, "Provider · execution host default");
    tm.shows(&pane, "Host · Choose");
    unchanged();
    tm.keys(&pane, &["F2"]);
    tm.shows(&pane, "Choose provider");
    tm.keys(&pane, &["Down", "Enter"]);
    tm.shows(&pane, "Provider · Codex");
    tm.keys(&pane, &["discard this prompt", "Enter"]);
    tm.shows(&pane, "Run this thread on");
    tm.shows(&pane, "Session main on laptop");
    tm.keys(&pane, &["Down"]);
    tm.shows(&pane, "› devbox");
    unchanged();
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "discard this prompt");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "unsent answer");
    tm.keys(&pane, &["C-g", "N"]);
    tm.shows(&pane, "New thread / main");
    assert!(!tm.capture(&pane).contains("discard this prompt"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "unsent answer");
    unchanged();
}

#[test]
fn plugin_help_bundles_the_read_only_board_in_clean_mode() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "50", "-y", "18"]);
    tm.command(&pane, "help AgentBoard");
    tm.shows(&pane, "examples/board.orbmux/plugin/board.lua");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "---@param counts OrbStatusCounts");
    tm.keys(&pane, &["End"]);
    tm.shows(&pane, "editable = false");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
}

#[test]
fn plugin_help_searches_bundled_topics_and_examples_in_a_clean_reader() {
    let mut orb = Orb::new();
    orb.start();
    personal(&orb, "error('ambient plugin ran')");
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--clean", "--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "private :help draft", "F5"]);
    tm.shows(&pane, "private :help draft");
    tm.run(&["resize-window", "-t", &pane, "-x", "50", "-y", "18"]);
    tm.keys(&pane, &[":he", "Tab", " orb.ui.sta", "Tab"]);
    tm.shows(&pane, ":help orb.ui.statusline");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "orb.ui.statusline(formatter)");
    tm.shows(&pane, "waiting_for_you");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "orb.ui.statusline(function(counts, width)");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "private :help draft");

    tm.command(&pane, "help");
    tm.shows(&pane, "Plugin help");
    tm.keys(&pane, &["missingtopic", "Enter"]);
    tm.shows(&pane, "No matching topics");
    tm.keys(&pane, &["C-u", "LITERAL search"]);
    tm.shows(&pane, "› literal-search");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "string.find");
    tm.shows(&pane, "examples/finder.orbmux/plugin/finder.lua");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "text:sub(i, i + #query - 1)");
    tm.keys(&pane, &["End"]);
    tm.shows(&pane, "return rows");
    tm.keys(&pane, &["BSpace", "BSpace"]);
    tm.shows(&pane, "Find LITERAL search");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "private :help draft");
    tm.command(&pane, "help plug test");
    tm.shows(&pane, "orbmux plug test");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "\"query\": \"v1.2\"");
    tm.keys(&pane, &["C-c"]);
    tm.shows(&pane, "private :help draft");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn plugin_help_event_example_works_after_reload() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "help ThreadEnter");
    tm.shows(&pane, "examples/recent.orbmux/plugin/recent.lua");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "orb.on(\"ThreadEnter\"");
    tm.keys(&pane, &["Escape"]);
    fs::write(
        plug::config(&orb.dir).join("plugin/recent.lua"),
        include_str!("../examples/recent.orbmux/plugin/recent.lua"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Write a prompt");
    tm.command(&pane, "Recent");
    tm.shows(&pane, "Last thread opened · 1");
    tm.shows(&pane, "devbox/default");
}

#[test]
fn plugin_help_from_commands_leaves_deferred_plugins_unloaded() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::create_dir_all(config.join("waiting.orbmux/plugin")).unwrap();
    fs::write(config.join("waiting.orbmux/plugin/waiting.lua"), WAITING).unwrap();
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({{dir="waiting.orbmux", cmd="Waiting"}})"#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Commands");
    tm.keys(&pane, &["help"]);
    tm.shows(&pane, "› :help");
    tm.keys(&pane, &["Enter", "orb.ui.threads", "Enter", "e"]);
    tm.shows(&pane, "orb.command(\"Waiting\"");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "help completion");
    tm.shows(&pane, "workspace.library");
    tm.shows(&pane, "Ctrl-X Ctrl-O");
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "Plug");
    tm.shows(&pane, "0 loaded   1 on demand");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Waiting for you · 0");
    tm.command(&pane, "help lua");
    tm.shows(&pane, "16 MiB");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Waiting for you · 0");
}

#[test]
fn commands_lists_deferred_plugins_and_only_shows_effective_shortcuts() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::create_dir_all(config.join("waiting.orbmux/plugin")).unwrap();
    fs::write(config.join("waiting.orbmux/plugin/waiting.lua"), WAITING).unwrap();
    fs::write(
        config.join("init.lua"),
        r#"
        require("plug").setup({{
          dir="waiting.orbmux", cmd="Waiting",
          keys={{"<prefix>W", "<cmd>Waiting<cr>", desc="Find requests"},
                {"<prefix>s", "<cmd>Waiting<cr>", desc="Shadowed"}}
        }})
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-g"]);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &[":Plug rel", "Tab", "Enter"]);
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &[":Comm", "Tab"]);
    tm.shows(&pane, ":Commands");
    tm.keys(&pane, &["Enter", "wait"]);
    tm.shows(&pane, "› :NextWaiting");
    tm.shows(&pane, "built-in");
    tm.shows(&pane, ":Waiting");
    tm.keys(&pane, &["Down"]);
    tm.shows(&pane, "› :Waiting");
    tm.shows(&pane, "waiting.orbmux");
    tm.shows(&pane, "Ctrl+g W");
    assert!(!tm.capture(&pane).contains("Ctrl+g s"));
    tm.keys(&pane, &["C-u", "request"]);
    tm.shows_row(&pane, "› :Waiting Find requests");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug");
    tm.shows(&pane, "0 loaded   1 on demand");
    tm.keys(&pane, &["q", ":Commands", "Enter", "WAIT", "C-n", "Enter"]);
    tm.shows(&pane, "Waiting for you · 0");
    tm.command(&pane, "Commands");
    tm.keys(&pane, &["input"]);
    tm.shows(&pane, "Show threads waiting for input");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Waiting for you · 0");
}

#[test]
fn commands_searches_descriptions_runs_once_and_tracks_reload() {
    let mut orb = Orb::new();
    orb.start();
    let script = r#"
        local count = 0
        orb.command("Count", function()
          count = count + 1
          orb.ui.threads({title="Called "..count, filter=function() return true end})
        end, {desc="Check delivery"})
        orb.keymap.set("<prefix>D", "<cmd>Count<cr>")
    "#;
    personal(&orb, script);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["?"]);
    tm.shows(&pane, ":Commands");
    tm.shows(&pane, ":Count");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Commands");
    tm.keys(&pane, &["delivery"]);
    tm.shows(&pane, "› :Count");
    tm.shows(&pane, "waiting.lua");
    tm.shows(&pane, "Ctrl+b D");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Called 1 · 1");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Count");
    tm.shows(&pane, "Called 2 · 1");
    tm.keys(&pane, &["q"]);
    personal(&orb, &script.replace("Count", "Tally"));
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Commands");
    tm.keys(&pane, &["count", "Enter"]);
    tm.shows(&pane, "No matching commands");
    tm.keys(&pane, &["C-u", "tally"]);
    tm.shows(&pane, "› :Tally");
    tm.shows(&pane, "Ctrl+b D");
}

#[test]
fn commands_reports_conflicts_in_health_and_shows_only_the_winner() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("plugin/first.lua"),
        r#"
        orb.command("Show", function() end, {desc="Original"})
        orb.keymap.set("<prefix>W", "<cmd>Show<cr>")
    "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/later.lua"),
        r#"
        orb.command("Commands", function() end)
        orb.command("Show", function() end, {desc="Duplicate"})
        orb.command("CommandsExtra", function() end)
        orb.keymap.set("<prefix>W", "<cmd>CommandsExtra<cr>")
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, ":Commands: built-in takes priority over later.lua");
    tm.shows(&pane, "Show: first.lua takes priority over later.lua");
    tm.shows(&pane, "<prefix>W: first.lua takes priority over later.lua");
    tm.keys(&pane, &["q", ":Commands", "Enter", "show"]);
    tm.shows(&pane, "› :Show");
    tm.shows(&pane, "Original");
    tm.shows(&pane, "Ctrl+b W");
    assert!(!tm.capture(&pane).contains("Duplicate"));
    tm.keys(&pane, &["C-u", "extra"]);
    tm.shows(&pane, "› :CommandsExtra");
    tm.shows(&pane, "later.lua");
    assert!(!tm.capture(&pane).contains("Ctrl+b W"));
}

#[test]
fn commands_in_a_narrow_clean_reader_preserves_the_literal_prompt() {
    let mut orb = Orb::new();
    orb.start();
    personal(&orb, WAITING);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--clean", "--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "keep :Commands", "F5"]);
    tm.shows(&pane, "keep :Commands");
    tm.run(&["resize-window", "-t", &pane, "-x", "25", "-y", "10"]);
    tm.command(&pane, "Commands");
    tm.keys(&pane, &["wait"]);
    tm.shows(&pane, "› :NextWaiting");
    tm.shows(&pane, "built-in");
    assert!(!tm.capture(&pane).contains(":Waiting"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "keep :Commands");
    tm.run(&["resize-window", "-t", &pane, "-x", "100", "-y", "32"]);
    tm.keys(&pane, &[":Commands", "Enter", "wait", "Enter"]);
    tm.shows(&pane, "No other threads waiting for you");
    tm.shows(&pane, "keep :Commands");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn a_failed_reader_cannot_edit_the_hidden_reply_and_backspace_keeps_it() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Run both suites"]);
    let dir = plug::config(&orb.dir);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "original"]);
    tm.shows(&pane, "› original");
    fs::write(
        dir.join("init.lua"),
        "require('plug').reader({plugin='bad.lua',view='book'})",
    )
    .unwrap();
    fs::write(
        dir.join("plugin/bad.lua"),
        r#"orb.ui.reader("book", function(v)
              if #v.entries > 0 then error("cannot render") end
              return {"transcript"}
            end)"#,
    )
    .unwrap();
    tm.keys(&pane, &["C-o", "Plug reload", "Enter"]);
    tm.shows(&pane, "Reader callback failed");
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[200~PASTED\x1b[201~"]);
    tm.keys(&pane, &["HIDDEN", "BSpace"]);
    tm.shows(&pane, "n new thread");
    fs::write(dir.join("init.lua"), "").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "› original");
    let output = tm.capture(&pane);
    assert!(
        !output.contains("PASTED") && !output.contains("HIDDE"),
        "{output}"
    );
}

#[test]
fn an_unavailable_tmux_reader_cannot_submit_its_automatic_first_prompt() {
    let mut orb = Orb::new();
    orb.start();
    let init = plug::config(&orb.dir).join("init.lua");
    fs::write(&init, "require('plug').reader(false)").unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.run(&[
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
        "--compose",
    ]);
    tm.shows(&pane, "Reader disabled");
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[200~PASTED\x1b[201~"]);
    tm.keys(&pane, &["HIDDEN", "Enter", "?"]);
    tm.shows(&pane, "Keyboard shortcuts");
    let state = orb.run(&["status"]);
    assert!(state["draft"].is_null());
    assert_eq!(state["turns"], serde_json::json!([]));
    assert_eq!(state["inbox"], serde_json::json!([]));
    tm.keys(&pane, &["?"]);
    fs::write(&init, "").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Enter send");
    let output = tm.capture(&pane);
    assert!(
        !output.contains("PASTED") && !output.contains("HIDDEN"),
        "{output}"
    );
}

#[test]
fn disabling_the_reader_cannot_send_a_hidden_parked_reply() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Run both suites"]);
    let init = plug::config(&orb.dir).join("init.lua");
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    fs::write(&init, "require('plug').reader(false)").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reader disabled");
    tm.keys(&pane, &["Enter", "?"]);
    tm.shows(&pane, "Keyboard shortcuts");
    let status = orb.run(&["status"]);
    assert_eq!(status["turns"].as_array().unwrap().len(), 1);
    assert_eq!(status["inbox"], serde_json::json!([]));
    tm.keys(&pane, &["?"]);
    fs::write(&init, "").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "private reply");
    tm.shows(&pane, "Local draft");
}

#[test]
fn enter_queued_behind_a_plugin_jump_does_not_accept_the_destination_result() {
    let mut orb = hosts::orb("devbox", &[]);
    orb.start();
    personal(
        &orb,
        r#"
        orb.command("SlowReview", function()
          local n=0 for i=1,1000000 do n=n+i end
          orb.thread.next({status="ready_for_review"})
        end)
        "#,
    );
    let row = orb.run(&[
        "park",
        "Submit",
        "--name",
        "Alpha",
        "--session",
        "devbox/main",
    ]);
    let key = format!("devbox/{}", row["thread_id"].as_str().unwrap());
    orb.run(&["--thread", &key, "send"]);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows_row(&pane, "[0] Alpha Ready for review");
    tm.keys(&pane, &["1"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &[":SlowReview", "Enter", "Enter", "?"]);
    tm.shows(&pane, "Keyboard shortcuts");
    assert!(orb.run(&["--thread", &key, "status"])["accepted_result_id"].is_null());
    tm.keys(&pane, &["?"]);
    tm.shows(&pane, "Alpha / main");
    tm.shows(&pane, "[Accept]");
}

#[test]
fn next_review_after_reload_uses_the_remapped_prefix_and_keeps_results_pending() {
    let mut orb = hosts::orb("devbox", &[]);
    orb.start();
    let keys = ["Alpha", "Beta"].map(|name| {
        let dir = orb.dir.join("work").join(name);
        fs::create_dir(&dir).unwrap();
        let row = orb.run(&[
            "park",
            "Submit",
            "--name",
            name,
            "--session",
            "devbox/main",
            "--directory",
            dir.to_str().unwrap(),
        ]);
        let key = format!("devbox/{}", row["thread_id"].as_str().unwrap());
        orb.run(&["--thread", &key, "send"]);
        key
    });
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-g"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/main"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "draft in pane one", "F5"]);
    tm.shows(&pane, "draft in pane one");
    tm.keys(&pane, &["C-g", "\""]);
    tm.shows(&pane, "Pane 2");
    tm.shows_row(&pane, "[0] Alpha Ready for review");
    tm.shows_row(&pane, "[1] Beta Ready for review");
    fs::write(
        plug::config(&orb.dir).join("plugin/review.lua"),
        include_str!("../examples/review.orbmux/plugin/review.lua"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "NextReview");
    tm.shows(&pane, "Alpha / main");
    tm.shows(&pane, "[Accept]");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "[0] Alpha");
    tm.keys(&pane, &["C-g", "R"]);
    tm.shows(&pane, "Alpha / main");
    tm.shows(&pane, "[Accept]");
    tm.command(&pane, "NextReview");
    tm.shows(&pane, "Beta / main");
    tm.shows(&pane, "[Accept]");
    tm.shows(&pane, "draft in pane one");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
    for key in keys {
        let state = orb.run(&["--thread", &key, "status"]);
        assert_eq!(state["summary"]["status"], "ready_for_review");
        assert!(state["accepted_result_id"].is_null());
        assert_eq!(state["turns"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn next_thread_errors_and_empty_workspaces_leave_the_view_alone() {
    let mut orb = Orb::new();
    orb.start();
    personal(
        &orb,
        r#"
        local function jump() orb.thread.next({status="parked"}) end
        orb.on("DashboardEnter", jump)
        orb.command("Bad", function() orb.thread.next({status="ready"}) end)
        orb.keymap.set("<prefix>R", jump)
    "#,
    );
    fs::write(orb.dir.join("workspaces.json"), r#"{"Empty":[]}"#).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "only commands and keys");
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Bad");
    tm.shows(&pane, "unknown status");
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["C-b", "w"]);
    tm.shows(&pane, "Empty");
    tm.keys(&pane, &["2", "C-b", "R"]);
    tm.shows(&pane, "No matches · Parked");
    assert!(!tm.capture(&pane).contains("[0] default"));
}

#[test]
fn waiting_in_a_split() {
    let mut orb = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&orb, &dev);
    dev.start();
    orb.start();
    personal(&orb, WAITING);
    fs::write(orb.dir.join("workspaces.json"), r#"{"Empty":[]}"#).unwrap();
    let row = orb.run(&[
        "park",
        "Permission scope",
        "--name",
        "Callback",
        "--host",
        "devbox",
        "--session",
        "laptop/main",
    ]);
    let key = format!("devbox/{}", row["thread_id"].as_str().unwrap());
    orb.run(&["--thread", &key, "send"]);
    orb.run(&[
        "park",
        "do not send",
        "--name",
        "Callback",
        "--session",
        "laptop/main",
    ]);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "* Waiting for you");
    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "Pane 2");
    tm.keys(&pane, &[":Wai", "Tab", "Enter"]);
    tm.shows(&pane, "Waiting for you · 1");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question on devbox");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Waiting for you · 1");
    dev.stop();
    tm.shows(&pane, "offline");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "devbox is offline");
    tm.keys(&pane, &["C-b", "w"]);
    tm.shows(&pane, "Empty");
    tm.keys(&pane, &["2"]);
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Waiting for you · 0");
}

#[test]
fn colon_and_draft() {
    let mut orb = hosts::orb("devbox", &[]);
    orb.start();
    personal(&orb, WAITING);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/main"]);
    tm.shows(&pane, "/ commands");
    tm.keys(&pane, &["/plugins", "Enter"]);
    tm.shows(&pane, "Fixture plugin  enabled");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "unsent: first", "F5"]);
    tm.shows(&pane, "unsent: first");
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Waiting for you · 0");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "unsent: first");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn stale_pane_reply() {
    let mut orb = Orb::new();
    orb.start();
    personal(
        &orb,
        r#"
        orb.command("Slow",function()
          local n=0 for i=1,1000000 do n=n+i end
          orb.ui.threads({title="Old pane",filter=function() return true end})
        end)
        orb.command("Fresh",function()
          orb.ui.threads({title="New pane",filter=function() return true end})
        end)
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.keys(
        &pane,
        &["C-b", "%", ":Slow", "Enter", "C-b", "x", "y", "C-b", "%"],
    );
    tm.shows(&pane, "Pane 2");
    tm.command(&pane, "Fresh");
    tm.shows(&pane, "New pane · 1");
    assert!(!tm.capture(&pane).contains("Old pane"));
}

#[test]
fn manager_narrow_and_cancel() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug");
    tm.shows(&pane, "alice/waiting.orbmux");
    tm.shows(&pane, "init.lua");
    tm.keys(&pane, &["q"]);
    fs::create_dir_all(config.join("draft/plugin")).unwrap();
    fs::write(config.join("draft/plugin/test.lua"), WAITING).unwrap();
    fs::write(
        config.join("init.lua"),
        r#"require('plug').setup({{dir="draft"}})"#,
    )
    .unwrap();
    tm.command(&pane, "Plug install");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "draft");
    tm.run(&["resize-window", "-t", &pane, "-x", "25", "-y", "15"]);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Source");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "default");
    assert!(!orb.dir.join("state/orbmux/plug/approvals.json").exists());
    personal(
        &orb,
        r#"orb.command("Title",function()
        orb.ui.threads({title="Bad\027[2J title",filter=function()return true end}) end)"#,
    );
    fs::write(config.join("init.lua"), "").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Title");
    tm.shows(&pane, "Bad");
    tm.shows(&pane, "title");
}

#[test]
fn one_delivery_across_panes() {
    let mut orb = Orb::new();
    orb.start();
    personal(
        &orb,
        r#"
        local changes=0
        orb.on("ThreadStatusChanged",function(t)
            assert(t.draft==nil and t.text==nil and t.activity==nil)
            if t.status=="turn_finished" then changes=changes+1 end
        end)
        orb.command("Count",function()
            orb.ui.threads({title="Observed "..changes,filter=function()return true end})
        end)
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "Pane 2");
    tm.command(&pane, "Count");
    tm.shows(&pane, "Observed 0 · 1");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    orb.run(&["say", "Open command session"]);
    tm.shows(&pane, "Turn finished");
    tm.command(&pane, "Count");
    tm.shows(&pane, "Observed 1 · 1");
    tm.keys(&pane, &["q"]);
    fs::write(orb.dir.join("workspaces.json"), r#"{"Empty":[]}"#).unwrap();
    tm.keys(&pane, &["C-b", "x", "y", "C-b", "w"]);
    tm.shows(&pane, "Empty");
    tm.keys(&pane, &["2"]);
    tm.command(&pane, "Count");
    tm.shows(&pane, "Observed 1 · 0");
    orb.run(&["say", "Resume command session"]);
    std::thread::sleep(std::time::Duration::from_millis(650));
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Count");
    tm.shows(&pane, "Observed 1 · 0");
}

#[test]
fn effective_help() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::create_dir_all(config.join("lazy/plugin")).unwrap();
    fs::write(
        config.join("lazy/plugin/w.lua"),
        r#"
        local count=0
        orb.command("Counter",function()
          count=count+1
          orb.ui.threads({title="Press "..count, filter=function()return true end})
        end)
    "#,
    )
    .unwrap();
    fs::write(config.join("init.lua"),r#"require("plug").setup({
        {dir="lazy",cmd="Counter", keys={{"<prefix>W","<cmd>Counter<cr>",desc="Count presses"},{"<prefix>s","<cmd>Counter<cr>",desc="Shadowed"}}}
    })"#).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-g"]);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["?"]);
    tm.shows(&pane, "Ctrl+g W");
    tm.shows(&pane, "Count presses");
    assert!(!tm.capture(&pane).contains("Shadowed"));
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "sessions");
    tm.shows(&pane, "lazy");
    tm.keys(&pane, &["q", "C-g", "W"]);
    tm.shows(&pane, "Press 1 · 1");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Counter");
    tm.shows(&pane, "Press 2 · 1");
    tm.keys(&pane, &["q", "C-g", "s"]);
    tm.shows(&pane, "Active sessions");
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({{dir="lazy",cmd="Absent"}})"#,
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Absent");
    tm.shows(&pane, "Absent");
    tm.shows(&pane, "lazy");
}

#[test]
fn shared_dependency_reload() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    for name in ["First", "Second", "Library", "Remove", "Separate"] {
        fs::create_dir_all(config.join(name).join("plugin")).unwrap();
        fs::write(
            config.join(name).join("plugin/init.lua"),
            WAITING.replace("Waiting", name),
        )
        .unwrap();
    }
    let init = config.join("init.lua");
    let specs = r#"require("plug").setup({
        {dir="First",dependencies={{dir="Library"}}},
        {dir="Second",dependencies={{dir="Library"}}},
        {dir="Remove",enabled=true},{dir="Separate"}
    })"#;
    fs::write(&init, specs).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Remove");
    tm.shows(&pane, "Remove for you");
    tm.keys(&pane, &["q"]);
    fs::write(
        config.join("Library/plugin/init.lua"),
        "error('bad library')",
    )
    .unwrap();
    fs::write(config.join("First/plugin/init.lua"), "").unwrap();
    fs::write(
        config.join("Separate/plugin/init.lua"),
        WAITING.replace("Waiting", "Independent"),
    )
    .unwrap();
    fs::write(&init, specs.replace("enabled=true", "enabled=false")).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    for name in ["First", "Second", "Independent"] {
        tm.command(&pane, name);
        tm.shows(&pane, &format!("{name} for you"));
        tm.keys(&pane, &["q"]);
    }
    tm.command(&pane, "Remove");
    tm.shows(&pane, "Unknown command");
}

#[test]
fn panel_reader_returns_to_invoking_draft() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&[
        "park",
        "other thread",
        "--name",
        "Other",
        "--session",
        "devbox/default",
    ]);
    personal(
        &orb,
        &WAITING.replace(
            "thread.status == \"waiting_for_you\"",
            "thread.thread_name == \"Other\"",
        ),
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "untouched draft", "F5"]);
    tm.shows(&pane, "untouched draft");
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Waiting for you · 1");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "other thread");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Waiting for you · 1");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "untouched draft");
}

#[test]
fn picker_requires_a_new_selection_after_the_selected_thread_disappears() {
    let mut orb = Orb::new();
    orb.start();
    let other = orb.run(&[
        "park",
        "second thread body",
        "--name",
        "Other",
        "--session",
        "devbox/default",
    ]);
    let key = format!("devbox/{}", other["thread_id"].as_str().unwrap());
    personal(&orb, FINDER);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Find");
    tm.shows(&pane, "1 / 2");
    if !tm.capture(&pane).contains("› Other") {
        tm.keys(&pane, &["Down"]);
    }
    tm.shows(&pane, "› Other");
    orb.run(&["--thread", &key, "archive-thread"]);
    tm.shows(&pane, "– / 1");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Thread no longer visible");
    assert!(!tm.capture(&pane).contains("devbox/default"));
    tm.keys(&pane, &["C-n"]);
    tm.shows(&pane, "devbox/default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Write a prompt");
}

#[test]
fn custom_picker_dispatches_the_filtered_id_once_and_can_open_another_picker() {
    let mut orb = Orb::new();
    orb.start();
    personal(
        &orb,
        r#"
        local selections = 0
        orb.command("Projects", function()
            orb.ui.picker({
                title = "Projects",
                items = function(threads, query)
                    local main = {id = "alpha", label = "Main"}
                    local review = {id = "beta", label = "Review"}
                    if query == "" then return {main, review} end
                    if query == "rv" then return {review} end
                    return {}
                end,
                on_select = function(id)
                    selections = selections + 1
                    orb.ui.thread_picker({
                        title = "Selection " .. selections .. " · " .. id,
                        items = function(threads)
                            return {{index = 1, label = "Open " .. threads[1].thread_name}}
                        end,
                    })
                end,
            })
        end)
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Projects");
    tm.shows(&pane, "› Main");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");

    tm.command(&pane, "Projects");
    tm.shows(&pane, "› Main");
    tm.keys(&pane, &["x"]);
    tm.shows(&pane, "No matching results");
    // Enter on an empty result is inert. The final Enter must wait for "rv".
    tm.keys(&pane, &["Enter", "BSpace", "rv", "Enter"]);
    tm.shows(&pane, "Selection 1 · beta");
    tm.shows(&pane, "› Open default");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn tab_picker_preserves_split_and_draft_and_scopes_labels_to_the_invoking_pane() {
    let mut orb = Orb::new();
    orb.start();
    fs::write(
        orb.dir.join("workspaces.json"),
        r#"{"Empty":[],"Studio":["devbox/default"]}"#,
    )
    .unwrap();
    personal(
        &orb,
        r#"
        local review
        orb.command("PickTabs", function()
            orb.ui.tab_picker({
                title = "Pick tabs",
                items = function(tabs, query)
                    assert(#tabs == 2 and not tabs[1].active and tabs[2].active)
                    review = review or tabs[2].id
                    assert(review == tabs[2].id and review ~= tabs[1].id)
                    local rows = {}
                    for i, t in ipairs(tabs) do
                        if t.name:sub(1, #query) == query then
                            rows[#rows + 1] = {
                                index = i,
                                label = t.workspace_name .. "/" .. t.session_name .. "/" .. t.name,
                                preview = {t.windows .. " windows", "Query " .. query},
                            }
                        end
                    end
                    return rows
                end,
            })
        end)
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "Pane 2");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "private draft", "F5"]);
    tm.shows(&pane, "private draft");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Tab 2 · review");
    tm.command(&pane, "PickTabs");
    tm.shows(&pane, "› Studio/default/main");
    tm.shows(&pane, "2 windows");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    assert!(tm.capture(&pane).contains("Tab 2 · review"));

    tm.command(&pane, "Tab rename checks");
    tm.shows(&pane, "Tab 2 · checks");
    tm.keys(&pane, &["C-b", "w"]);
    tm.shows(&pane, "[2] Empty");
    tm.keys(&pane, &["2"]);
    tm.command(&pane, "PickTabs");
    tm.shows(&pane, "//checks");
    tm.shows(&pane, "› //main");
    let picker = tm.capture(&pane);
    assert!(
        !picker.contains("Studio") && !picker.contains("private draft"),
        "{picker}"
    );
    tm.keys(&pane, &["mai"]);
    tm.shows(&pane, "Query mai");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "private draft");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn thread_picker_keeps_typeahead_and_restores_the_invoking_reader() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&[
        "park",
        "other thread body",
        "--name",
        "Other",
        "--session",
        "devbox/default",
    ]);
    fs::write(
        orb.dir.join("workspaces.json"),
        r#"{"Studio":["devbox/default"]}"#,
    )
    .unwrap();
    personal(
        &orb,
        r#"
        orb.keymap.set("<prefix> ", function()
            orb.ui.thread_picker({
                title = "Choose a thread", prompt = "Find ",
                items = function(threads, query)
                    if query ~= "jkq:" then return {} end
                    local rows = {}
                    for i, t in ipairs(threads) do
                        rows[t.thread_name == "Other" and 2 or 1] = {
                            index = i, label = t.workspace_name .. "/" .. t.thread_name,
                            highlights = {1, 2}, preview = {"Selected " .. t.thread_name},
                        }
                    end
                    return rows
                end,
            })
        end, {desc = "Pick with text"})
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["?"]);
    tm.shows(&pane, "Pick with text");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "untouched draft", "F5"]);
    tm.shows(&pane, "untouched draft");

    // Queue text with the chord, before the worker can announce the picker.
    tm.keys(&pane, &["C-b", "Space", "jkq:x"]);
    tm.shows(&pane, "Find jkq:x");
    tm.shows(&pane, "No matching threads");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "› Studio/default");
    tm.shows(&pane, "Selected default");
    tm.keys(&pane, &["C-n"]);
    tm.shows(&pane, "› Studio/Other");
    tm.shows(&pane, "Selected Other");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "other thread body");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Find jkq:");
    tm.shows(&pane, "› Studio/Other");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "untouched draft");
}

#[test]
fn reader_can_be_first_observed_pane() {
    let mut orb = Orb::new();
    orb.start();
    personal(
        &orb,
        r#"
        local entered=""
        orb.on("ThreadEnter",function(t) entered=t.execution_host.."/"..t.thread_id end)
        orb.command("Seen",function()
            orb.ui.threads({title="Entered "..entered,filter=function()return true end})
        end)
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.command(&pane, "Seen");
    tm.shows(&pane, "Entered devbox/default · 1");
}

#[test]
fn first_listener_reloaded_in_existing_reader() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    personal(
        &orb,
        r#"
        local entry=""
        orb.on("ThreadEnter",function(t)entry=t.thread_id end)
        orb.command("Seen",function()
            orb.ui.threads({title="Entered "..entry,filter=function()return true end})
        end)
    "#,
    );
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    std::thread::sleep(std::time::Duration::from_millis(650));
    tm.command(&pane, "Seen");
    tm.shows(&pane, "Entered default · 1");
}
