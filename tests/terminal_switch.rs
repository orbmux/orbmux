mod common;
#[path = "common/native.rs"]
#[allow(dead_code)]
mod native;
#[path = "common/tmux.rs"]
#[allow(dead_code)]
mod tmux;

use common::Orb;
use native::Rig;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

#[test]
fn parallax_matches_the_standalone_preview_and_yields_even_to_whitespace() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    let tm = &rig.terminals;
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "env",
        "-u",
        "TMUX",
        "-u",
        "TMUX_PANE",
        "-u",
        "NO_COLOR",
        "TERM=xterm-256color",
        env!("CARGO_BIN_EXE_orbmux"),
        "-c",
        orb.config.to_str().unwrap(),
    ]);
    tm.run(&["resize-window", "-t", &pane, "-x", "80", "-y", "24"]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &[":ThreadNew", "Enter"]);
    tm.shows(&pane, "New thread / default");
    let capture = || tm.run(&["capture-pane", "-p", "-t", &pane]);
    let first = capture();
    let preview = [
        "           ⢀⣀⣤⣤⣴⣦⣤⣤⣀⡀",
        "        ⢀⣠⣾⣿⣿⣿⡿⠿⠛⠛⠛⠉⠉⠁",
        "       ⣠⣾⣿⡿⠛⠉⣀⣤⣴⣶⣾⣿⣿⣿⣿⣿⣿⣿⣿⠷⠖⠂",
        "      ⢰⡿⠛⢁⣤⣶⣿⣿⠿⠛⠛⠉⠉⠉⠉⠉⠙⠛⠉ ⣀⣤⡶",
        "      ⠋⣠⣴⣿⣿⠟⠉ ⣠⣶⣶⣄     ⢠⣾⣿⣿⠏",
        "     ⢀⣼⣿⣿⠟⠁  ⢸⣿⣿⣿⣿⡇  ⢀⣴⣿⣿⡟⠁",
        "    ⣰⣿⣿⡿⠃     ⠙⠿⠿⠋ ⣀⣴⣿⣿⠟⠋⣠",
        "   ⠾⠛⠉ ⣀⣤⣄⣀⣀⣀⣀⣀⣤⣤⣶⣿⣿⠿⠛⢁⣤⣾⠇",
        "   ⠠⠴⢶⣿⣿⣿⣿⣿⣿⣿⣿⡿⠿⠟⠛⠉⣀⣤⣾⣿⡿⠋",
        "          ⢀⣀⣀⣤⣤⣤⣶⣾⣿⣿⣿⡿⠋⠁",
        "           ⠈⠉⠛⠛⠻⠟⠛⠛⠉⠁",
    ];
    for (i, row) in preview.iter().enumerate() {
        assert_eq!(
            first.lines().nth(6 + i).unwrap(),
            format!("{:24}{row}", ""),
            "{first}"
        );
    }
    let cursor = || tm.run(&["display", "-p", "-t", &pane, "#{cursor_x},#{cursor_y}"]);
    let original_cursor = cursor();
    for text in [" ", "\x1b[200~\n\x1b[201~", "\x1b[200~one\ntwo\x1b[201~"] {
        tm.run(&["send-keys", "-t", &pane, "-l", text]);
        native::until(capture, |frame| {
            !frame.contains(|c| ('⠁'..='⣿').contains(&c))
        });
        tm.keys(&pane, &["C-u"]);
        native::until(capture, |frame| *frame == first);
        assert_eq!(cursor(), original_cursor);
    }
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn parallax_stays_with_its_pane_across_resize_zoom_and_handoff() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    rig.terminals.run(&["set-environment", "-gu", "NO_COLOR"]);
    rig.install();
    let client = rig.attach("plain");
    let source = client.where_am_i();
    let resize = |width| {
        rig.terminals
            .run(&["resize-window", "-t", &client.pane, "-x", width, "-y", "44"]);
    };
    let capture = || {
        rig.terminals
            .run(&["capture-pane", "-p", "-t", &client.pane])
    };
    let dots = |line: &str| line.contains(|c| ('⠁'..='⣿').contains(&c));
    resize("120");
    client.keys(&["C-b", "a"]);
    client.shows("Enter open");
    client.keys(&["Enter"]);
    client.shows("Write a prompt");
    client.shows("⣿⣿");
    client.keys(&["C-b", "%"]);
    client.shows("▶ Pane 2");
    client.keys(&["C-b", "c"]);
    client.shows("New thread / default");
    let both = capture();
    assert!(
        both.lines().any(|line| line
            .split_once('│')
            .is_some_and(|(l, r)| dots(l) && dots(r))),
        "{both}"
    );
    client.text("right draft");
    client.shows("› right draft");
    let split = capture();
    assert!(dots(&split));
    for row in split.lines().filter(|row| dots(row)) {
        let (left, right) = row.split_once('│').unwrap();
        assert_eq!(left.chars().count(), 60);
        assert!(!dots(right));
    }
    resize("58");
    native::until(capture, |frame| {
        !dots(frame) && frame.contains("right draft")
    });
    client.keys(&["C-b", "Left", "C-b", "z"]);
    client.shows("▶ Pane 1 · zoom");
    client.shows("⣿⣿");
    client.keys(&["C-b", "a"]);
    client.at(&source);
    resize("120");
    client.keys(&["C-b", "a"]);
    client.shows("▶ Pane 1 · zoom");
    client.shows("⣿⣿");
    client.keys(&["C-b", "x"]);
    client.shows("Close pane?");
    assert!(!dots(&capture()));
    client.keys(&["n", "C-b", "z"]);
    client.shows("› right draft");
    client.shows("⣿⣿");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn reattaching_after_tmux_detach_opens_only_the_last_orbmux_session() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/project", "Project"]);
    for name in ["Alpha", "Beta"] {
        orb.run(&["park", name, "--session", "devbox/project", "--name", name]);
    }

    let rig = Rig::start(&orb);
    rig.install();
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-b", "a"]);
    client.shows("[2] Beta");
    client.keys(&["2"]);
    client.shows("[Project]  Beta*");
    client.keys(&["C-b", "a"]);
    client.at(&source);
    client.keys(&["C-b", "d"]);
    native::until(
        || rig.terminals.run(&["list-panes", "-a", "-F", "#{pane_id}"]),
        |panes| !panes.lines().any(|id| id == client.pane),
    );

    orb.run(&["rename-session", "devbox/project", "Renamed"]);
    let next = rig.attach("plain");
    next.keys(&["C-b", "a"]);
    let frame = next.orbmux_frame();
    assert!(frame.contains("devbox / Renamed"), "{frame}");
    assert!(!frame.contains("devbox / default"), "{frame}");
    assert!(
        frame.contains("[0] Alpha") && frame.contains("[1] Beta"),
        "{frame}"
    );
    next.keys(&["Escape"]);
    next.shows("Active sessions");
    next.keys(&["Escape"]);
    next.shows("devbox / default");
}

#[test]
fn prefix_alone_focuses_the_current_threads_session_and_selects_its_row() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/project", "Project"]);
    for (name, prompt) in [("Alpha", "First task"), ("Beta", "Second task")] {
        orb.run(&[
            "park",
            prompt,
            "--session",
            "devbox/project",
            "--name",
            name,
        ]);
    }

    let rig = Rig::start(&orb);
    rig.server.run(&["set", "-g", "prefix2", "C-g"]);
    rig.install();
    let client = rig.attach("plain");
    client.keys(&["C-g", "a"]);
    client.shows("[2] Beta");
    client.keys(&["2"]);
    client.shows("Second task");
    let started = std::time::Instant::now();
    client.keys(&["C-g"]);
    client.shows("[0] Alpha");
    assert!(
        started.elapsed() < std::time::Duration::from_millis(200),
        "prefix took {:?} to display the thread list",
        started.elapsed()
    );
    client.shows("* [1] Beta");
    assert!(
        !rig.terminals
            .run(&["capture-pane", "-p", "-t", &client.pane])
            .contains("devbox / default")
    );
    client.keys(&["Enter"]);
    client.shows("Second task");

    client.keys(&["C-b", "Up", "Enter"]);
    client.shows("First task");
    client.keys(&["C-b"]);
    client.shows("* [0] Alpha");
    client.keys(&["Down", "C-b", ","]);
    client.shows("› Beta");
    client.keys(&["C-u", "Gamma", "Enter"]);
    client.shows("[1] Gamma");
    client.shows("* [0] Alpha");
    client.keys(&["Enter"]);
    client.shows("[Project]  Gamma*");
    client.shows("Second task");
    assert_eq!(orb.run(&["status"])["summary"]["thread_name"], "default");
}

#[test]
fn prefix_d_archives_in_orbmux_and_prefix_a_still_switches_views() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    rig.server.run(&["set", "-g", "prefix2", "C-g"]);
    let detach = || rig.server.run(&["list-keys", "-T", "prefix", "d"]);
    let native = detach();
    rig.install();
    assert_eq!(detach(), native);

    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-b", "a"]);
    client.shows("Enter open");
    client.keys(&["Enter", "?"]);
    client.shows("Ctrl+b d archive thread");
    client.keys(&["Escape"]);
    client.shows("Esc dashboard");
    client.keys(&["i", "draft"]);
    client.shows("› draft");
    client.keys(&["C-g"]);
    client.shows("[0] default");
    client.shows("Ctrl+b d archive");
    client.keys(&["d"]);
    client.shows("No threads");
    assert_eq!(orb.run(&["status"])["summary"]["archived"], true);
    assert_eq!(orb.run(&["session", "devbox/default"])["archived"], false);

    client.keys(&["A", "r", "Enter"]);
    client.shows("› draft");
    client.keys(&["Escape"]);
    client.shows("Esc dashboard");
    client.keys(&["Escape"]);
    client.shows("Enter open");
    client.keys(&["C-b", "d"]);
    client.shows("No threads");
    assert_eq!(orb.run(&["status"])["summary"]["archived"], true);
    client.keys(&["C-b", "s"]);
    client.shows("Active sessions");
    client.keys(&["C-b", "d"]);
    client.shows("Archived devbox / default.");
    client.keys(&["C-b", "a"]);
    client.at(&source);
}

#[test]
fn configured_switch_on_d_takes_priority_over_archive() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    rig.server.run(&["set", "-g", "@orbmux-key", "d"]);
    rig.install();
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-b", "d"]);
    let frame = client.orbmux_frame();
    assert!(frame.contains("Ctrl+b d switch view"));
    assert!(frame.contains("a archive"));
    assert!(!frame.contains("Ctrl+b d archive"));
    client.keys(&["C-b", "d"]);
    client.at(&source);
    assert_eq!(orb.run(&["status"])["summary"]["archived"], false);
}

#[test]
fn numbers_open_sessions_and_threads_with_the_viewing_sessions_base_index() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/a", "Archived project"]);
    orb.run(&["archive-session", "devbox/a"]);
    orb.run(&["create-session", "devbox/b", "Billing"]);
    for (name, prompt) in [("First", "Check totals"), ("Second", "Check invoices")] {
        orb.run(&["park", prompt, "--session", "devbox/b", "--name", name]);
    }

    let rig = Rig::start(&orb);
    rig.server.run(&["set", "-t", "plain:", "base-index", "1"]);
    rig.server.run(&["set", "-g", "prefix2", "C-g"]);
    rig.install();
    let client = rig.attach("plain");
    client.keys(&["C-g", "a"]);
    client.shows("[3] default");
    client.keys(&["3", "i", "4"]);
    client.shows("› 4");
    client.keys(&["C-g", "2"]);
    client.shows("Check invoices");
    client.keys(&["C-g", "3"]);
    client.shows("› 4");
    client.keys(&["Escape"]);
    client.shows("Esc dashboard");
    client.keys(&["C-g", "s"]);
    client.shows("[1] Billing");
    client.keys(&["0", "9", "1"]);
    client.shows("Esc sessions");
    client.shows("[2] Second");
    client.keys(&["2"]);
    client.shows("Check invoices");
    client.keys(&["C-g", "1"]);
    client.shows("Check totals");
    client.keys(&["Escape"]);
    client.shows("Esc sessions");
    client.keys(&["Escape"]);
    client.shows("Active sessions");
    client.keys(&["Tab"]);
    client.shows("[1] Archived project");
    client.keys(&["1"]);
    client.shows("No threads");
    client.keys(&["Escape"]);
    client.shows("Archived sessions");
    client.keys(&["Tab", "2"]);
    client.shows("[1] default");
    client.keys(&["1", "i", "123"]);
    client.shows("› 123");
    client.keys(&["C-g", "s", "1", "2"]);
    client.shows("Check invoices");
    client.keys(&["C-g", "s", "2", "1"]);
    client.shows("› 123");
}

#[test]
fn only_the_switch_shortcut_returns_the_dashboard_to_tmux() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    rig.install();
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-b", "a"]);
    client.shows("Enter open");

    for key in ["Escape", "q", "C-c"] {
        client.keys(&[key]);
        client.keys(&["Enter"]);
        client.shows("Esc dashboard");
        assert!(client.where_am_i().is_empty(), "{key} returned to tmux");
        client.keys(&["Escape"]);
        client.shows("Enter open");
    }

    client.keys(&["C-b", "a"]);
    client.at(&source);
}

#[test]
fn switching_views_gives_the_terminal_to_orbmux_and_resumes_each_client() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    let tm = &rig.server;
    rig.terminals.run(&["set-environment", "-gu", "NO_COLOR"]);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    tm.run(&["set", "-g", "@orbmux-key", "F2"]);
    tm.run(&["set", "-g", "@orbmux-reply-key", "r"]);
    tm.run(&["set", "-gw", "pane-active-border-style", "fg=colour201"]);
    tm.run(&["new-session", "-ds", "other", "/bin/sh"]);
    let a = rig.attach("plain");
    let b = rig.attach("other");
    let editor = a.where_am_i();
    let other = b.where_am_i();
    let panes = || {
        tm.run(&[
            "list-panes",
            "-a",
            "-F",
            "#{session_id} #{window_id} #{pane_id}",
        ])
    };
    let before = panes();
    rig.install();
    a.keys(&["C-a", "F2"]);
    a.shows("Enter open");
    assert_eq!(panes(), before);
    assert!(a.where_am_i().is_empty(), "tmux still owns the terminal");
    b.at(&other);
    a.keys(&["Enter", "r"]);
    a.text("unsent reply");
    a.shows("› unsent reply");
    assert!(
        rig.terminals
            .run(&["capture-pane", "-ep", "-t", &a.pane])
            .contains("38;5;201")
    );
    a.keys(&["C-a", "F2"]);
    a.at(&editor);
    b.keys(&["C-a", "F2"]);
    b.shows("Enter open");
    a.keys(&["C-a", "F2"]);
    a.shows("› unsent reply");
    b.keys(&["C-a", "F2"]);
    b.at(&other);
    a.keys(&["C-a", "F2"]);
    a.at(&editor);
    assert_eq!(panes(), before);
}

#[test]
fn cold_start_survives_tmux_shutdown_and_standalone_clients_reuse_the_daemon() {
    let orb = Orb::new();
    let rig = Rig::start(&orb);
    let client = rig.attach("plain");
    rig.install();
    let start = || orb.command().arg("start").status().unwrap();
    client.keys(&["C-b", "a"]);
    std::thread::scope(|scope| {
        let other = scope.spawn(start);
        assert!(start().success());
        assert!(other.join().unwrap().success());
    });
    let log = || fs::read_to_string(orb.dir.join("orb.log")).unwrap();
    let startup = log();
    let (_, pid) = startup.trim_end().rsplit_once("(pid ").unwrap();
    let pid: i32 = pid.trim_end_matches(')').parse().unwrap();
    struct Daemon(i32);
    impl Drop for Daemon {
        fn drop(&mut self) {
            unsafe {
                libc::kill(self.0, libc::SIGTERM);
            }
        }
    }
    let _daemon = Daemon(pid);
    assert_eq!(unsafe { libc::getsid(pid) }, pid);
    client.shows("Enter open");
    assert_eq!(rig.windows("plain"), 1);
    assert_eq!(
        rig.server.run(&["list-sessions", "-F", "#{session_name}"]),
        "plain"
    );
    let before = orb.run(&["list"]);
    rig.server.run(&["kill-server"]);
    client.keys(&["C-b", "a"]);
    client.shows("original tmux server has closed");
    client.keys(&["Enter"]);
    client.shows("Write a prompt");
    assert_eq!(orb.run(&["list"]), before);

    let config_home = orb.dir.join("config home");
    fs::create_dir(&config_home).unwrap();
    std::os::unix::fs::symlink(&orb.dir, config_home.join("orbmux")).unwrap();
    let standalone = rig.terminals.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "env",
        "-u",
        "TMUX",
        "-u",
        "TMUX_PANE",
        "PATH=/nonexistent",
        &format!("XDG_CONFIG_HOME={}", config_home.display()),
        env!("CARGO_BIN_EXE_orbmux"),
    ]);
    rig.terminals.shows(&standalone, "Enter open");
    let plan = orb.run(&["delete-session", "devbox/default"]);
    orb.run(&[
        "delete-session",
        "devbox/default",
        "--confirm",
        plan["confirmation"].as_str().unwrap(),
    ]);
    rig.terminals.shows(&standalone, "n new session");
    rig.terminals.keys(&standalone, &["n"]);
    rig.terminals.shows(&standalone, "Session name");
    rig.terminals.keys(&standalone, &["Standalone", "Enter"]);
    rig.terminals.shows(&standalone, "devbox / Standalone");
    rig.terminals.keys(&standalone, &["n"]);
    rig.terminals.shows(&standalone, "New thread / Standalone");
    rig.terminals.keys(&standalone, &["First draft", "F5"]);
    rig.terminals.shows(&standalone, "First draft");
    let session = native::session_named(&orb, "Standalone");
    assert_eq!(orb.run(&["list"])[0]["session_id"], session["session_id"]);
    rig.terminals.keys(&standalone, &["q"]);
    assert!(
        Command::new(env!("CARGO_BIN_EXE_orbmux"))
            .env("XDG_CONFIG_HOME", config_home)
            .arg("start")
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(log(), startup);
}

#[test]
fn tmux_keeps_native_bindings_and_orbmux_uses_them_in_its_own_sessions() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    let tm = &rig.server;
    tm.run(&["set", "-g", "prefix2", "C-g"]);
    for (old, new, args) in [
        ("c", "F6", vec!["new-window"]),
        ("w", "F7", vec!["choose-tree", "-Zw"]),
        ("s", "F3", vec!["choose-tree", "-Zs"]),
    ] {
        tm.run(&["unbind", old]);
        tm.run(&[&["bind", new][..], args.as_slice()].concat());
    }
    let bindings = || ["F3", "F6", "F7"].map(|key| tm.run(&["list-keys", "-T", "prefix", key]));
    let native = bindings();
    rig.install();
    rig.install();
    assert_eq!(bindings(), native);
    let client = rig.attach("plain");
    client.prompt("C-b", ":", "new -s editor");
    client.keys(&["C-b", "F6"]);
    native::until(|| rig.windows("editor"), |n| *n == 2);
    let source = client.where_am_i();
    let layout = || {
        tm.run(&[
            "list-panes",
            "-a",
            "-F",
            "#{session_id} #{window_id} #{pane_id}",
        ])
    };
    let panes = layout();
    client.keys(&["C-g", "a"]);
    client.shows("Enter open");
    client.keys(&["C-g", "F7"]);
    client.shows("New workspace…");
    client.keys(&["End", "Enter"]);
    client.text("Orbit");
    client.keys(&["Enter"]);
    client.shows("Orbit · No sessions");
    client.keys(&["C-g", "F3", "n"]);
    client.shows("Session name");
    client.text("first feature");
    client.keys(&["Enter"]);
    client.shows("devbox / first feature");
    client.keys(&["C-g", "F6"]);
    client.text("Independent draft");
    client.keys(&["F5"]);
    client.shows("Independent draft");
    client.keys(&["Enter"]);
    client.shows("Enter send draft");
    client.keys(&["C-g", "a"]);
    client.at(&source);
    assert_eq!(layout(), panes);
    let sessions = orb.run(&["list-sessions"]);
    assert!(
        sessions
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["session_name"] != "editor")
    );
    let created = native::session_named(&orb, "first feature");
    assert!(
        orb.run(&["list"])
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["thread_name"] == "Independent draft"
                && r["session_id"] == created["session_id"])
    );
}

#[test]
fn legacy_tmux_hooks_and_tags_cannot_select_or_modify_an_orb_session() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/feature", "Catalog feature"]);
    let catalog = orb.run(&["list-sessions"]);
    let rig = Rig::start(&orb);
    let tm = &rig.server;
    tm.run(&["set", "-g", "@orbmux-native-sessions", "on"]);
    tm.run(&[
        "set-hook",
        "-g",
        "session-created[805]",
        "run-shell 'bash #{q:@orbmux-script} register #{q:hook_session}'",
    ]);
    tm.run(&[
        "set-hook",
        "-g",
        "session-renamed[805]",
        "run-shell 'bash #{q:@orbmux-script} sync-session #{q:hook_session}'",
    ]);
    tm.run(&[
        "set-hook",
        "-g",
        "session-renamed[99]",
        "set-option -g @user-renamed yes",
    ]);
    rig.install();
    rig.install();
    for hook in ["session-created", "session-renamed"] {
        assert!(
            !tm.run(&["show-hooks", "-g", hook])
                .contains("@orbmux-script")
        );
    }

    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-b", "a"]);
    client.select_row(&orb, "default");
    client.keys(&["C-b", "a"]);
    client.at(&source);
    tm.run(&["new-session", "-ds", "another"]);
    tm.run(&["set", "-t", "another:", "@orbmux-session", "devbox/feature"]);
    tm.run(&["rename-session", "-t", "another:", "editor"]);
    tm.run(&["switch-client", "-c", &client.tty, "-t", "editor:"]);
    assert_eq!(tm.run(&["show", "-gv", "@user-renamed"]), "yes");
    assert_eq!(orb.run(&["list-sessions"]), catalog);
    client.keys(&["C-b", "a"]);
    client.shows("Esc dashboard");
    client.keys(&["C-b", "c"]);
    client.shows("New thread / default");
    client.text("Draft after changing tmux sessions");
    client.keys(&["F5"]);
    client.shows("Enter open");
    client.shows("Draft after changing tmux");
    let rows = orb.run(&["list"]);
    let draft = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["thread_name"] == "Draft after changing tmux sessions")
        .unwrap();
    assert_eq!(draft["session_id"], "default");
    let before_close = orb.run(&["list-sessions"]);
    tm.run(&["kill-session", "-t", "editor:"]);
    assert_eq!(orb.run(&["list-sessions"]), before_close);
}

#[test]
fn the_optional_command_shell_uses_the_same_terminal_handoff() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    rig.server.run(&["set", "-g", "@orbmux-view", "shell"]);
    rig.server.run(&["set", "-g", "@orbmux-key", "F2"]);
    rig.install();
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-b", "F2"]);
    client.shows("Run orbmux for the dashboard");
    assert!(client.where_am_i().is_empty());
    client.keys(&["C-b", "F2"]);
    client.at(&source);
    assert_eq!(rig.windows("plain"), 1);
}

#[test]
fn a_direct_orbmux_client_can_visit_tmux_and_resume_its_reader() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    rig.install();
    let socket_dir = orb.dir.join(format!("tmux-{}", unsafe { libc::getuid() }));
    fs::create_dir(&socket_dir).unwrap();
    fs::set_permissions(&socket_dir, fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(&rig.server.0, socket_dir.join("default")).unwrap();
    let p = rig.terminals.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "env",
        "-u",
        "TMUX",
        "-u",
        "TMUX_PANE",
        &format!("TMUX_TMPDIR={}", orb.dir.display()),
        env!("CARGO_BIN_EXE_orbmux"),
        "-c",
        orb.config.to_str().unwrap(),
    ]);
    rig.terminals.shows(&p, "Enter open");
    rig.terminals.keys(&p, &["Enter", "i", "hello"]);
    rig.terminals.shows(&p, "› hello");
    rig.terminals.keys(&p, &["C-b", "a"]);
    native::until(
        || rig.server.run(&["list-clients", "-F", "#{session_name}"]),
        |s| s == "plain",
    );
    rig.terminals.keys(&p, &["C-b", "a"]);
    rig.terminals.shows(&p, "› hello");
    assert_eq!(rig.server.run(&["list-clients"]), "");
    assert_eq!(rig.windows("plain"), 1);
    rig.terminals.keys(&p, &["C-c"]);
    native::until(
        || rig.terminals.run(&["list-panes", "-a", "-F", "#{pane_id}"]),
        |panes| !panes.lines().any(|id| id == p),
    );
}

#[test]
fn prompt_uses_tmux_editor_when_attaching_client_has_none() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    for name in ["EDITOR", "VISUAL"] {
        rig.terminals.run(&["set-environment", "-g", name, ""]);
    }
    rig.install();
    let client = rig.attach("plain");
    client.keys(&["C-b", "a"]);
    client.shows("Enter open");
    rig.server.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        r#"sh -c 'echo tmux-edit > "$1"' editor"#,
    ]);
    client.keys(&["Enter", "i", "C-g"]);
    client.shows("› tmux-edit");
}

#[test]
fn native_reply_selection_and_undo_survive_split_resize_zoom_and_tmux_handoff() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    rig.server.run(&["set", "-g", "prefix", "C-a"]);
    rig.install();
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-a", "a"]);
    client.shows("Enter open");
    client.keys(&["Enter", "i"]);
    client.text("keep old");
    client.shows("› keep old");
    client.keys(&["F3"]);
    client.shows("NORMAL");
    client.keys(&["A", "Enter"]);
    client.text("界xnew");
    client.shows("界xnew");
    client.keys(&["Escape"]);
    client.shows("NORMAL");
    // Select from the first letter of "old" through the x after the wide character.
    client.keys(&["gg", "0", "w", "v", "j", "0", "l"]);
    client.shows("VISUAL");
    client.keys(&["C-a", "%"]);
    client.shows("▶ Pane 2");
    client.keys(&["Enter", "i"]);
    client.text("other draft");
    client.shows("› other draft");
    client.keys(&["C-a", "Left"]);
    client.shows("▶ Pane 1");
    let resize = |width| {
        rig.terminals
            .run(&["resize-window", "-t", &client.pane, "-x", width]);
    };
    resize("42");
    client.shows("small terminal");
    client.shows("VISUAL");
    resize("50");
    client.shows("› other draft");
    client.keys(&["C-a", "z"]);
    client.shows("▶ Pane 1 · zoom");
    client.keys(&["C-a", "a"]);
    client.at(&source);
    client.keys(&["C-a", "a"]);
    client.shows("▶ Pane 1 · zoom");
    client.shows("VISUAL");

    client.keys(&["d"]);
    client.shows("keep new");
    client.keys(&["u"]);
    client.shows("界xnew");
    client.keys(&["u", "G", "A", "!"]);
    client.shows("keep old!");
    client.keys(&["F3", "C-a", "z"]);
    client.shows("› keep old!");
    client.shows("› other draft");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn nested_splits_route_input_and_keep_drafts_across_zoom_and_handoff() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    rig.install();
    let client = rig.attach("plain");
    let capture = || {
        rig.terminals
            .run(&["capture-pane", "-p", "-t", &client.pane])
    };
    client.keys(&["C-b", "a"]);
    client.shows("Enter open");
    client.keys(&["Enter", "i"]);
    client.text("left");
    client.shows("› left");
    client.keys(&["C-b"]);
    client.shows("[0] default");
    client.keys(&["%"]);
    client.shows("▶ Pane 2");
    assert!(capture().lines().next().unwrap().contains("Pane 1"));
    client.keys(&["Enter", "i"]);
    client.text("right");
    client.shows("› right");
    let resize = |width| {
        rig.terminals
            .run(&["resize-window", "-t", &client.pane, "-x", width]);
    };
    resize("42");
    client.shows("small terminal");
    assert!(!capture().contains("left"));
    client.keys(&["C-b", "%"]);
    client.shows("Pane too small to split");
    resize("115");
    client.shows("› left");
    client.keys(&["C-b", "Left", "!"]);
    client.shows("› left!");
    assert!(capture().contains("› right"));
    client.keys(&["C-b", "Right", "C-b", "\""]);
    client.shows("▶ Pane 3");
    assert!(capture().lines().skip(8).any(|l| l.contains("Pane 3")));
    client.keys(&["C-b", "Up", "C-b", "z"]);
    client.shows("▶ Pane 2 · zoom");
    assert!(!capture().contains("left!"));
    client.keys(&["C-b", "a"]);
    client.shows("$");
    client.keys(&["C-b", "a"]);
    client.shows("▶ Pane 2 · zoom");
    client.keys(&["C-b", "z", "C-b", "o", "C-b", "x"]);
    client.shows("Close pane?");
    client.keys(&["n"]);
    client.shows("▶ Pane 3");
    client.keys(&["C-b", "x", "y"]);
    client.shows("▶ Pane 2");
    assert!(!capture().contains("Pane 3"));
    client.keys(&["C-b", "x", "y", "!"]);
    client.shows("› left!!");
    assert!(!capture().contains("Pane 1"));
}
