//! Run the published Lua scripts in a private tmux server and test orb.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

fn setup() -> (Orb, Tmux) {
    let mut orb = Orb::new();
    let scripts = plug::config(&orb.dir).join("plugin");
    for name in ["board", "scratch", "regions"] {
        let path = format!("examples/{name}.orbmux/plugin/{name}.lua");
        fs::copy(&path, scripts.join(format!("{name}.lua"))).expect(&path);
    }
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    (orb, tm)
}

#[test]
fn steps_uses_the_users_popup_and_stops_at_the_first_and_last_row() {
    let (orb, tm) = setup();
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        r#"require("plug").place({ ["regions.lua"] = "popup" })"#,
    )
    .unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help regions");
    tm.shows(&pane, "canvas:region");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "orb.command(\"Steps\"");
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "Steps");
    tm.shows(&pane, "┌");
    tm.shows(&pane, "> Plan");
    tm.keys(&pane, &["kkj"]);
    tm.shows(&pane, "> Implement");
    tm.keys(&pane, &["jjj"]);
    tm.shows(&pane, "> Review");
    tm.keys(&pane, &["k"]);
    tm.shows(&pane, "> Implement");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
}

#[test]
fn board_reflows_and_refreshes_without_editing_or_answering_the_request() {
    let (orb, tm) = setup();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.run(&["resize-window", "-t", &pane, "-x", "50", "-y", "16"]);
    tm.command(&pane, "AgentBoard");
    tm.shows_row(&pane, "Waiting 0\nWorking 0");
    orb.run(&["say", "Check the live board"]);
    tm.shows_row(&pane, "Waiting 1");
    let before = orb.run(&["status"]);
    assert!(!before["summary"]["pending_request"].is_null());
    let narrow = tmux::table_text(&tm.capture(&pane));
    for label in [
        "Agent board",
        "1 online",
        "Working 0",
        "Review 0",
        "Failed 0",
        "Interrupted 0",
        "Finished 0",
        "Done 0",
        "Parked 0",
    ] {
        assert!(narrow.contains(label), "missing {label} in\n{narrow}");
    }
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "24"]);
    tm.shows_row(&pane, "Review 0 Finished 0");
    orb.run(&[
        "park",
        "Check documentation",
        "--session",
        "devbox/default",
        "--name",
        "Docs",
    ]);
    tm.shows_row(&pane, "Interrupted 0 Parked 1");
    tm.shows_row(&pane, "2 online");
    let wide = tm.capture(&pane);
    assert!(
        tmux::table_text(&wide)
            .lines()
            .any(|line| line.contains("Waiting 1") && line.contains("Working 0")),
        "{wide}"
    );

    tm.keys(&pane, &["i", "x"]);
    tm.shows(&pane, "Read-only buffer");
    tm.keys(&pane, &["0"]);
    tm.shows(&pane, "read only");
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[200~yes\r\n\x1b[201~"]);
    tm.shows(&pane, "Read-only buffer");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "read only");
    assert_eq!(tm.capture(&pane), wide);
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Proceed?");
    let after = orb.run(&["status"]);
    assert_eq!(after["turns"], before["turns"]);
    assert_eq!(
        after["summary"]["pending_request"],
        before["summary"]["pending_request"]
    );
}

#[test]
fn scratch_keeps_undo_and_a_parked_reply_when_moved_beside_the_board() {
    let (orb, tm) = setup();
    let init = plug::config(&orb.dir).join("init.lua");
    let placement = fs::read_to_string("examples/placement/init.lua").unwrap();
    fs::write(&init, &placement).unwrap();
    orb.run(&["say", "Open command session"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.run(&["resize-window", "-t", &pane, "-x", "50", "-y", "16"]);
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "┌");
    tm.keys(&pane, &["i", "check tests", "Escape"]);
    tm.shows(&pane, "check tests");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["t", "t"]);
    tm.shows(&pane, "[x] check tests");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "private reply");

    fs::write(init, placement.replace("\"popup\"", "\"current\"")).unwrap();
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "24"]);
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "[x] check tests");
    assert!(!tm.capture(&pane).contains('┌'));
    tm.command(&pane, "AgentBoard");
    tm.shows(&pane, "Agent board");
    tm.shows_row(&pane, "Finished 1");
    let split = tm.capture(&pane);
    assert!(
        split.contains("│▶ Pane 2") && split.contains("[x] check tests"),
        "{split}"
    );
    assert_eq!(
        tm.run(&["list-panes", "-t", &pane, "-F", "#{pane_id}"]),
        pane
    );
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "Read-only buffer");
    tm.keys(&pane, &["C-a", "Left", "u"]);
    tm.shows(&pane, "[ ] check tests");
    tm.keys(&pane, &["C-a", "Right", "q"]);
    tm.shows(&pane, "t Toggle task");
    tm.keys(&pane, &["q", "i", " kept"]);
    tm.shows(&pane, "› private reply kept");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}
