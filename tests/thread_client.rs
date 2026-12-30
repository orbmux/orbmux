mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use serde_json::{Value, json};
use std::{
    fs,
    thread::sleep,
    time::{Duration, Instant},
};
use tmux::Tmux;

impl Tmux {
    fn for_orb(orb: &Orb) -> Self {
        let tm = Self(orb.dir.join("test.sock"));
        tm.run(&[
            "-f",
            "/dev/null",
            "new-session",
            "-d",
            "-x",
            "100",
            "-y",
            "32",
            "-s",
            "editor",
            "/bin/sh",
        ]);
        // Exercise the bundled UI without loading personal plugins or drafts.
        for (name, dir) in [
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_STATE_HOME", "state"),
        ] {
            tm.run(&[
                "set-environment",
                "-g",
                name,
                orb.dir.join(dir).to_str().unwrap(),
            ]);
        }
        tm
    }

    fn type_text(&self, pane: &str, text: &str) {
        self.run(&["send-keys", "-t", pane, "-l", text]);
    }

    fn capture(&self, pane: &str) -> String {
        self.run(&["capture-pane", "-p", "-t", pane])
    }

    fn close(&self, pane: &str) {
        self.keys(pane, &["q"]);
        let deadline = Instant::now() + Duration::from_secs(4);
        while self
            .run(&["list-panes", "-a", "-F", "#{pane_id}"])
            .lines()
            .any(|p| p == pane)
        {
            assert!(Instant::now() < deadline, "dashboard {pane} did not close");
            sleep(Duration::from_millis(20));
        }
    }
}

fn codex_fixture() -> Orb {
    let orb = Orb::new();
    let mut config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    config["provider"] = json!("codex");
    config["worker"] = json!([
        "python3",
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/codex_stdio.py")
    ]);
    fs::write(&orb.config, config.to_string()).unwrap();
    orb
}

fn scripted_orb() -> Orb {
    let mut orb = codex_fixture();
    orb.start();
    orb
}

#[tokio::test]
async fn reader_combines_adjacent_deltas_only_within_the_same_turn() {
    let mut orb = Orb::new();
    orb.start();
    orb.stop();
    let path = orb.dir.join("state.json");
    let mut catalog: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let events = json!([
        {"at":1, "turn_id":"a", "kind":"agent_delta", "text":"one "},
        {"at":2, "turn_id":"a", "kind":"agent_delta", "text":"two"},
        {"at":3, "turn_id":"a", "kind":"activity", "text":"Ran tests"},
        {"at":4, "turn_id":"a", "kind":"command_detail", "text":"4 passed"},
        {"at":5, "turn_id":"a", "kind":"agent_delta", "text":"three"},
        {"at":6, "turn_id":"b", "kind":"agent_delta", "text":"four"}
    ]);
    catalog["threads"]["devbox/default"]["history"] = events.clone();
    fs::write(&path, catalog.to_string()).unwrap();
    orb.start();
    let config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    let snapshot = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .get(format!(
            "http://{}/status?reader=true",
            config["listen"].as_str().unwrap()
        ))
        .bearer_auth(config["control_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let compact = snapshot["history"].as_array().unwrap();
    assert_eq!(compact[0]["text"], "one two");
    assert_eq!(&compact[1..], &events.as_array().unwrap()[2..]);
    assert_eq!(orb.run(&["status"])["history"], events);
}

#[test]
fn reader_toggles_all_activity_groups_with_o() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Run both suites"]);
    wait_status(&orb, "devbox/default", "turn_finished");
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--clean", "--thread", "devbox/default"]);
    tm.shows(&pane, "▸ 2 actions | Ran integration tests");
    let collapsed = tm.capture(&pane);
    assert!(collapsed.contains("▸ 2 actions | Ran unit tests"));
    assert!(!collapsed.contains("Built"));

    tm.keys(&pane, &["o"]);
    tm.shows(&pane, "Built unit tests");
    tm.shows(&pane, "Built integration tests");
    tm.shows(&pane, "o collapse all");

    tm.keys(&pane, &["O"]);
    tm.shows(&pane, "▸ 2 actions | Ran unit tests");
    tm.shows(&pane, "Built integration tests");
    tm.shows(&pane, "o expand all");
    tm.keys(&pane, &["o"]);
    tm.shows(&pane, "Built unit tests");
    tm.shows(&pane, "Built integration tests");

    tm.keys(&pane, &["o"]);
    tm.shows(&pane, "▸ 2 actions | Ran unit tests");
    let closed = tm.capture(&pane);
    assert!(closed.contains("▸ 2 actions | Ran integration tests"));
    assert!(!closed.contains("Built"));
}

#[test]
fn typing_stays_responsive_while_the_periodic_reader_refresh_is_stalled() {
    let mut orb = Orb::new();
    orb.start();
    let config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "before");
    tm.shows(&pane, "› before");

    // Hold the next refresh open until after we see the keystrokes on screen.
    orb.stop();
    let listener = std::net::TcpListener::bind(config["listen"].as_str().unwrap()).unwrap();
    listener.set_nonblocking(true).unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    let (_stall, _) = loop {
        if let Ok(connection) = listener.accept() {
            break connection;
        }
        assert!(Instant::now() < until, "no periodic refresh");
        sleep(Duration::from_millis(10));
    };
    tm.type_text(&pane, " and during");
    let until = Instant::now() + Duration::from_secs(1);
    while !tm.capture(&pane).contains("› before and during") {
        assert!(Instant::now() < until, "refresh blocked the prompt editor");
        sleep(Duration::from_millis(20));
    }
}

#[test]
fn new_thread_commands_configure_the_first_prompt_before_parking() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.type_text(&pane, "/commands");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Set reasoning effort");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "F5 draft");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    tm.type_text(&pane, "/effort");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "/effort high · current");
    tm.keys(&pane, &["Up", "Enter"]);
    tm.shows(&pane, "medium effort");
    tm.type_text(&pane, "Report effort");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "Enter send draft");
    let key = thread_key(&orb, "New thread");
    let state = orb.run(&["--thread", &key, "status"]);
    assert_eq!(state["draft"], "Report effort");
    assert_eq!(state["codex_effort"], "medium");
    assert_eq!(state["turns"], json!([]));
    assert!(orb.run(&["session", "devbox/default"])["directories"]["devbox"].is_null());
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 2);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Running with medium effort");
}

#[test]
fn a_direct_reader_can_jump_to_nine_and_reach_the_next_thread_with_arrows() {
    let mut orb = Orb::new();
    orb.start();
    for i in 0..10 {
        orb.run(&[
            "park",
            &format!("Prompt number {i}"),
            "--session",
            "devbox/default",
            "--name",
            &format!("Draft {i}"),
        ]);
    }
    let tm = Tmux::for_orb(&orb);
    tm.run(&["set", "-g", "@orbmux-bound-sessions", "8"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["C-b", "9"]);
    tm.shows(&pane, "Prompt number 9");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[9] Draft 9");
    tm.keys(&pane, &["Down", "Enter"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["C-b", "8"]);
    tm.shows(&pane, "Active sessions");
    tm.keys(&pane, &["0"]);
    tm.shows(&pane, "Esc sessions");
    tm.keys(&pane, &["8"]);
    tm.shows(&pane, "Prompt number 8");
}

fn thread_key(orb: &Orb, name: &str) -> String {
    let rows = orb.run(&["list"]);
    let mut matches = rows
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["thread_name"] == name);
    let row = matches.next().expect("the new thread should be listed");
    assert!(
        matches.next().is_none(),
        "created more than one thread for {name}"
    );
    format!(
        "{}/{}",
        row["execution_host"].as_str().unwrap(),
        row["thread_id"].as_str().unwrap()
    )
}

#[test]
fn prefix_comma_renames_the_thread_and_preserves_the_reply_being_edited() {
    let mut orb = Orb::new();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    tm.run(&["set", "-g", "prefix2", "C-g"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "keep, this reply");
    tm.keys(&pane, &["C-g", ","]);
    tm.shows(&pane, "Rename thread");
    tm.shows(&pane, "› default");
    tm.keys(&pane, &["C-u", "cancelled", "Escape"]);
    tm.shows(&pane, "› keep, this reply");
    assert_eq!(orb.run(&["status"])["summary"]["thread_name"], "default");

    tm.keys(&pane, &["C-b"]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &[",", "C-u", "Enter"]);
    tm.shows(&pane, "text must contain");
    tm.type_text(&pane, "API, v2");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "API, v2 / default");
    tm.shows(&pane, "› keep, this reply");
    let state = orb.run(&["status"]);
    assert_eq!(state["summary"]["thread_name"], "API, v2");
    assert_eq!(state["turns"], json!([]));
    tm.keys(&pane, &["C-b"]);
    tm.shows(&pane, "[0] API, v2");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "API, v2 / default");
    tm.shows(&pane, "› keep, this reply");
}

fn wait_status(orb: &Orb, key: &str, status: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let state = orb.run(&["--thread", key, "status"]);
        // A final provider event can arrive before the orb releases its active turn.
        if state["summary"]["status"] == status
            && (status != "turn_finished" || state["active"].is_null())
        {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "expected {status} for {key}: {state}"
        );
        sleep(Duration::from_millis(25));
    }
}

#[test]
fn next_waiting_uses_dashboard_order_and_skips_hidden_or_offline_hosts_in_clean_mode() {
    let mut laptop = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&laptop, &dev);
    dev.start();
    laptop.start();
    fs::write(
        laptop.dir.join("workspaces.json"),
        r#"{"Focus":["laptop/main"]}"#,
    )
    .unwrap();
    // The local host is discovered first, but the remote row sorts first
    // within this session. A third request belongs to a different workspace.
    dev.run(&["say", "Permission scope"]);
    wait_status(&dev, "devbox/main", "waiting_for_you");
    let start = |host: &str| {
        let directory = if host == "devbox" { &dev } else { &laptop }
            .dir
            .join("work/callback");
        fs::create_dir(&directory).unwrap();
        let row = laptop.run(&[
            "park",
            "Permission scope",
            "--name",
            "Callback",
            "--session",
            "laptop/main",
            "--host",
            host,
            "--directory",
            directory.to_str().unwrap(),
        ]);
        let key = format!("{host}/{}", row["thread_id"].as_str().unwrap());
        laptop.run(&["--thread", &key, "send"]);
        wait_status(&laptop, &key, "waiting_for_you");
        key
    };
    let local = start("laptop");
    let remote = start("devbox");
    let state = laptop.run(&["--thread", &local, "status"]);
    let turn = state["active"]["id"].as_str().unwrap();
    laptop.run(&["--thread", &local, "answer", turn, "-4", "unit"]);

    let tm = Tmux::for_orb(&laptop);
    let pane = tm.all_threads(&laptop, &["--clean"]);
    tm.shows(&pane, "Grant these permissions");
    tm.keys(&pane, &["C-b", "w"]);
    tm.shows(&pane, "Focus");
    tm.keys(&pane, &["2"]);
    tm.shows(&pane, "[0] Callback");
    tm.keys(&pane, &["Down", "?"]);
    tm.shows(&pane, ":NextWaiting");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] Callback");
    tm.keys(&pane, &[":NextW", "Tab"]);
    tm.shows(&pane, ":NextWaiting");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question on devbox");
    assert!(tm.capture(&pane).contains("Callback / main"));
    tm.keys(&pane, &[":NextWaiting", "Enter"]);
    tm.shows(&pane, "Permission requested on laptop");
    tm.keys(&pane, &[":NextWaiting", "Enter"]);
    tm.shows(&pane, "Question on devbox");
    assert_eq!(
        laptop.run(&["--thread", &remote, "status"])["summary"]["pending_request"]["id"],
        -4
    );
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "[0] Callback");
    dev.stop();
    tm.shows(&pane, "offline");
    tm.keys(&pane, &[":NextWaiting", "Enter"]);
    tm.shows(&pane, "Permission requested on laptop");
    tm.keys(&pane, &[":NextWaiting", "Enter"]);
    tm.shows(&pane, "No other threads waiting for you");
    assert!(tm.capture(&pane).contains("Permission requested on laptop"));
    assert_eq!(
        laptop.run(&["--thread", &local, "status"])["summary"]["pending_request"]["id"],
        "allow"
    );
}

#[test]
fn next_waiting_preserves_the_parked_reply_and_scroll_position_of_a_direct_reader() {
    let orb = scripted_orb();
    fs::write(orb.dir.join("work/step-ask"), "").unwrap();
    orb.run(&["say", "Async question"]);
    wait_status(&orb, "devbox/default", "waiting_for_you");
    let directory = orb.dir.join("work/other");
    fs::create_dir(&directory).unwrap();
    let row = orb.run(&[
        "park",
        "Permission scope",
        "--name",
        "Other",
        "--session",
        "devbox/default",
        "--directory",
        directory.to_str().unwrap(),
    ]);
    let other = format!("devbox/{}", row["thread_id"].as_str().unwrap());
    orb.run(&["--thread", &other, "send"]);
    wait_status(&orb, &other, "waiting_for_you");

    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "- Integration");
    tm.keys(
        &pane,
        &["i", "unsent: reply", "F5", "PPage", "PPage", "PPage"],
    );
    tm.shows(&pane, "Before question 00");
    tm.keys(&pane, &[":NextWaiting", "Enter"]);
    tm.shows(&pane, "Other / default");
    tm.keys(&pane, &[":NextWaiting", "Enter"]);
    tm.shows(&pane, "Before question 00");
    assert!(tm.capture(&pane).contains("unsent: reply"));
    assert_eq!(orb.run(&["status"])["summary"]["status"], "waiting_for_you");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn next_waiting_stays_on_the_list_when_the_request_resolves_before_open() {
    use axum::{Json, Router, routing::get};
    use std::future::ready;

    // Replay real snapshots on either side of resolution. This forces the race
    // between discovery and the reader fetch without relying on refresh timing.
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Check fixtures"]);
    wait_status(&orb, "devbox/default", "waiting_for_you");
    let panels = orb.run(&["hosts"]);
    let sessions = orb.run(&["list-sessions"]);
    fs::write(orb.dir.join("finish"), "").unwrap();
    let resolved = wait_status(&orb, "devbox/default", "failed");
    assert!(resolved["summary"]["pending_request"].is_null());
    orb.stop();
    let app = Router::new()
        .route("/sessions", get(move || ready(Json(sessions.clone()))))
        .route("/hosts", get(move || ready(Json(panels.clone()))))
        .route("/status", get(move || ready(Json(resolved.clone()))));
    let listener = tokio::net::TcpListener::bind(hosts::config(&orb)["listen"].as_str().unwrap())
        .await
        .unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let tm = Tmux::for_orb(&orb);
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "* Waiting for you");
    tm.keys(&pane, &[":NextWaiting", "Enter"]);
    tm.shows(&pane, "No threads waiting for you");
    assert!(tm.capture(&pane).contains("[0] default"));
}

#[test]
fn orbit_animates_only_the_focused_empty_pane_until_input() {
    let mut orb = Orb::new();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    tm.run(&["set-environment", "-gu", "NO_COLOR"]);
    tm.run(&["set-environment", "-g", "COLORTERM", "truecolor"]);
    let pane = tm.dashboard(&orb, &["--clean", "--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.keys(&pane, &[":ThreadNew", "Enter"]);
    tm.shows(&pane, "New thread / default");
    let artwork = || {
        let mut halves = [String::new(), String::new()];
        for line in tm.capture(&pane).lines() {
            if let Some((a, b)) = line.split_once('│') {
                for (side, text) in halves.iter_mut().zip([a, b]) {
                    if text.contains(|c| ('⠁'..='⣿').contains(&c)) {
                        side.push_str(text);
                        side.push('\n');
                    }
                }
            }
        }
        halves
    };
    let cursor = || tm.run(&["display", "-p", "-t", &pane, "#{cursor_x},#{cursor_y}"]);
    let position = cursor();
    let initial = artwork();
    assert!(
        initial.iter().all(|s| !s.is_empty()),
        "{}",
        tm.capture(&pane)
    );
    sleep(Duration::from_secs(9));
    assert_eq!(artwork(), initial);
    sleep(Duration::from_secs(3));
    let moving = artwork();
    assert_eq!(moving[0], initial[0]);
    assert!(
        !moving[1].is_empty() && moving[1] != initial[1],
        "{}",
        tm.capture(&pane)
    );
    sleep(Duration::from_millis(300));
    assert_ne!(artwork()[1], moving[1]);
    assert_eq!(cursor(), position);
    tm.type_text(&pane, "stop");
    tm.shows(&pane, "› stop");
    assert!(artwork()[1].is_empty());
    tm.keys(&pane, &["C-u"]);
    let deadline = Instant::now() + Duration::from_secs(2);
    while artwork() != initial {
        assert!(Instant::now() < deadline, "{}", tm.capture(&pane));
        sleep(Duration::from_millis(30));
    }
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn parallax_uses_the_pane_palette_and_resets_before_gaps_and_controls() {
    let mut orb = Orb::new();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    // tmux may set COLORTERM itself when creating each window.
    let open = |style, mode| {
        tm.run(&["set", "-gw", "window-style", style]);
        let pane = tm.run(&[
            "new-window",
            "-P",
            "-F",
            "#{pane_id}",
            "env",
            "-u",
            "NO_COLOR",
            "-u",
            "COLORTERM",
            "-u",
            "COLORFGBG",
            mode,
            env!("CARGO_BIN_EXE_orbmux"),
            "-c",
            orb.config.to_str().unwrap(),
            "--thread",
            "devbox/default",
            "dashboard",
        ]);
        tm.shows(&pane, "Write a prompt");
        tm.run(&["capture-pane", "-ep", "-t", &pane])
    };
    let dark = "fg=#e0e0e0,bg=#181818";
    let light = "fg=#181818,bg=#e0e0e0";
    let rgb = open(dark, "COLORTERM=truecolor");
    let mark = rgb
        .lines()
        .find(|line| line.contains("38;2;60;60;60"))
        .unwrap();
    assert!(
        !mark.contains("48;") && mark.ends_with("\x1b[39m"),
        "{mark:?}"
    );
    assert!(rgb.contains("48;2;40;40;40"));
    assert!(open(light, "COLORTERM=truecolor").contains("38;2;188;188;188"));
    assert!(open("fg=#181818,bg=#e0e0e0,reverse", "COLORTERM=truecolor").contains("38;2;60;60;60"));
    assert!(open(light, "TERM=tmux-256color").contains("38;5;250"));
    for frame in [
        open("default", "COLORTERM=truecolor"),
        open(dark, "TERM=vt100"),
    ] {
        assert!(
            frame
                .lines()
                .any(|line| line.contains("⣿⣿") && line.contains("\x1b[2m"))
        );
    }
    assert!(!open(dark, "NO_COLOR=1").contains('⣿'));
    assert!(!open(dark, "TERM=dumb").contains('⣿'));
}

#[test]
fn parallax_disappears_on_disconnect_archive_and_first_prompt_park() {
    let mut orb = Orb::new();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    tm.run(&["set-environment", "-gu", "NO_COLOR"]);
    let args = ["--clean", "--thread", "devbox/default"];
    let pane = tm.dashboard(&orb, &args);
    tm.shows(&pane, "⣿⣿");
    orb.stop();
    tm.shows(&pane, "Disconnected");
    assert!(!tm.capture(&pane).contains('⣿'));
    orb.start();
    tm.shows(&pane, "⣿⣿");
    orb.run(&["archive-thread"]);
    tm.shows(&pane, "[Archived]");
    assert!(!tm.capture(&pane).contains('⣿'));
    orb.run(&["restore-thread"]);
    tm.shows(&pane, "⣿⣿");
    tm.keys(&pane, &["i", "private draft", "F5"]);
    tm.shows(&pane, "Saved draft");
    assert!(!tm.capture(&pane).contains('⣿'));
    let reopened = tm.dashboard(&orb, &args);
    tm.shows(&reopened, "private draft");
    assert!(!tm.capture(&reopened).contains('⣿'));
    let snapshot = orb.run(&["status"]);
    assert_eq!(snapshot["draft"], "private draft");
    assert!(!snapshot.to_string().contains(|c| ('⠁'..='⣿').contains(&c)));
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn parallax_rechecks_the_draft_and_snapshot_after_editors_and_overlays() {
    let mut orb = Orb::new();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    tm.run(&["set-environment", "-gu", "NO_COLOR"]);
    set_prompt_editor(&orb, &tm);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    let check = |text, visible| {
        tm.shows(&pane, text);
        let frame = tm.capture(&pane);
        assert_eq!(
            frame.contains(|c| ('⠁'..='⣿').contains(&c)),
            visible,
            "{frame}"
        );
    };
    check("Write a prompt", true);
    for (keys, title) in [
        ("?", "Keyboard shortcuts"),
        ("a", "g set goal"),
        ("F2", "Choose provider"),
        (":ThreadN", ":ThreadN"),
        ("/", "Change this thread"),
    ] {
        tm.keys(&pane, &[keys]);
        check(title, false);
        tm.keys(&pane, &["Escape"]);
        check("⣿⣿", true);
    }

    tm.keys(&pane, &["i", "F3"]);
    check("Ctrl+G editor", true);
    tm.keys(&pane, &["C-g"]);
    check("Editor buffer", false);
    tm.keys(&pane, &["new text", "Enter"]);
    check("› new text", false);
    tm.keys(&pane, &["C-u"]);
    check("⣿⣿", true);
    assert!(orb.run(&["status"])["draft"].is_null());
    assert!(!orb.dir.join("launches").exists());
    tm.keys(&pane, &["Escape"]);
    check("Write a prompt", true);
    tm.keys(&pane, &["F2"]);
    check("Choose provider", false);
    orb.run(&["say", "From another client"]);
    wait_status(&orb, "devbox/default", "waiting_for_you");
    tm.keys(&pane, &["Escape"]);
    check("From another client", false);
    check("Proceed?", false);
    fs::write(orb.dir.join("finish"), "").unwrap();
}

#[test]
fn cd_in_the_new_thread_composer_opens_an_empty_thread_before_the_first_prompt() {
    let mut orb = Orb::new();
    let project = orb.dir.join("work/project");
    fs::create_dir(&project).unwrap();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    tm.run(&["set-environment", "-gu", "NO_COLOR"]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "/cd <path>");
    assert!(tm.capture(&pane).contains("⣿⣿"));
    tm.type_text(&pane, "/cd missing");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "cannot open thread directory");
    assert!(!tm.capture(&pane).contains('⣿'));
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    tm.keys(&pane, &["C-u"]);
    tm.type_text(&pane, "/cd project");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, project.to_str().unwrap());
    assert!(tm.capture(&pane).contains("⣿⣿"));
    let key = thread_key(&orb, "New thread");
    let saved = orb.run(&["--thread", &key, "status"]);
    assert_eq!(saved["context"]["directory"], json!(project));
    assert_eq!(saved["turns"], json!([]));
    assert!(saved["draft"].is_null());
    tm.type_text(&pane, "Open command session");
    tm.keys(&pane, &["Enter"]);
    wait_status(&orb, &key, "turn_finished");
    tm.shows(&pane, "Turn finished");
    assert!(!tm.capture(&pane).contains('⣿'));
    let launch: Value =
        serde_json::from_slice(&fs::read(orb.dir.join("launches")).unwrap()).unwrap();
    assert_eq!(launch, json!([key, "Open command session", project]));
    tm.keys(&pane, &["Escape", "BSpace", "n"]);
    tm.shows(&pane, "New thread / default");
    tm.shows(&pane, project.to_str().unwrap());
    tm.type_text(&pane, "Second prompt");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "Second prompt");
    let second = thread_key(&orb, "Second prompt");
    assert_eq!(
        orb.run(&["--thread", &second, "status"])["context"]["directory"],
        json!(project)
    );
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "New thread / default");
    tm.type_text(&pane, "/cd ..");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Working directory");
    assert_eq!(
        orb.run(&["session", "devbox/default"])["directories"]["devbox"],
        json!(project)
    );
}

#[test]
fn session_directory_form_edits_and_clears_the_default_without_moving_threads() {
    let mut orb = Orb::new();
    let work = orb.dir.join("work");
    let project = work.join("my project");
    fs::create_dir(&project).unwrap();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "F2 directory");
    tm.keys(&pane, &["F2"]);
    tm.shows(&pane, "Session directory");
    tm.keys(&pane, &["C-u", "missing", "Enter"]);
    tm.shows(&pane, "cannot open thread directory");
    tm.keys(&pane, &["C-u"]);
    tm.type_text(&pane, "my project");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Active sessions");
    tm.keys(&pane, &["F2"]);
    tm.shows(&pane, "Ctrl+U then Enter reset");
    tm.shows(&pane, project.to_str().unwrap());
    tm.keys(&pane, &["C-u", "Escape"]);
    tm.shows(&pane, "Active sessions");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Esc sessions");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "New thread / default");
    tm.shows(&pane, project.to_str().unwrap());
    assert_eq!(orb.run(&["status"])["context"]["directory"], json!(work));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Esc sessions");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Active sessions");
    tm.keys(&pane, &["F2"]);
    tm.shows(&pane, "Session directory");
    tm.keys(&pane, &["C-u", "Enter"]);
    tm.shows(&pane, "Active sessions");
    assert!(orb.run(&["session", "devbox/default"])["directories"].is_null());
}

#[test]
fn directory_commands_work_in_a_reader_without_provider_commands() {
    let mut orb = Orb::new();
    let home = orb.dir.join("home");
    let project = home.join("my project");
    fs::create_dir_all(&project).unwrap();
    let mut server = orb.command();
    server.env("HOME", &home);
    orb.start_command(server);
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.type_text(&pane, "/cd");
    tm.shows(&pane, "Change this thread");
    tm.keys(&pane, &["Enter"]);
    tm.type_text(&pane, "~/my project");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, project.to_str().unwrap());
    tm.type_text(&pane, "/cd missing");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "cannot open thread directory");
    tm.keys(&pane, &["C-u"]);
    tm.type_text(&pane, "/pwd");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, project.to_str().unwrap());
    let state = orb.run(&["status"]);
    assert_eq!(state["context"]["directory"], json!(project));
    assert_eq!(state["turns"], json!([]));
    assert_eq!(state["inbox"], json!([]));
    tm.type_text(&pane, "/cd ..");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Working directory");
    assert_eq!(
        orb.run(&["session", "devbox/default"])["directories"]["devbox"],
        json!(project)
    );
    tm.type_text(&pane, "/session-dir .");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Session directory");
    assert_eq!(
        orb.run(&["session", "devbox/default"])["directories"]["devbox"],
        json!(home)
    );
}

#[test]
fn codex_cd_waits_for_an_idle_thread_and_can_recover_a_missing_directory() {
    let orb = scripted_orb();
    let work = orb.dir.join("work");
    let project = orb.dir.join("other");
    fs::create_dir(&project).unwrap();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    orb.run(&["say", "Inspect the callback"]);
    tm.shows(&pane, "Tracing the callback");
    tm.type_text(&pane, "/cd ../other");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "wait for the current turn");
    assert_eq!(orb.run(&["status"])["context"]["directory"], json!(work));
    fs::write(work.join("step-inspection"), "").unwrap();
    wait_status(&orb, "devbox/default", "turn_finished");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, project.to_str().unwrap());
    tm.close(&pane);
    fs::rename(&project, orb.dir.join("moved")).unwrap();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "/ commands");
    tm.type_text(&pane, &format!("/cd \"{}\"", work.display()));
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Working directory");
    let state = orb.run(&["status"]);
    assert_eq!(state["context"]["directory"], json!(work));
    assert_eq!(state["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn codex_menu_stays_usable_while_model_discovery_is_pending() {
    let orb = scripted_orb();
    let work = orb.dir.join("work");
    let hold = work.join("hold-model-list");
    fs::write(&hold, "").unwrap();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "/ commands");
    tm.type_text(&pane, "/pwd");
    tm.shows(&pane, "Show the working directory");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, work.to_str().unwrap());
    tm.shows(&pane, "/ commands");

    tm.type_text(&pane, "/effort");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Loading effort levels");
    fs::remove_file(&hold).unwrap();
    tm.shows(&pane, "/effort high · current");
    fs::write(&hold, "").unwrap();
    tm.keys(&pane, &["C-r", "Up"]);
    tm.shows(&pane, "/effort medium");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "/ commands");
    tm.type_text(&pane, "/model ");
    tm.shows(&pane, "/model model-B");
    let deadline = Instant::now() + Duration::from_secs(5);
    while fs::read_to_string(work.join("calls"))
        .unwrap()
        .lines()
        .filter(|s| *s == "model/list")
        .count()
        < 2
    {
        assert!(Instant::now() < deadline, "Ctrl+R did not start a refresh");
        sleep(Duration::from_millis(20));
    }
    let other = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&other, "/ commands");
    tm.type_text(&other, "/model ");
    tm.shows(&other, "/model model-B");
    fs::remove_file(&hold).unwrap();
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn slash_menu_sets_codex_effort_without_starting_a_turn() {
    let mut orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "/ commands");
    tm.type_text(&pane, "/commands");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Set reasoning effort");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "/effort high · current");
    tm.keys(&pane, &["Up", "Enter"]);
    tm.shows(&pane, "medium effort");
    let state = orb.run(&["status"]);
    assert_eq!(state["turns"], json!([]));
    assert_eq!(state["inbox"], json!([]));
    assert_eq!(state["codex_effort"], "medium");
    tm.close(&pane);
    orb.stop();
    orb.start();
    orb.run(&["say", "Report effort"]);
    let state = wait_status(&orb, "devbox/default", "turn_finished");
    assert_eq!(state["summary"]["effort"], "medium");
    assert!(
        state["turns"][0]["reply"]
            .as_str()
            .unwrap()
            .contains("Running with medium effort")
    );
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.shows(&pane, "model-A | medium effort");
    let before = tm.capture(&pane);
    let (row, readings) = before
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains("model-A | medium effort"))
        .unwrap();
    tm.type_text(&pane, "/effort high");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "model-A | high effort");
    assert_eq!(
        tm.capture(&pane).lines().nth(row).unwrap(),
        readings.replace("medium effort", "high effort")
    );
    assert_eq!(orb.run(&["status"])["summary"]["effort"], "medium");
    tm.type_text(&pane, "/model model-B");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Next Codex turn · model model-B");
    tm.type_text(&pane, "/effort high");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "No matching command");
    tm.keys(&pane, &["C-u"]);
    tm.type_text(&pane, "/effort low");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "model-B | low effort");
    orb.run(&["say", "Report effort"]);
    tm.shows(&pane, "Running with low effort");
    let state = wait_status(&orb, "devbox/default", "turn_finished");
    assert_eq!(state["summary"]["model"], "model-B");
    assert_eq!(state["turns"].as_array().unwrap().len(), 2);
}

#[test]
fn codex_menu_runs_native_actions_on_the_same_thread() {
    let mut orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    let submit = |pane: &str, text: &str| {
        tm.type_text(pane, text);
        tm.keys(pane, &["Enter"]);
    };
    tm.shows(&pane, "/ commands");
    submit(&pane, "/status");
    tm.shows(&pane, "awaiting first turn");
    tm.keys(&pane, &["Escape"]);
    submit(&pane, "/mcp verbose");
    tm.shows(&pane, "tool-b");
    tm.keys(&pane, &["Escape"]);
    submit(&pane, "/apps");
    tm.shows(&pane, "Test app  available");
    tm.keys(&pane, &["Escape"]);
    submit(&pane, "/plugins");
    tm.shows(&pane, "Fixture plugin  enabled");
    tm.keys(&pane, &["Escape"]);
    submit(&pane, "/skills");
    tm.shows(&pane, "Lint a file");
    assert!(!tm.capture(&pane).contains("disabled"));
    tm.keys(&pane, &["Escape"]);
    submit(&pane, "/fast on");
    tm.shows(&pane, "Next Codex turn · fast on");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
    submit(&pane, "/plan Plan this change");
    tm.shows(&pane, "Test the change first");
    let state = wait_status(&orb, "devbox/default", "turn_finished");
    let session = state["provider_thread_id"].clone();
    assert!(session.is_string());
    assert_eq!(
        state["turns"][0]["reply"]
            .as_str()
            .unwrap()
            .matches("Test the change first")
            .count(),
        1
    );
    tm.close(&pane);
    orb.stop();
    orb.start();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "/ commands");
    let state = orb.run(&["status"]);
    assert_eq!(state["codex_plan_mode"], true);
    assert_eq!(state["codex_service_tier"], "priority");
    let config_reads = || {
        fs::read_to_string(orb.dir.join("work/calls"))
            .unwrap()
            .lines()
            .filter(|m| *m == "config/read")
            .count()
    };
    let before = config_reads();
    submit(&pane, "/status");
    tm.shows(&pane, "Codex session");
    assert_eq!(
        config_reads(),
        before,
        "known settings should not fetch defaults"
    );
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "/ commands");
    let other = orb.run(&[
        "park",
        "Other draft",
        "--session",
        "devbox/default",
        "--name",
        "Other",
    ]);
    let other_thread = format!("devbox/{}", other["thread_id"].as_str().unwrap());
    let defaults = orb.dir.join("work/hold-config-read");
    fs::write(&defaults, "").unwrap();
    let other_pane = tm.dashboard(&orb, &["--thread", &other_thread]);
    tm.shows(&other_pane, "/ commands");
    tm.type_text(&other_pane, "/model ");
    tm.shows(&other_pane, "/model model-B");
    assert!(!tm.capture(&other_pane).contains("· current"));
    fs::remove_file(defaults).unwrap();
    tm.shows(&other_pane, "/model model-A · current");
    tm.keys(&other_pane, &["Escape"]);
    submit(&other_pane, "/status");
    tm.shows(&other_pane, "awaiting first turn");
    assert_eq!(
        config_reads(),
        before + 1,
        "a new thread needs workspace defaults"
    );
    submit(&pane, "/review base main");
    tm.shows(&pane, "Reviewer findings");
    submit(&pane, "/compact");
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let state = orb.run(&["status"]);
        if state["turns"][2]["outcome"]["kind"] == "completed" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "compaction did not finish: {state}"
        );
        sleep(Duration::from_millis(30));
    }
    submit(&pane, "/plan off");
    tm.shows(&pane, "Codex plan mode off");
    submit(&pane, "/fast off");
    tm.shows(&pane, "Next Codex turn · fast off");
    submit(&pane, "/skills lint check this");
    tm.shows(&pane, "Used the lint skill");
    let state = wait_status(&orb, "devbox/default", "turn_finished");
    assert_eq!(state["provider_thread_id"], session);
    assert_eq!(state["turns"].as_array().unwrap().len(), 4);
    let calls = fs::read_to_string(orb.dir.join("work/calls")).unwrap();
    assert_eq!(calls.lines().filter(|s| *s == "review/start").count(), 1);
    assert_eq!(
        calls
            .lines()
            .filter(|s| *s == "thread/compact/start")
            .count(),
        1
    );
}

fn pi_orb() -> Orb {
    let mut orb = Orb::new();
    let mut config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    config["provider"] = json!("pi");
    config["worker"] = json!([
        "python3",
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pi_json.py")
    ]);
    fs::write(&orb.config, config.to_string()).unwrap();
    orb.start();
    orb
}

#[test]
fn pi_cd_reloads_the_directory_catalog_without_submitting_a_prompt() {
    let orb = pi_orb();
    let project = orb.dir.join("work/project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("pi-extra-command"), "").unwrap();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "/ commands");
    tm.type_text(&pane, "/extra");
    tm.shows(&pane, "No matching commands");
    tm.keys(&pane, &["C-u"]);
    tm.type_text(&pane, "/cd project");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, project.to_str().unwrap());
    tm.type_text(&pane, "/extra");
    tm.shows(&pane, "New workspace extension");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn slash_menu_reuses_pi_discovery_and_can_refresh_after_extension_changes() {
    let orb = pi_orb();
    let work = orb.dir.join("work");
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "/ commands");
    tm.type_text(&pane, "/workspace");
    tm.shows(&pane, "Check the workspace");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "/ commands");
    fs::write(work.join("pi-extra-command"), "").unwrap();
    tm.type_text(&pane, "/extra");
    tm.shows(&pane, "No matching commands");
    assert_eq!(
        fs::read_to_string(work.join("pi-lookups")).unwrap(),
        "default\n"
    );
    tm.keys(&pane, &["C-r"]);
    tm.shows(&pane, "New workspace extension");
    fs::write(work.join("pi-discovery-fails"), "").unwrap();
    tm.keys(&pane, &["C-r"]);
    tm.shows(&pane, "Pi get_commands failed");
    fs::remove_file(work.join("pi-discovery-fails")).unwrap();
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "/ commands");
    tm.type_text(&pane, "/extra");
    tm.shows(&pane, "New workspace extension");
    assert_eq!(
        fs::read_to_string(work.join("pi-lookups"))
            .unwrap()
            .lines()
            .count(),
        4
    );
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "/ commands");
    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "ordinary reply");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Pi reply to ordinary reply");
    assert_eq!(
        fs::read_to_string(work.join("pi-lookups"))
            .unwrap()
            .lines()
            .count(),
        4
    );
}

#[test]
fn pi_discovery_is_shared_only_by_readers_with_the_same_workspace_and_model() {
    let orb = pi_orb();
    let tm = Tmux::for_orb(&orb);
    let first = orb.dir.join("work");
    let second = orb.dir.join("another project");
    fs::create_dir(&second).unwrap();
    fs::write(first.join("pi-extra-command"), "").unwrap();
    for (directory, model, expected) in [
        (&first, "one", "New workspace extension"),
        (&first, "one", "New workspace extension"),
        (&first, "two", "New workspace extension"),
        (&second, "one", "No matching commands"),
    ] {
        let row = orb.run(&[
            "park",
            "Draft",
            "--session",
            "devbox/default",
            "--name",
            "Pi",
            "--directory",
            directory.to_str().unwrap(),
            "--provider",
            "pi",
            "--model",
            model,
        ]);
        let thread = format!("devbox/{}", row["thread_id"].as_str().unwrap());
        let pane = tm.dashboard(&orb, &["--thread", &thread]);
        tm.shows(&pane, "/ commands");
        tm.type_text(&pane, "/extra");
        tm.shows(&pane, expected);
        tm.keys(&pane, &["Escape"]);
        tm.close(&pane);
    }
    assert_eq!(
        fs::read_to_string(first.join("pi-lookups")).unwrap(),
        "one\ntwo\n"
    );
    assert_eq!(
        fs::read_to_string(second.join("pi-lookups")).unwrap(),
        "one\n"
    );
}

#[test]
fn slash_menu_runs_a_pi_extension_in_its_session_and_answers_its_dialog() {
    let orb = pi_orb();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "/ commands");
    tm.type_text(&pane, "/skill:report");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Skill output");
    let state = wait_status(&orb, "devbox/default", "turn_finished");
    let session = state["provider_thread_id"].as_str().unwrap();
    orb.run(&["say", "Ordinary message"]);
    tm.shows(&pane, "Pi reply to Ordinary message");
    assert_eq!(orb.run(&["status"])["provider_thread_id"], session);
    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "/missing");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "No matching command");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 2);
    tm.keys(&pane, &["C-u"]);
    tm.type_text(&pane, "/work");
    tm.shows(&pane, "Check the workspace");
    tm.keys(&pane, &["Tab"]);
    tm.type_text(&pane, "release notes");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Choose a branch");
    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "/dev");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, &format!("Checked /dev in {session}"));
    let state = wait_status(&orb, "devbox/default", "turn_finished");
    assert_eq!(state["turns"].as_array().unwrap().len(), 3);
    assert_eq!(
        state["turns"][2]["input"]["text"],
        "/workspace-check release notes"
    );
    assert_eq!(state["provider_thread_id"], session);
    tm.type_text(&pane, "/compact keep notes");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Kept notes");

    let parked = orb.run(&[
        "park",
        "Saved prompt",
        "--session",
        "devbox/default",
        "--name",
        "Parked",
    ]);
    let thread = format!("devbox/{}", parked["thread_id"].as_str().unwrap());
    let pane = tm.dashboard(&orb, &["--thread", &thread]);
    tm.shows(&pane, "Enter send draft");
    tm.type_text(&pane, "/workspace-check release notes");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Choose a branch");
    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "/dev");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Checked /dev in");
    let state = wait_status(&orb, &thread, "turn_finished");
    assert!(state["provider_thread_id"].is_null());
    assert_eq!(state["draft"], "Saved prompt");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Pi reply to Saved prompt");
}

fn start_with_pi(orb: &mut Orb) {
    use std::{env, os::unix::fs::PermissionsExt};
    let program = orb.dir.join("pi");
    fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pi_json.py"),
        &program,
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let path = env::join_paths(
        std::iter::once(orb.dir.clone()).chain(env::split_paths(&env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let mut command = orb.command();
    command.env("PATH", &path);
    orb.start_command(command);
}

#[test]
fn new_thread_commands_use_the_chosen_hosts_catalog_and_checkout() {
    let mut parent = hosts::orb("laptop", &[]);
    let mut child = hosts::orb("devbox", &["laptop"]);
    hosts::link(&parent, &child);
    let mut cfg = hosts::config(&child);
    cfg["provider"] = json!("pi");
    cfg["worker"] = json!([
        "python3",
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pi_json.py")
    ]);
    hosts::save(&child, cfg);
    child.start();
    parent.start();
    let tm = Tmux::for_orb(&parent);
    let pane = tm.all_threads(&parent, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.type_text(&pane, "/commands");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Run this thread on");
    tm.keys(&pane, &["Down", "Enter"]);
    tm.shows(&pane, "Check the workspace");
    tm.shows(&pane, "Provider · Pi");
    assert!(
        !tm.capture(&pane)
            .contains(parent.dir.join("work").to_str().unwrap())
    );
    assert_eq!(parent.run(&["list"]).as_array().unwrap().len(), 2);
    assert!(!parent.dir.join("work/processes").exists());
    fs::write(child.dir.join("work/pi-extra-command"), "").unwrap();
    tm.type_text(&pane, "extra");
    tm.shows(&pane, "No matching commands");
    tm.keys(&pane, &["C-r"]);
    tm.shows(&pane, "New workspace extension");
    tm.keys(&pane, &["C-u"]);
    tm.type_text(&pane, "/skill:report");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Skill output");
    let key = thread_key(&child, "New thread");
    let state = wait_status(&child, &key, "turn_finished");
    assert_eq!(state["provider_adapter"], "pi");
    assert_eq!(state["context"]["directory"], json!(child.dir.join("work")));
}

#[test]
fn new_thread_commands_follow_the_selected_provider_and_model() {
    let mut orb = codex_fixture();
    start_with_pi(&mut orb);
    let tm = Tmux::for_orb(&orb);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.type_text(&pane, "/commands");
    tm.shows(&pane, "Set reasoning effort");
    tm.keys(&pane, &["F2", "Down", "Enter"]);
    tm.shows(&pane, "Check the workspace");
    assert!(!tm.capture(&pane).contains("Set reasoning effort"));
    tm.keys(&pane, &["F2", "Tab"]);
    tm.type_text(&pane, "local/second");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Provider · Pi · local/second");
    tm.shows(&pane, "Check the workspace");
    assert_eq!(
        fs::read_to_string(orb.dir.join("work/pi-lookups")).unwrap(),
        "default\nlocal/second\n"
    );
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    tm.keys(&pane, &["Enter"]);
    tm.type_text(&pane, "skill:report");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Skill output");
    let state = wait_status(&orb, &thread_key(&orb, "New thread"), "turn_finished");
    assert_eq!(state["provider_settings"]["model"], "local/second");
    assert_eq!(state["turns"].as_array().unwrap().len(), 1);
    assert_eq!(state["turns"][0]["input"]["text"], "/skill:report");
    assert!(state["draft"].is_null());
}

#[test]
fn new_thread_commands_can_switch_harness_after_a_setting_before_the_first_turn() {
    let mut orb = codex_fixture();
    start_with_pi(&mut orb);
    let tm = Tmux::for_orb(&orb);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.type_text(&pane, "/effort medium");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "medium effort");
    let key = thread_key(&orb, "New thread");
    tm.type_text(&pane, "/model ");
    tm.shows(&pane, "/model model-B");
    tm.keys(&pane, &["F2", "Down", "Enter"]);
    tm.shows(&pane, "Check the workspace");
    assert!(!tm.capture(&pane).contains("/model model-B"));
    tm.keys(&pane, &["Escape"]);
    tm.type_text(&pane, "/skill:report");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Skill output");
    let state = wait_status(&orb, &key, "turn_finished");
    assert_eq!(state["provider_adapter"], "pi");
    assert_eq!(state["turns"].as_array().unwrap().len(), 1);
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 2);
}

#[test]
fn new_thread_commands_keep_arguments_when_switching_providers() {
    let mut orb = codex_fixture();
    start_with_pi(&mut orb);
    fs::write(orb.dir.join("work/report.md"), "private").unwrap();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.type_text(&pane, "/plan @report");
    tm.shows(&pane, "› /plan @report");
    tm.shows(&pane, "Ctrl+R refresh");
    assert!(!tm.capture(&pane).contains("report.md"));
    tm.keys(&pane, &["F2", "Down", "Enter"]);
    tm.shows(&pane, "No matching commands");
    tm.shows(&pane, "› /plan @report");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "F5 draft");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
}

#[test]
fn new_thread_commands_drop_a_pending_lookup_and_filter_on_provider_change() {
    let mut orb = codex_fixture();
    start_with_pi(&mut orb);
    let hold = orb.dir.join("work/hold-model-list");
    fs::write(&hold, "").unwrap();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.type_text(&pane, "/effort");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Loading effort levels");
    tm.keys(&pane, &["F2", "Down", "Enter"]);
    tm.shows(&pane, "Check the workspace");
    fs::remove_file(hold).unwrap();
    tm.type_text(&pane, "skill:");
    tm.shows(&pane, "/skill:report");
    tm.keys(&pane, &["F2", "Up", "Enter"]);
    tm.shows(&pane, "Set reasoning effort");
    assert!(!tm.capture(&pane).contains("Check the workspace"));
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
}

#[test]
fn choose_pi_before_sending_a_draft_and_resume_it_after_restart() {
    let mut orb = codex_fixture();
    start_with_pi(&mut orb);
    let tm = Tmux::for_orb(&orb);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.type_text(&pane, "Choose my agent");
    tm.shows(&pane, "Provider · Codex");
    tm.keys(&pane, &["F2", "Down", "Tab"]);
    tm.shows(&pane, "Pi model");
    tm.type_text(&pane, "local/first");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Provider · Pi · local/first");
    tm.shows(&pane, "Choose my agent");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "n new thread");
    let key = thread_key(&orb, "Choose my agent");
    let state = || orb.run(&["--thread", &key, "status"]);
    assert_eq!(
        state()["provider_settings"],
        json!({"provider":"pi","model":"local/first"})
    );
    tm.keys(&pane, &["Enter", "F2", "Up", "Escape"]);
    tm.shows(&pane, "Pi · local/first");
    tm.keys(&pane, &["F2", "Tab", "C-u"]);
    tm.type_text(&pane, "local/second");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Pi · local/second");
    assert_eq!(state()["turns"], json!([]));
    let calls = orb.dir.join("work/pi-calls");
    assert!(!calls.exists() && !orb.dir.join("work/processes").exists());
    tm.close(&pane);
    orb.stop();
    start_with_pi(&mut orb);
    let pane = tm.dashboard(&orb, &["--thread", &key]);
    tm.shows(&pane, "Pi · local/second");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Pi reply to Choose my agent");
    let sent = wait_status(&orb, &key, "turn_finished");
    assert_eq!(sent["provider_adapter"], "pi");
    assert_eq!(sent["turns"][0]["reply"], "Pi reply to Choose my agent");
    assert_eq!(sent["summary"]["model"], "local/second");
    assert!(
        !orb.command()
            .args([
                "--thread",
                &key,
                "configure-provider",
                "--provider",
                "codex"
            ])
            .output()
            .unwrap()
            .status
            .success()
    );
    orb.run(&["--thread", &key, "say", "Follow up"]);
    tm.shows(&pane, "Pi reply to Follow up");
    let calls: Vec<Value> = fs::read_to_string(calls)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        calls,
        vec![
            json!({"prompt":"Choose my agent","resume":null,"model":"local/second"}),
            json!({"prompt":"Follow up","resume":sent["provider_thread_id"],"model":"local/second"})
        ]
    );
    assert!(!orb.dir.join("work/processes").exists());
}

fn set_prompt_editor(orb: &Orb, tm: &Tmux) {
    let editor = orb.dir.join("prompt editor.py");
    fs::write(
        &editor,
        r#"import sys, termios
from pathlib import Path
assert sys.stdin.isatty() and sys.stdout.isatty()
assert termios.tcgetattr(sys.stdin)[3] & termios.ICANON
path = Path(sys.argv[1])
original = path.read_text()
print("\x1b[2J\x1b[HEditor buffer", original, sep="\n", flush=True)
addition = input()
print("\x1b[2J\x1b[H", end="", flush=True)
if addition == "abort":
    path.write_text("abandoned edit")
    sys.exit(7)
saved = path.with_suffix(".new")
saved.write_text(original.removesuffix("\n") + addition.replace(r"\n", "\n") + "\n")
saved.replace(path)
"#,
    )
    .unwrap();
    tm.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        &format!("python3 '{}'", editor.display()),
    ]);
}

#[test]
fn ctrl_g_edits_the_draft_with_the_previous_agent_message_above_it() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    set_prompt_editor(&orb, &tm);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.type_text(&pane, "Message");
    tm.keys(&pane, &["C-g"]);
    tm.shows(&pane, "Editor buffer");
    tm.shows(&pane, "Message");
    tm.type_text(&pane, " snapshots");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "› Message snapshots");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "One more.");
    let key = thread_key(&orb, "Message snapshots");

    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "Sub");
    tm.keys(&pane, &["C-g"]);
    tm.shows(&pane, "Editor buffer");
    let buffer = tm.capture(&pane);
    let draft = buffer.find("Sub").unwrap();
    assert!(buffer[..draft].contains("Final reply."), "{buffer}");
    assert!(buffer[..draft].contains("One more."), "{buffer}");
    tm.type_text(&pane, "mit");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "› Submit");
    let state = || orb.run(&["--thread", &key, "status"]);
    assert_eq!(state()["turns"].as_array().unwrap().len(), 1);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Revised result");
    assert_eq!(state()["turns"][1]["input"]["text"], "Submit");

    tm.keys(&pane, &["C-g"]);
    tm.shows(&pane, "Editor buffer");
    let buffer = tm.capture(&pane);
    assert!(buffer.contains("Revised result"), "{buffer}");
    assert!(!buffer.contains("One more."), "{buffer}");
    tm.type_text(&pane, r"Next steps\n# Keep this heading");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "› Next steps");
    tm.shows(&pane, "# Keep this heading");
    tm.keys(&pane, &["C-g"]);
    tm.shows(&pane, "Editor buffer");
    tm.type_text(&pane, "abort");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "› Next steps");
    tm.shows(&pane, "# Keep this heading");
    assert_eq!(state()["turns"].as_array().unwrap().len(), 2);
    tm.type_text(&pane, " Git");
    tm.shows(&pane, "# Keep this heading Git");
}

#[test]
fn park_reopen_approve_and_accept_the_displayed_result_in_a_real_terminal() {
    let mut orb = Orb::new();
    let mut config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    config["provider"] = json!("codex");
    config["worker"] = json!([
        "python3",
        concat!(env!("CARGO_MANIFEST_DIR"), "/examples/dashboard_demo.py"),
        "--scripted-provider"
    ]);
    fs::write(&orb.config, config.to_string()).unwrap();
    fs::write(
        orb.dir.join("work/callback-report.txt"),
        "All 4 callback tests passed.",
    )
    .unwrap();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    let origin = tm.run(&["display-message", "-p", "-t", "editor:", "#{pane_id}"]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "F5 draft");
    tm.type_text(&pane, "Inspect the callback report");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "n new thread");
    tm.shows(&pane, "Inspect the callback report");
    let key = thread_key(&orb, "Inspect the callback report");
    let state = || orb.run(&["--thread", &key, "status"]);
    assert_eq!(state()["turns"], json!([]));
    assert_eq!(state()["draft"], "Inspect the callback report");

    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Enter send draft");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "1 Allow once");
    tm.shows(&pane, "demo-model");
    tm.close(&pane);
    let pane = tm.dashboard(&orb, &["--thread", &key]);
    tm.shows(&pane, "1 Allow once");
    tm.keys(&pane, &["1"]);
    tm.shows(&pane, "[Accept]");
    tm.shows(&pane, "You allowed this request once.");
    tm.shows(&pane, "All 4 callback tests passed.");
    let reviewed = state()["summary"]["result_id"].clone();
    assert!(reviewed.is_string());
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Done");
    assert_eq!(state()["accepted_result_id"], reviewed);
    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "Check the queue again");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "Local draft");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "› Check the queue again");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "Local draft");
    assert_eq!(state()["turns"].as_array().unwrap().len(), 1);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "1 Allow once");
    tm.keys(&pane, &["2"]);
    tm.shows(&pane, "Skipped reading the report.");
    tm.shows(&pane, "You declined this request.");
    tm.shows(&pane, "Esc dashboard");
    let frame = tm.capture(&pane);
    let (before, _) = frame.split_once("Skipped reading the report.").unwrap();
    assert_eq!(
        before.trim_end_matches(' ').lines().last().unwrap().trim(),
        "Codex"
    );
    assert_eq!(state()["turns"].as_array().unwrap().len(), 2);
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    tm.close(&pane);
    let reopened = tm.dashboard(&orb, &["--thread", &key]);
    tm.shows(&reopened, "You declined this request.");
    tm.close(&reopened);
    assert_eq!(
        tm.run(&["display-message", "-p", "-t", "editor:", "#{pane_id}"]),
        origin
    );
}

#[test]
fn scrolling_a_live_stream_and_reopening_at_the_request_result_and_latest_update() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.type_text(&pane, "Stream and review");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "n new thread");
    let work = orb.dir.join("work");
    assert!(
        !work.join("processes").exists(),
        "parking launched the provider"
    );
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Enter send draft");
    assert!(
        !work.join("processes").exists(),
        "reading launched the provider"
    );
    tm.keys(&pane, &["Enter", "Enter"]);
    tm.shows(&pane, "Stream line 59");
    tm.keys(&pane, &["PPage"]);
    tm.shows(&pane, "Stream line 15");
    let stream_lines = || {
        tm.capture(&pane)
            .lines()
            .filter(|l| l.trim_start().starts_with("Stream line "))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let frozen = stream_lines();
    assert!(!frozen.is_empty());
    fs::write(work.join("step-stream"), "").unwrap();
    tm.shows(&pane, "25% used");
    assert_eq!(stream_lines(), frozen);
    tm.keys(&pane, &["NPage", "NPage", "NPage", "NPage", "NPage"]);
    tm.shows(&pane, "More output 59");
    tm.close(&pane);

    let key = thread_key(&orb, "Stream and review");
    fs::write(work.join("step-review"), "").unwrap();
    let waiting = wait_status(&orb, &key, "waiting_for_you");
    let current = &waiting["turns"][0]["submissions"][1]["id"];
    assert_eq!(&waiting["result_id"], current);
    let reader = || tm.dashboard(&orb, &["--thread", &key]);
    let pane = reader();
    tm.shows(&pane, "1 Allow once");
    assert!(!tm.capture(&pane).contains("[Accept]"));
    tm.keys(&pane, &["PPage"; 10]);
    tm.shows(&pane, "Stream line 00");
    tm.keys(&pane, &["1"]);
    tm.shows(&pane, "1 Allow once");
    assert_eq!(
        orb.run(&["--thread", &key, "status"])["summary"]["pending_request"]["id"],
        "review-check"
    );
    tm.keys(&pane, &["Enter", "1"]);
    tm.shows(&pane, "[Accept]");
    tm.close(&pane);
    let pane = reader();
    tm.shows(&pane, "Review version 2");
    tm.shows(&pane, "[Accept]");
    assert!(!tm.capture(&pane).contains("After submission 59"));
    tm.keys(&pane, &["PPage"; 10]);
    tm.shows(&pane, "Stream line 00");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "[Accept]");
    assert!(orb.run(&["--thread", &key, "status"])["accepted_result_id"].is_null());
    tm.keys(&pane, &["Enter", "Enter"]);
    tm.shows(&pane, "Done");
    tm.close(&pane);
    let pane = reader();
    tm.shows(&pane, "After submission 59");
    assert!(
        !tm.capture(&pane).contains("Review version 2"),
        "opening Done should follow the latest update"
    );
    let done = orb.run(&["--thread", &key, "status"]);
    assert_eq!(&done["accepted_result_id"], current);
    assert_eq!(
        done["history"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "result_accepted")
            .count(),
        1
    );
    assert_eq!(done["turns"].as_array().unwrap().len(), 1);
    assert_eq!(
        fs::read_to_string(work.join("processes"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn an_unfocused_reader_cannot_accept_a_result() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    orb.run(&["say", "Submit"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Revised result");
    tm.shows(&pane, "[Accept]");
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[O"]);
    tm.keys(&pane, &["Enter"]);
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[I"]);
    tm.keys(&pane, &["?"]);
    tm.shows(&pane, "Keyboard shortcuts");
    assert!(orb.run(&["status"])["accepted_result_id"].is_null());
    tm.keys(&pane, &["?"]);
    tm.shows(&pane, "[Accept]");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Done");
}

#[test]
fn a_refocused_result_cannot_accept_a_new_revision_on_the_next_enter() {
    let mut orb = Orb::new();
    let mut config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    config["worker"] = json!([
        "python3",
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/manual_review_worker.py"
        )
    ]);
    fs::write(&orb.config, config.to_string()).unwrap();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    orb.run(&["say", "Review while reading"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "[Accept]");
    tm.keys(&pane, &["PPage"; 6]);
    tm.shows(&pane, "History 00");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "[Accept]");
    let first = orb.run(&["status"])["result_id"].clone();

    fs::write(orb.dir.join("work/revise"), "").unwrap();
    tm.shows(&pane, "Revised");
    let latest = orb.run(&["status"])["result_id"].clone();
    assert_ne!(first, latest);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Result changed");
    assert!(orb.run(&["status"])["accepted_result_id"].is_null());
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Done");
    assert_eq!(orb.run(&["status"])["accepted_result_id"], latest);
}

#[test]
fn a_refocused_approval_cannot_grant_a_later_request() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    orb.run(&["say", "Stream and review"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.run(&["resize-window", "-t", &pane, "-x", "100", "-y", "52"]);
    tm.shows(&pane, "Stream line 59");
    let state = orb.run(&["status"]);
    orb.run(&["stop", state["active"]["id"].as_str().unwrap()]);
    orb.run(&["say", "Permission scope"]);
    tm.shows(&pane, "Which suite?");
    let state = orb.run(&["status"]);
    let turn = state["active"]["id"].as_str().unwrap();
    orb.run(&["answer", turn, "-4", "unit"]);
    tm.shows(&pane, "1 Allow once");
    tm.keys(&pane, &["PPage"; 6]);
    tm.shows(&pane, "Stream line 00");
    tm.keys(&pane, &["1"]);
    tm.shows(&pane, "1 Allow once");

    orb.run(&["approve", turn, "allow"]);
    tm.shows(&pane, "You allowed this request once.");
    tm.keys(&pane, &["1"]);
    tm.shows(&pane, "Request changed");
    assert_eq!(
        orb.run(&["status"])["summary"]["pending_request"]["id"],
        "deny"
    );
    tm.keys(&pane, &["2", "2"]);
    wait_status(&orb, "devbox/default", "turn_finished");
}

#[test]
fn a_refocused_question_cannot_start_an_answer_to_its_replacement() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    orb.run(&["say", "Overlapping questions"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Question 2/2");
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "Question 1/2");
    fs::write(orb.dir.join("work/step-permissions"), "").unwrap();
    tm.shows(&pane, "Question 1/3");
    let state = orb.run(&["status"]);
    let turn = state["active"]["id"].as_str().unwrap();
    let id = state["turns"][0]["requests"][0]["id"].as_str().unwrap();
    orb.run(&["answer", turn, id, "No thanks"]);
    tm.shows(&pane, "Question 2/2");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Request changed");
    assert!(!tm.capture(&pane).contains("Enter send"));
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Enter send");
    tm.type_text(&pane, "None");
    tm.keys(&pane, &["Enter"]);
    let done = wait_status(&orb, "devbox/default", "turn_finished");
    assert_eq!(done["turns"][0]["requests"][2]["state"], "resolved");
}

#[test]
fn a_refocused_turn_cannot_interrupt_a_new_turn() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    orb.run(&["say", "Stream and review"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Stream line 59");
    tm.keys(&pane, &["PPage"]);
    tm.shows(&pane, "Esc to bottom");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Esc interrupt");
    let state = orb.run(&["status"]);
    orb.run(&["stop", state["active"]["id"].as_str().unwrap()]);
    orb.run(&["say", "Async question"]);
    tm.shows(&pane, "Before question 59");
    let next = orb.run(&["status"])["active"]["id"].clone();
    assert_ne!(state["active"]["id"], next);
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Turn changed");
    assert_eq!(orb.run(&["status"])["active"]["id"], next);
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "You interrupted this turn.");
    assert!(orb.run(&["status"])["active"].is_null());
}

#[test]
fn escape_follows_the_stream_before_it_can_interrupt_or_leave_the_thread() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    orb.run(&["say", "Stream and review"]);
    tm.shows(&pane, "Stream line 59");
    let turn = orb.run(&["status"])["active"]["id"].clone();
    tm.keys(&pane, &["Up"]);
    tm.shows(&pane, "Esc to bottom");
    assert!(!tm.capture(&pane).contains("Esc interrupt"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Stream line 59");
    assert_eq!(orb.run(&["status"])["active"]["id"], turn);
    fs::write(orb.dir.join("work/step-stream"), "").unwrap();
    tm.shows(&pane, "More output 59");
    tm.shows(&pane, "Esc interrupt");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "You interrupted this turn.");
    tm.shows(&pane, "More output 59");
    let state = orb.run(&["status"]);
    assert!(state["active"].is_null());
    assert_eq!(state["turns"][0]["outcome"]["kind"], "interrupted");

    tm.keys(&pane, &["PPage"; 6]);
    tm.shows(&pane, "Stream line 00");
    tm.shows(&pane, "Esc to bottom");
    assert!(!tm.capture(&pane).contains("Esc dashboard"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "More output 59");
    tm.shows(&pane, "Esc dashboard");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
}

#[test]
fn async_choices_allow_keyboard_selection_or_a_custom_answer() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    fs::write(orb.dir.join("work/step-ask"), "").unwrap();
    orb.run(&["say", "Pick async"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "› Unit");
    tm.shows(&pane, "j/k");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "› Integration");
    tm.keys(&pane, &["NPage"; 5]);
    tm.shows(&pane, "More work 59");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "› Integration");
    tm.keys(&pane, &["Up"]);
    tm.shows(&pane, "› Unit");
    tm.keys(&pane, &["Down"]);
    tm.shows(&pane, "› Integration");
    tm.keys(&pane, &["j", "Enter"]);
    tm.type_text(&pane, "jk custom");
    tm.shows(&pane, "› jk custom");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "j/k choose");
    tm.keys(&pane, &["k"]);
    tm.shows(&pane, "› Integration");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Both suites passed.");
    tm.shows(&pane, "│ Integration");
}

#[test]
fn codex_group_accepts_exact_option_labels_and_typed_answers_in_one_reply() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    orb.run(&["say", "Pick answers"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "› main");
    tm.shows(&pane, "Latest build");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "› release  candidate");
    // Let the reader refresh while a non-default answer is selected.
    sleep(Duration::from_millis(650));
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Which suite?");
    tm.type_text(&pane, "jk tests");
    tm.shows(&pane, "› jk tests");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Got both answers.");
}

#[test]
fn async_codex_questions_stay_visible_and_answers_reach_the_running_turn() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    let reader = || tm.dashboard(&orb, &["--thread", "devbox/default"]);
    let pane = reader();
    orb.run(&["say", "Async question"]);
    tm.shows(&pane, "Before question 59");
    tm.keys(&pane, &["PPage"]);
    tm.shows(&pane, "Before question 20");
    tm.keys(&pane, &["NPage"]);
    tm.shows(&pane, "Before question 59");
    fs::write(orb.dir.join("work/step-ask"), "").unwrap();
    tm.shows(&pane, "Which suite?");
    tm.shows(&pane, "- Integration");
    tm.shows(&pane, "j/k choose");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "Enter send");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "j/k choose");
    tm.shows(&pane, "Esc to bottom");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "More work 59");
    tm.close(&pane);
    let dashboard = tm.all_threads(&orb, &[]);
    tm.shows(&dashboard, "Question · Which suite?");
    tm.close(&dashboard);
    let pane = reader();
    tm.shows(&pane, "Question on devbox");
    assert_eq!(tm.capture(&pane).matches("Which suite?").count(), 1);
    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "Run both");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Both suites passed.");
    tm.shows(&pane, "│ Run both");
    let done = wait_status(&orb, "devbox/default", "turn_finished");
    assert_eq!(done["turns"].as_array().unwrap().len(), 1);
    assert_eq!(done["turns"][0]["requests"].as_array().unwrap().len(), 1);
    assert_eq!(done["turns"][0]["requests"][0]["state"], "resolved");
    assert!(done["summary"]["pending_request"].is_null());
}

#[test]
fn enter_opens_a_follow_up_after_a_plain_agent_message() {
    let orb = scripted_orb();
    orb.run(&["say", "Message snapshots"]);
    let key = "devbox/default";
    let before = wait_status(&orb, key, "turn_finished");
    assert!(before["summary"]["pending_request"].is_null());
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", key]);
    tm.shows(&pane, "One more.");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Enter send");
    tm.type_text(&pane, "Retry and recover");
    tm.shows(&pane, "› Retry and recover");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "recovered");
    tm.shows(&pane, "i or Enter to reply");
    let after = wait_status(&orb, key, "turn_finished");
    assert_eq!(after["provider_thread_id"], before["provider_thread_id"]);
    assert_eq!(after["turns"].as_array().unwrap().len(), 2);
    assert_eq!(after["turns"][1]["input"]["text"], "Retry and recover");
    assert_eq!(after["turns"][1]["reply"], "First recovered");
}

#[test]
fn f3_leaves_the_reply_in_the_composer_and_ctrl_g_preserves_it_on_failure() {
    let orb = scripted_orb();
    orb.run(&["say", "Message snapshots"]);
    let key = "devbox/default";
    wait_status(&orb, key, "turn_finished");
    let tm = Tmux::for_orb(&orb);
    set_prompt_editor(&orb, &tm);
    let pane = tm.dashboard(&orb, &["--clean", "--thread", key]);
    tm.shows(&pane, "One more.");
    tm.keys(&pane, &["i", "Retry", "F3", " and"]);
    tm.shows(&pane, "Ctrl+G editor");
    assert!(!tm.capture(&pane).contains("F3"));
    tm.shows(&pane, "› Retry and");

    tm.keys(&pane, &["C-g"]);
    tm.shows(&pane, "Editor buffer");
    tm.shows(&pane, "One more.");
    tm.shows(&pane, "Retry and");
    tm.keys(&pane, &["abort", "Enter"]);
    tm.shows(&pane, "› Retry and");

    tm.keys(&pane, &["C-g"]);
    tm.shows(&pane, "Editor buffer");
    tm.keys(&pane, &[" recover", "Enter"]);
    tm.shows(&pane, "› Retry and recover");
    tm.shows(&pane, "Enter send");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "recovered");
    let done = wait_status(&orb, key, "turn_finished");
    assert_eq!(done["turns"].as_array().unwrap().len(), 2);
    assert_eq!(done["turns"][1]["input"]["text"], "Retry and recover");
}

#[test]
fn ctrl_g_answer_stays_unsent_and_bound_to_its_question_across_refresh() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    set_prompt_editor(&orb, &tm);
    let pane = tm.dashboard(&orb, &["--clean", "--thread", "devbox/default"]);
    orb.run(&["say", "Overlapping questions"]);
    tm.shows(&pane, "Question 2/2");
    tm.shows(&pane, "Which plugin workflow?");
    let turn = orb.run(&["status"])["active"]["id"].clone();
    assert!(turn.is_string());
    tm.keys(&pane, &["i", "Use", "F3", "C-g"]);
    tm.shows(&pane, "Editor buffer");
    tm.shows(&pane, "Which plugin workflow?");
    tm.shows(&pane, "Use");
    fs::write(orb.dir.join("work/step-permissions"), "").unwrap();
    // The editor covers the transcript. Wait for the new question before leaving it.
    let deadline = Instant::now() + Duration::from_secs(8);
    while orb.run(&["status"])["summary"]["pending_request"]["text"] != "Which permissions?" {
        assert!(Instant::now() < deadline, "third question did not arrive");
        sleep(Duration::from_millis(25));
    }
    tm.type_text(&pane, r"\nlazy.nvim");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question 2/3");
    tm.shows(&pane, "Enter send");
    tm.shows(&pane, "› Use");
    tm.shows(&pane, "lazy.nvim");
    let state = orb.run(&["status"]);
    assert_eq!(state["active"]["id"], turn);
    let requests = state["turns"][0]["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(requests.iter().all(|r| r["state"] == "open"));

    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question 2/2");
    let state = orb.run(&["status"]);
    let requests = &state["turns"][0]["requests"];
    assert_eq!(requests[0]["state"], "open");
    assert_eq!(requests[1]["state"], "resolved");
    assert_eq!(requests[2]["state"], "open");
    let calls = fs::read_to_string(orb.dir.join("work/calls")).unwrap();
    assert_eq!(
        calls
            .matches("> Which plugin workflow?\n\nUse\nlazy.nvim\n")
            .count(),
        1
    );
}

#[test]
fn overlapping_questions_target_the_selected_prompt_even_when_another_arrives() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    orb.run(&["say", "Overlapping questions"]);
    tm.shows(&pane, "Which plugin workflow?");
    tm.shows(&pane, "Question 2/2");
    tm.shows(&pane, "Tab next question");
    let rows = orb.run(&["list"]);
    assert_eq!(rows[0]["pending_request"]["text"], "Which plugin workflow?");
    let status = orb.run(&["status"]);
    assert_eq!(
        rows[0]["pending_request"],
        status["summary"]["pending_request"]
    );
    tm.keys(&pane, &["Enter"]);
    tm.type_text(&pane, "lazy.nvim");
    tm.shows(&pane, "› lazy.nvim");
    fs::write(orb.dir.join("work/step-permissions"), "").unwrap();
    tm.shows(&pane, "Question 2/3");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question 2/2");
    let state = orb.run(&["status"]);
    let requests = &state["turns"][0]["requests"];
    assert_eq!(requests[0]["state"], "open");
    assert_eq!(requests[1]["state"], "resolved");
    assert_eq!(requests[2]["state"], "open");
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "Question 1/2");
    tm.keys(&pane, &["i"]);
    tm.type_text(&pane, "No thanks");
    tm.keys(&pane, &["Enter"]);
    let done = wait_status(&orb, "devbox/default", "turn_finished");
    assert_eq!(done["turns"][0]["requests"][0]["state"], "resolved");
    assert_eq!(done["turns"][0]["requests"][2]["state"], "closed");
    let calls = fs::read_to_string(orb.dir.join("work/calls")).unwrap();
    assert!(
        calls.contains("> Which plugin workflow?\n\nlazy.nvim\n"),
        "{calls}"
    );
    assert!(
        calls.contains("> Open a browser?\n\nNo thanks\n"),
        "{calls}"
    );
}

#[test]
fn an_answer_in_progress_stays_visible_and_bound_to_its_request_when_another_reader_answers() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    set_prompt_editor(&orb, &tm);
    let first = tm.all_threads(&orb, &[]);
    tm.shows(&first, "n new thread");
    tm.keys(&first, &["n"]);
    tm.type_text(&first, "Permission scope");
    tm.keys(&first, &["Enter"]);
    tm.shows(&first, "Which suite?");
    let key = thread_key(&orb, "Permission scope");
    tm.keys(&first, &["i"]);
    tm.type_text(&first, "Unsent answer");
    tm.shows(&first, "› Unsent answer");
    tm.keys(&first, &["C-g"]);
    tm.shows(&first, "Editor buffer");
    tm.shows(&first, "Which suite?");
    let second = tm.dashboard(&orb, &["--thread", &key]);
    tm.shows(&second, "Which suite?");
    tm.keys(&second, &["i"]);
    tm.shows(&second, "› Unsent answer");
    tm.keys(&second, &["C-u"]);
    tm.type_text(&second, "unit");
    tm.keys(&second, &["Enter"]);
    tm.shows(&second, "1 Allow once");
    tm.keys(&second, &["NPage"; 4]);
    tm.shows(&second, "│ unit");
    tm.keys(&first, &["Enter"]);
    tm.shows(&first, "1 Allow once");
    tm.type_text(&first, "1");
    tm.shows(&first, "› Unsent answer1");
    tm.keys(&first, &["Enter"]);
    tm.shows(&first, "question has closed");
    let state = orb.run(&["--thread", &key, "status"]);
    assert_eq!(state["summary"]["pending_request"]["id"], "allow");
    assert_eq!(state["inbox"], json!([]));
    tm.keys(&first, &["Escape"]);
    tm.shows(&first, "1 allow once | 2 decline");
    tm.keys(&first, &["1"]);
    tm.shows(&first, "1 Allow once");
    tm.keys(&first, &["2"]);
    tm.close(&first);
    let restricted = tm.dashboard(&orb, &["--thread", &key]);
    tm.shows(&restricted, "\"availableDecisions\"");
    tm.shows(&restricted, "2 Decline");
    let frame = tm.capture(&restricted);
    assert!(
        !frame.contains("1 Allow once"),
        "decline-only request offered approval:\n{frame}"
    );
    tm.keys(&restricted, &["1", "2"]);
    tm.shows(&restricted, "Turn finished");
    let done = orb.run(&["--thread", &key, "status"]);
    assert_eq!(done["turns"].as_array().unwrap().len(), 1);
    assert!(
        done["turns"][0]["requests"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["state"] == "resolved")
    );
}

#[test]
fn dashboard_starts_with_sessions_only_and_highlights_the_last_opened_session() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["rename-thread", "Outside project"]);
    orb.run(&["create-session", "devbox/project", "Project"]);
    orb.run(&[
        "park",
        "Original task",
        "--session",
        "devbox/project",
        "--name",
        "Inside project",
    ]);
    let tm = Tmux::for_orb(&orb);
    for key in ["1", "Enter"] {
        let pane = tm.dashboard(&orb, &[]);
        tm.shows(&pane, "Active sessions");
        let frame = tm.capture(&pane);
        assert!(
            frame.contains("[0] default") && frame.contains("[1] Project"),
            "{frame}"
        );
        assert!(
            !frame.contains("Inside project") && !frame.contains("Outside project"),
            "{frame}"
        );
        tm.keys(&pane, &[key]);
        tm.shows(&pane, "[0] Inside project");
        assert!(!tm.capture(&pane).contains("Outside project"));
        tm.close(&pane);
    }
}

#[test]
fn parking_from_the_all_sessions_list_remembers_the_drafts_session() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/project", "Project"]);
    orb.run(&[
        "park",
        "Original task",
        "--session",
        "devbox/project",
        "--name",
        "Alpha",
    ]);
    let tm = Tmux::for_orb(&orb);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[1] Alpha");
    tm.keys(&pane, &["Down", "n"]);
    tm.shows(&pane, "New thread / Project");
    tm.keys(&pane, &["Beta", "F5"]);
    tm.shows(&pane, "[2] Beta");
    tm.close(&pane);

    let pane = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&pane, "Active sessions");
    assert!(!tm.capture(&pane).contains("Beta"));
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "devbox / Project");
    let frame = tm.capture(&pane);
    assert!(
        frame.contains("[1] Beta") && !frame.contains("devbox / default"),
        "{frame}"
    );
}

#[test]
fn dashboard_highlights_an_empty_session_until_it_is_archived() {
    let mut orb = Orb::new();
    orb.start();
    let tm = Tmux::for_orb(&orb);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Active sessions");
    tm.keys(&pane, &["n", "Project", "Enter"]);
    tm.shows(&pane, "devbox / Project");
    tm.close(&pane);

    let reader = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&reader, "Write a prompt");
    tm.close(&reader);

    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Active sessions");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "devbox / Project");
    let frame = tm.capture(&pane);
    assert!(
        frame.contains("No threads") && !frame.contains("devbox / default"),
        "{frame}"
    );
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "New thread / Project");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Esc sessions");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Active sessions");
    tm.keys(&pane, &["a"]);
    tm.shows(&pane, "Archived devbox / Project.");
    tm.close(&pane);

    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Active sessions");
    tm.shows(&pane, "[0] default");
    assert!(!tm.capture(&pane).contains("Project"));
}

#[test]
fn reopening_the_dashboard_shows_background_states_on_their_session_and_host_rows() {
    let orb = scripted_orb();
    let tm = Tmux::for_orb(&orb);
    let park = |name: &str, prompt: &str| {
        let dir = orb.dir.join("work").join(name);
        fs::create_dir(&dir).unwrap();
        let row = orb.run(&[
            "park",
            prompt,
            "--session",
            "buildbox/oauth",
            "--session-name",
            "OAuth",
            "--name",
            name,
            "--directory",
            dir.to_str().unwrap(),
        ]);
        assert_eq!(row["execution_host"], "devbox");
        format!("devbox/{}", row["thread_id"].as_str().unwrap())
    };
    let approval = park("Approval", "Permission scope");
    let failure = park("Broken suite", "Follow up");
    let review = park("Report", "Submit");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "buildbox / OAuth");
    tm.close(&pane);
    orb.run(&["--thread", &failure, "send"]);
    wait_status(&orb, &failure, "failed");
    orb.run(&["--thread", &review, "send"]);
    wait_status(&orb, &review, "ready_for_review");
    orb.run(&["--thread", &approval, "send"]);
    let waiting = wait_status(&orb, &approval, "waiting_for_you");
    let turn = waiting["active"]["id"].as_str().unwrap();
    orb.run(&["--thread", &approval, "answer", turn, "-4", "unit"]);

    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Grant these permissions");
    for panel in ["buildbox / OAuth", "Host devbox"] {
        tm.shows(&pane, panel);
        let frame = tm.capture(&pane);
        for (number, (name, status)) in [
            ("Approval", "* Waiting for you"),
            ("Broken suite", "Failed"),
            ("Report", "Ready for review"),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(
                frame.lines().any(
                    |l| l.trim_start().starts_with(&format!("[{number}] {name}"))
                        && l.contains(status)
                ),
                "{frame}"
            );
        }
        assert!(
            frame.contains("Fixture failure") && frame.contains("Grant these permissions"),
            "{frame}"
        );
        if panel == "buildbox / OAuth" {
            tm.keys(&pane, &["Tab"]);
        }
    }
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "1 Allow once");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["Down", "Enter"]);
    tm.shows(&pane, "Broken suite / OAuth");
    tm.shows(&pane, "Fixture failure");
    assert!(tm.capture(&pane).lines().any(|l| l.trim() == "Failed"));
    tm.shows(&pane, "First");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["Down", "Enter"]);
    tm.shows(&pane, "Revised result");
    tm.shows(&pane, "[Accept]");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Done");
    let done = orb.run(&["--thread", &review, "status"]);
    let versions = done["turns"][0]["submissions"].as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(done["accepted_result_id"], versions[1]["id"]);
    assert_eq!(
        orb.run(&["--thread", &approval, "status"])["summary"]["pending_request"]["id"],
        "allow"
    );
    assert_eq!(
        orb.run(&["--thread", &failure, "status"])["summary"]["status"],
        "failed"
    );
    assert!(orb.run(&["status"])["turns"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn two_readers_can_answer_a_command_workers_question_only_once() {
    let mut orb = Orb::new();
    let mut config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    config["worker"] = json!([
        "python3",
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/manual_review_worker.py"
        )
    ]);
    fs::write(&orb.config, config.to_string()).unwrap();
    orb.start();
    orb.run(&["say", "Ask for input"]);
    let key = "devbox/default";
    let waiting = wait_status(&orb, key, "waiting_for_you");
    let request = &waiting["summary"]["pending_request"];
    let turn = request["turn_id"].as_str().unwrap();
    let id = request["id"].as_str().unwrap();
    // A composer opened before the report can deliver this POST after the question arrives.
    let late = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(format!(
            "http://{}/control",
            config["listen"].as_str().unwrap()
        ))
        .bearer_auth(config["control_token"].as_str().unwrap())
        .query(&[("thread", key)])
        .json(&json!({"action": "follow_up", "text": "unrelated follow-up"}))
        .send()
        .await
        .unwrap();
    assert_eq!(late.status(), reqwest::StatusCode::BAD_REQUEST);
    assert_eq!(
        orb.run(&["--thread", key, "status"])["summary"]["pending_request"],
        *request
    );
    let tm = Tmux::for_orb(&orb);
    let reader = tm.dashboard(&orb, &["--thread", key]);
    tm.shows(&reader, "i or Enter to answer");
    tm.keys(&reader, &["i"]);
    tm.type_text(&reader, "stale answer");
    tm.shows(&reader, "› stale answer");
    orb.run(&["--thread", key, "answer", turn, id, "unit"]);
    tm.shows(&reader, "Which branch?");
    tm.keys(&reader, &["Enter"]);
    tm.shows(&reader, "question has closed");
    let replay = orb
        .command()
        .args(["--thread", key, "answer", turn, id, "stale answer"])
        .output()
        .unwrap();
    assert!(!replay.status.success(), "a second answer was accepted");
    tm.keys(&reader, &["Escape"]);
    tm.shows(&reader, "i or Enter to answer");
    tm.keys(&reader, &["i"]);
    tm.type_text(&reader, "main");
    tm.keys(&reader, &["Enter"]);
    tm.shows(&reader, "Checks passed for main");
    let state = wait_status(&orb, key, "ready_for_review");
    let inputs: Vec<_> = state["turns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| &t["input"]["text"])
        .collect();
    assert_eq!(inputs, vec!["Ask for input", "unit", "main"]);
    assert_eq!(state["inbox"], json!([]));
}
