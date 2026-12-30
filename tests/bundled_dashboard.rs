//! Exercise the shipped dashboard through the same terminal as an installed plugin.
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
use std::fs;

#[test]
fn offline_default_keeps_its_host_panel_on_a_failed_replacement() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    // The test orb is on loopback. A fresh client has no Git, plugin checkout
    // or usable proxy for external downloads.
    let launch = || {
        tm.run(&[
            "new-window",
            "-P",
            "-F",
            "#{pane_id}",
            "env",
            "PATH=/no-tools",
            "HTTPS_PROXY=http://127.0.0.1:1",
            "HTTP_PROXY=http://127.0.0.1:1",
            "NO_PROXY=127.0.0.1",
            env!("CARGO_BIN_EXE_orbmux"),
            "-c",
            orb.config.to_str().unwrap(),
            "dashboard",
        ])
    };
    let pane = launch();
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "git unavailable");
    tm.shows(&pane, "Dashboard · bundled/dashboard");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Tab host");
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "Host devbox");

    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"require("plug").dashboard({plugin="mine.lua",view="home"})"#,
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "mine.lua");
    tm.shows(&pane, "Host devbox");
    tm.keys(&pane, &["0"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Host devbox");

    // Without a previous generation, the same broken choice must stop here.
    let broken = launch();
    tm.shows(&broken, "mine.lua");
    tm.shows(&broken, ":Plug reload");
    tm.shows(&broken, "--clean");
    assert!(!tm.capture(&broken).contains("[0] default"));

    fs::write(
        config.join("plugin/mine.lua"),
        r#"orb.ui.dashboard("home", function()
          return orb.buf.get_or_create("home", {editable=false, text="My repaired dashboard"})
        end)"#,
    )
    .unwrap();
    for client in [&pane, &broken] {
        tm.command(client, "Plug reload");
        tm.shows(client, "My repaired dashboard");
        assert!(!tm.capture(client).contains("[0] default"));
        tm.command(client, "Plug health");
        tm.shows(client, "Dashboard · mine.lua");
        assert!(!tm.capture(client).contains("bundled/dashboard"));
    }
}

#[test]
fn disabling_the_dashboard_survives_restart_and_leaves_clean_and_direct_readers_available() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    let init = plug::config(&orb.dir).join("init.lua");
    fs::write(&init, r#"require("plug").dashboard(false)"#).unwrap();
    tm.command(&pane, "Plug reload");
    let fresh = tm.dashboard(&orb, &[]);
    for client in [&pane, &fresh] {
        tm.shows(client, "Dashboard disabled");
        tm.shows(client, ":Plug reload");
        assert!(!tm.capture(client).contains("[0] default"));
    }

    let direct = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&direct, "Write a prompt");
    let clean = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&clean, "[0] default");
    tm.keys(&clean, &["Enter"]);
    tm.shows(&clean, "Enter open");
    tm.keys(&clean, &["Enter"]);
    tm.shows(&clean, "Write a prompt");

    fs::write(init, "").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "New thread / default");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn missing_state_home_cannot_silently_replace_a_disabled_dashboard() {
    let mut orb = Orb::new();
    orb.start();
    let init = plug::config(&orb.dir).join("init.lua");
    fs::write(init, r#"require("plug").dashboard(false)"#).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    // The configuration is present and readable. Only Plug's state root
    // cannot be resolved.
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "env",
        "-u",
        "HOME",
        "-u",
        "XDG_STATE_HOME",
        env!("CARGO_BIN_EXE_orbmux"),
        "-c",
        orb.config.to_str().unwrap(),
        "dashboard",
    ]);
    tm.shows(&pane, "--clean");
    assert!(!tm.capture(&pane).contains("[0] default"));
}

#[test]
fn approved_source_copy_uses_tmux_bindings_and_restores_the_session_after_edits() {
    let mut orb = Orb::new();
    let output = plug::shell(&orb)
        .args(["plug", "source", "dashboard"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let source = String::from_utf8(output.stdout).unwrap();
    let config = plug::config(&orb.dir);
    let scripts = config.join("mine/plugin");
    fs::create_dir_all(&scripts).unwrap();
    let script = scripts.join("dashboard.lua");
    fs::write(&script, &source).unwrap();
    fs::write(
        config.join("init.lua"),
        r#"local plug = require("plug")
        plug.setup({{dir="mine", name="custom"}})
        plug.dashboard({plugin="custom", view="dashboard"})"#,
    )
    .unwrap();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    tm.run(&["set", "-g", "@orbmux-bound-sessions", "F7"]);
    tm.run(&["set", "-g", "base-index", "1"]);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, ":Plug reload");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "[1] default");
    tm.keys(&pane, &["1"]);
    tm.shows(&pane, "Enter open");
    tm.keys(&pane, &["1"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "[1] default");
    tm.keys(&pane, &["C-a", "F7"]);
    tm.shows(&pane, "Active sessions");
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "No archived sessions");
    tm.keys(&pane, &["Tab", "n", "Project", "Enter"]);
    tm.shows(&pane, "devbox / Project");
    tm.shows(&pane, "No threads");
    tm.keys(&pane, &["q"]);
    native::until(
        || tm.run(&["list-panes", "-a", "-F", "#{pane_id}"]),
        |ids| !ids.lines().any(|id| id == pane),
    );

    let edited = source
        .replace("No threads", "Local empty session")
        .replace(r#"n = "new""#, r#"v = "new""#);
    fs::write(script, edited).unwrap();
    let reopened = tm.dashboard(&orb, &[]);
    tm.shows(&reopened, "Active sessions");
    tm.keys(&reopened, &["Enter"]);
    tm.shows(&reopened, "devbox / Project");
    tm.shows(&reopened, "Local empty session");
    tm.shows(&reopened, "v new thread");
    assert!(!tm.capture(&reopened).contains("devbox / default"));
    tm.shows(&reopened, "v new thread");
    tm.keys(&reopened, &["?"]);
    tm.shows(&reopened, "Keyboard shortcuts");
    assert!(tm.capture(&reopened).contains("v new"));
    tm.keys(&reopened, &["Escape"]);
    tm.shows(&reopened, "Local empty session");
    tm.keys(&reopened, &["v"]);
    tm.shows(&reopened, "New thread / Project");

    // Returning to the default retires the copy's shortcut and its labels.
    tm.keys(&reopened, &["Escape"]);
    tm.shows(&reopened, "Local empty session");
    fs::write(config.join("init.lua"), "").unwrap();
    tm.command(&reopened, "Plug reload");
    tm.shows(&reopened, "No threads");
    tm.keys(&reopened, &["v", "A"]);
    tm.shows(&reopened, "No archived threads");
}

#[test]
fn public_dashboard_actions_work_from_panel_commands_only_at_home() {
    let mut orb = Orb::new();
    orb.start();
    fs::write(
        plug::config(&orb.dir).join("plugin/shortcuts.lua"),
        r#"
        orb.command("OpenFirst", function()
          local row = orb.dashboard.snapshot().threads[1]
          orb.dashboard.request("thread.open", row)
        end)
        orb.command("ReviewArchive", function()
          local row = orb.dashboard.snapshot().sessions[1]
          orb.dashboard.request("session.archive", row)
        end)
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "ReviewArchive");
    tm.shows(&pane, "Archive session default?");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "OpenFirst");
    tm.shows(&pane, "Write a prompt");
    tm.command(&pane, "ReviewArchive");
    tm.shows(&pane, "orb.dashboard.snapshot requires");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "[0] default");
}

#[test]
fn focus_lost_panel_ignores_archive_keys_until_the_terminal_returns() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[O"]);
    tm.keys(&pane, &["a"]);
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[I"]);
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "Host devbox");
    assert!(tm.capture(&pane).contains("[0] default"));
}
