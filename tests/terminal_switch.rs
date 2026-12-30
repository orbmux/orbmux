mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;
#[path = "common/native.rs"]
#[allow(dead_code)]
mod native;
#[path = "common/plug.rs"]
mod plug;
#[path = "common/tmux.rs"]
#[allow(dead_code)]
mod tmux;

use common::Orb;
use native::Rig;
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

fn plugin_profile(rig: &Rig, orb: &Orb) {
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
}

#[test]
fn lua_dashboard_owns_the_first_frame_and_returns_to_the_same_tmux_pane() {
    let mut laptop = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&laptop, &dev);
    dev.start();
    laptop.start();
    dev.run(&["say", "Permission scope"]);

    let config = plug::config(&laptop.dir);
    fs::write(
        config.join("init.lua"),
        r#"require("plug").dashboard({ plugin = "home.lua", view = "inbox" })"#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/home.lua"),
        r#"
        orb.ui.dashboard("inbox", function()
          local buf = orb.buf.get_or_create("inbox", {editable=false})
          orb.keymap.set("j", function(ctx) return ctx.regions[2].id end, {buffer=buf})
          local function draw(c, threads, query)
            c:region("summary", 1, 1, c.width, 1)
            c:text(1, 1, "My Lua dashboard [" .. query .. "]")
            local row = 2
            for i, t in ipairs(threads) do
              if t.execution_host:sub(1, #query) == query then
                local active = c:thread(i, row, 1, c.width, 1)
                local status = t.online and (t.pending_request or t.status) or "offline"
                c:text(row, 1, (active and "> " or "  ") ..
                  t.execution_host .. "/" .. t.thread_id .. " " .. status)
                row = row + 1
              end
            end
          end
          return buf, {regions=draw, threads=true, filter=true}
        end)
        "#,
    )
    .unwrap();

    let rig = Rig::start(&laptop);
    let tm = &rig.terminals;
    plugin_profile(&rig, &laptop);
    rig.server.run(&["set", "-g", "prefix", "C-a"]);
    rig.server.run(&["set", "-g", "@orbmux-key", "F2"]);
    rig.install();
    let source = rig
        .server
        .run(&["split-window", "-P", "-F", "#{pane_id}", "/bin/sh"]);
    let client = rig.attach("plain");
    client.at(&source);

    // A final capture cannot detect a native dashboard painted for just one frame.
    let trace = laptop.dir.join("frames");
    tm.run(&[
        "pipe-pane",
        "-t",
        &client.pane,
        &format!("cat > '{}'", trace.display()),
    ]);
    client.keys(&["C-a", "F2"]);
    // Terminal::draw clears each changed row and ends the frame by hiding
    // or showing the caret. Ignore the preceding tmux detach sequence.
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
    assert!(first.contains("My Lua dashboard []"), "{first:?}");
    assert!(!first.contains("[0] main"), "{first:?}");

    client.shows("My Lua dashboard []");
    client.keys(&["q"]);
    client.shows("Ctrl+a F2 return to tmux");
    client.shows("laptop/main");
    client.shows("devbox/main question");
    client.keys(&["/dev", "Enter"]);
    client.shows("My Lua dashboard [dev]");
    assert!(!tm.capture(&client.pane).contains("laptop/main"));
    // Choose a noninitial region so Backspace cannot pass by rebuilding the view.
    client.keys(&["j"]);
    client.shows("> devbox/main question");
    let before = dev.run(&["status"]);
    assert!(!before["summary"]["pending_request"].is_null());
    client.keys(&["Enter"]);
    client.shows("Question on devbox");
    client.keys(&["BSpace"]);
    client.shows("My Lua dashboard [dev]");
    client.shows("> devbox/main question");
    let after = dev.run(&["status"]);
    assert_eq!(
        after["summary"]["pending_request"],
        before["summary"]["pending_request"]
    );
    assert_eq!(after["turns"], before["turns"]);

    dev.stop();
    client.shows("> devbox/main offline");
    client.keys(&["Enter"]);
    client.shows("devbox is offline");
    assert_eq!(laptop.run(&["status"])["turns"], serde_json::json!([]));
    client.keys(&["C-a", "F2"]);
    client.at(&source);
    assert_eq!(rig.windows("plain"), 1);
}

#[test]
fn client_tabs_keep_workspace_selection_and_zoom_across_tmux_handoff() {
    let mut orb = Orb::new();
    orb.start();
    for (session, name) in [("devbox/build", "Build"), ("devbox/release", "Release")] {
        orb.run(&["create-session", session, name]);
        orb.run(&["park", "Review", "--session", session, "--name", name]);
    }
    let workspaces = orb.dir.join("workspaces.json");
    let groups = r#"{"Atlas":["devbox/build"],"Billing":["devbox/release"]}"#;
    fs::write(&workspaces, groups).unwrap();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"
        local plug = require('plug')
        plug.dashboard({plugin='inbox.lua',view='home'})
        plug.tabs({keys={['<prefix>N']='next'}})
        "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/inbox.lua"),
        r#"
        orb.ui.dashboard("home", function()
          local b = orb.buf.get_or_create("inbox", {editable=false})
          orb.keymap.set("j", function(ctx) return ctx.regions[2].id end, {buffer=b})
          local function draw(c, threads, query)
            c:region("header", 1, 1, c.width, 1)
            c:text(1, 1, "Inbox [" .. query .. "] " .. #threads)
            for i, t in ipairs(threads) do
              local chosen = c:thread(i, i + 1, 1, c.width, 1)
              c:text(i + 1, 1, (chosen and "> " or "  ") .. t.thread_name)
            end
          end
          return b, {threads=true, filter=true, regions=draw}
        end)
        "#,
    )
    .unwrap();

    let rig = Rig::start(&orb);
    plugin_profile(&rig, &orb);
    rig.server.run(&["set", "-g", "prefix", "C-a"]);
    rig.install();
    let source = rig
        .server
        .run(&["split-window", "-P", "-F", "#{pane_id}", "/bin/sh"]);
    let client = rig.attach("plain");
    client.at(&source);
    let geometry = || {
        rig.server.run(&[
            "list-panes",
            "-a",
            "-F",
            "#{window_id} #{window_layout} #{pane_id}",
        ])
    };
    let original = geometry();
    let command = |cmd| rig.terminals.command(&client.pane, cmd);
    client.keys(&["C-a", "a"]);
    client.shows("Inbox [] 3");
    client.keys(&["C-a", "%"]);
    client.shows("▶ Pane 2");
    client.keys(&["C-a", "w"]);
    client.shows("[2] Atlas");
    client.keys(&["2"]);
    client.shows("Inbox [] 1");
    client.keys(&["/first", "Enter", "C-a", "z"]);
    client.shows("Inbox [first] 1");
    client.keys(&["j"]);
    client.shows("> Build");

    command("Tab new review");
    client.shows("Tab 2 · review");
    client.shows("Inbox [] 1");
    client.keys(&["C-a", "w"]);
    client.shows("[3] Billing");
    client.keys(&["3"]);
    client.shows("  Release");
    client.keys(&["/second", "Enter"]);
    client.shows("Inbox [second] 1");
    client.keys(&["C-a", "a"]);
    client.at(&source);
    assert_eq!(geometry(), original);

    client.keys(&["C-a", "a"]);
    client.shows("Tab 2 · review");
    client.shows("Inbox [second] 1");
    client.keys(&["j"]);
    client.shows("> Release");
    command("Tab prev");
    client.shows("Tab 1 · main");
    client.shows("▶ Pane 2 · zoom");
    client.shows("Inbox [first] 1");
    client.shows("> Build");
    client.keys(&["C-a", "N"]);
    client.shows("Tab 2 · review");
    client.shows("Inbox [second] 1");
    client.shows("> Release");
    assert!(!rig.terminals.capture(&client.pane).contains("Pane 2"));
    client.keys(&["C-a", "a"]);
    client.at(&source);
    assert_eq!(geometry(), original);
    assert_eq!(fs::read_to_string(workspaces).unwrap(), groups);
}

#[test]
fn slow_tab_chord_restores_the_original_reader_and_updates_hidden_prefixes() {
    let mut orb = Orb::new();
    orb.start();
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        r#"require('plug').tabs({keys={['<prefix>T']='new review', ['<prefix>N']='next'}})"#,
    )
    .unwrap();
    let rig = Rig::start(&orb);
    plugin_profile(&rig, &orb);
    rig.install();
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-b", "a"]);
    client.show_all_threads();
    client.shows("Enter open");
    client.keys(&["Enter", "i"]);
    client.text("in progress");
    client.shows("› in progress");

    // Let the prefix show the session list before completing the chord.
    // That temporary list still belongs to the reader in the first tab.
    client.keys(&["C-b"]);
    client.shows("[0] default");
    client.keys(&["T"]);
    client.shows("Tab 2 · review");
    client.shows("Enter open");
    assert!(!rig.terminals.capture(&client.pane).contains("in progress"));
    client.keys(&["C-b", "a"]);
    client.at(&source);
    rig.server.run(&["set", "-g", "prefix", "C-a"]);
    client.keys(&["C-a", "a"]);
    client.shows("Tab 2 · review");
    client.keys(&["C-a", "N"]);
    client.shows("Tab 1 · main");
    client.shows("› in progress");
    client.text("!");
    client.shows("› in progress!");
    client.keys(&["C-a", "N"]);
    client.shows("Tab 2 · review");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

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
    tm.shows(&pane, "Active sessions");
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
    client.show_all_threads();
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
fn reattaching_after_tmux_detach_highlights_the_last_orbmux_session() {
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
    client.show_all_threads();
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
    assert!(
        frame.contains("Active sessions") && frame.contains("Renamed"),
        "{frame}"
    );
    assert!(
        !frame.contains("Alpha") && !frame.contains("Beta"),
        "{frame}"
    );
    next.keys(&["Enter"]);
    next.shows("devbox / Renamed");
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
    client.show_all_threads();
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
    client.show_all_threads();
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
    client.show_all_threads();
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
    client.keys(&["1", "i"]);
    client.shows("› 4");
    client.keys(&["123"]);
    client.shows("› 4123");
    client.keys(&["C-g", "s", "1", "2"]);
    client.shows("Check invoices");
    client.keys(&["C-g", "s", "2", "1"]);
    client.shows("› 4123");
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
    client.show_all_threads();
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
    a.show_all_threads();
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
    b.show_all_threads();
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
    client.show_all_threads();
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
    rig.terminals.shows(&standalone, "Active sessions");
    let plan = orb.run(&["delete-session", "devbox/default"]);
    orb.run(&[
        "delete-session",
        "devbox/default",
        "--confirm",
        plan["confirmation"].as_str().unwrap(),
    ]);
    rig.terminals.shows(&standalone, "No active sessions");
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
    client.show_all_threads();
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
    client.show_all_threads();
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
    rig.terminals.shows(&p, "Active sessions");
    rig.terminals.keys(&p, &["Enter"]);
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
    client.show_all_threads();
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
fn ctrl_g_reply_survives_split_resize_zoom_and_tmux_handoff() {
    let mut orb = Orb::new();
    orb.start();
    let rig = Rig::start(&orb);
    rig.server.run(&["set", "-g", "prefix", "C-a"]);
    rig.terminals.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        r#"sh -c 'echo 界new >> "$1"' editor"#,
    ]);
    rig.install();
    let client = rig.attach("plain");
    let source = client.where_am_i();
    client.keys(&["C-a", "a"]);
    client.show_all_threads();
    client.shows("Enter open");
    client.keys(&["Enter", "i"]);
    client.text("keep this");
    client.keys(&["C-g"]);
    client.shows("› keep this");
    client.shows("界new");
    client.keys(&["C-a", "%"]);
    client.shows("▶ Pane 2");
    client.keys(&["Enter", "i"]);
    // Both panes now edit the same document. Inserting before the first
    // pane's caret should leave it after the line returned by Ctrl+G.
    client.keys(&["Home"]);
    client.text("shared ");
    let shared = |line: &str| {
        native::until(
            || rig.terminals.capture(&client.pane),
            |frame| frame.matches(line).count() == 2,
        );
    };
    shared("shared 界new");
    client.keys(&["C-a", "Left"]);
    client.shows("▶ Pane 1");
    let resize = |width| {
        rig.terminals
            .run(&["resize-window", "-t", &client.pane, "-x", width]);
    };
    resize("42");
    client.shows("small terminal");
    client.shows("shared 界new");
    resize("50");
    shared("shared 界new");
    client.keys(&["C-a", "z"]);
    client.shows("▶ Pane 1 · zoom");
    client.keys(&["C-a", "a"]);
    client.at(&source);
    client.keys(&["C-a", "a"]);
    client.shows("▶ Pane 1 · zoom");
    client.shows("› keep this");
    client.text("!");
    client.shows("shared 界new!");
    client.keys(&["C-a", "z"]);
    client.shows("› keep this");
    shared("shared 界new!");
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
    client.show_all_threads();
    client.shows("Enter open");
    client.keys(&["Enter", "i"]);
    client.text("left");
    client.shows("› left");
    client.keys(&["C-b"]);
    client.shows("[0] default");
    client.keys(&["%"]);
    client.shows("▶ Pane 2");
    assert!(capture().lines().next().unwrap().contains("Pane 1"));
    // Open an independent, uncreated prompt. Reopening the same thread
    // would show the first pane's draft in both places.
    client.keys(&["C-b", "c"]);
    client.shows("New thread / default");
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
