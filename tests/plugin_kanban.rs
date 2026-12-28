//! Exercise the bundled Lua board in a private client with synthetic threads.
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
use tmux::Tmux;

const KANBAN: &str = include_str!("../examples/kanban.orbmux/plugin/kanban.lua");

fn setup() -> (Orb, Tmux) {
    let mut orb = Orb::new();
    orb.start();
    let tm = client(&orb);
    (orb, tm)
}

fn client(orb: &Orb) -> Tmux {
    fs::write(plug::config(&orb.dir).join("plugin/kanban.lua"), KANBAN).unwrap();
    plug::client(orb, &orb.dir)
}

fn park(orb: &Orb, name: &str) -> String {
    let dir = orb.dir.join("work").join(name);
    fs::create_dir(&dir).unwrap();
    let row = orb.run(&[
        "park",
        "Check the live board",
        "--session",
        "devbox/default",
        "--name",
        name,
        "--directory",
        dir.to_str().unwrap(),
    ]);
    format!("devbox/{}", row["thread_id"].as_str().unwrap())
}

#[test]
fn filtered_reader_round_trip_keeps_the_approval_and_private_reply_for_ctrl_g() {
    let (orb, tm) = setup();
    orb.run(&["say", "Run both suites"]);
    let key = park(&orb, "Alpha");
    orb.run(&["--thread", &key, "send"]);
    let editor = orb.dir.join("editor.sh");
    fs::write(
        &editor,
        "sed -i 's/private-reply/private-reply edited/' \"$1\"\n",
    )
    .unwrap();
    tm.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        &format!("sh '{}'", editor.display()),
    ]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Now checking integration.");
    tm.keys(&pane, &["i", "private-reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "> Alpha");
    tm.shows(&pane, "approval");
    tm.keys(&pane, &["/Alpha", "Enter"]);
    tm.shows_row(&pane, "Kanban 1");
    assert!(!tm.capture(&pane).contains("private-reply"));
    let before = orb.run(&["--thread", &key, "status"]);
    assert!(!before["summary"]["pending_request"].is_null());
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Proceed?");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> Alpha");
    tm.shows_row(&pane, "Kanban 1");
    let after = orb.run(&["--thread", &key, "status"]);
    assert_eq!(
        before["summary"]["pending_request"],
        after["summary"]["pending_request"]
    );
    assert_eq!(before["turns"], after["turns"]);

    tm.keys(&pane, &["/", "C-u", "integration", "Enter"]);
    tm.shows(&pane, "No matches");
    tm.command(&pane, "Plug previews kanban.lua");
    tm.shows(&pane, "Allow conversation excerpts");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "finished  devbox");
    tm.keys(&pane, &["/", "C-u", "private-reply", "Enter"]);
    tm.shows(&pane, "No matches");
    tm.keys(&pane, &["/", "C-u", "both suites", "Enter"]);
    tm.shows(&pane, "> default");
    assert!(!tm.capture(&pane).contains("Now checking integration."));
    tm.command(&pane, "Plug revoke kanban.lua");
    tm.shows(&pane, "Kanban detached");
    tm.keys(&pane, &["q", "i", "C-g"]);
    tm.shows(&pane, "private-reply edited");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn change_horizontal_movement_and_recover_a_bad_edit_with_lua_alone() {
    let (orb, tm) = setup();
    // At 120 columns the wide glyph straddles the last cell of Waiting.
    let beta = format!("Beta{}界more", "x".repeat(21));
    for name in ["Alpha", beta.as_str()] {
        let key = park(&orb, name);
        orb.run(&["--thread", &key, "send"]);
    }
    for name in ["Note A", "Note B"] {
        park(&orb, name);
    }
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "120"]);
    tm.command(&pane, "Kanban");
    tm.shows_row(&pane, "Waiting 2 Working 0 Review 0 Other 3");
    tm.keys(&pane, &["kj"]);
    tm.shows(&pane, "> Beta");
    assert!(!tm.capture(&pane).contains('界'));
    tm.keys(&pane, &["l"]);
    tm.shows(&pane, "> Note B");
    tm.run(&["resize-window", "-t", &pane, "-x", "50"]);
    tm.shows_row(&pane, "Other 3\nNote A");
    tm.shows(&pane, &beta);
    tm.shows(&pane, "> Note B");
    tm.keys(&pane, &["ljj"]);
    tm.shows(&pane, "> default");
    tm.keys(&pane, &["h"]);
    tm.shows(&pane, "> Beta");

    let reopen = |source: &str| {
        tm.keys(&pane, &["q"]);
        tm.shows(&pane, "n new thread");
        fs::write(plug::config(&orb.dir).join("plugin/kanban.lua"), source).unwrap();
        tm.command(&pane, "Plug reload");
        tm.shows(&pane, "Reloaded");
        tm.command(&pane, "Kanban");
        tm.shows(&pane, "> Alpha");
        tm.keys(&pane, &["jl"]);
    };
    let change = |target: &str| KANBAN.replace("target[math.min(position, #target)]", target);
    reopen(&change("target[1]"));
    tm.shows(&pane, "> Note A");
    reopen(&change("\"missing\""));
    tm.shows(&pane, "kanban.lua region key l");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "kanban.lua · region key l");
    tm.shows(&pane, "unknown region ID");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "> Beta");
    reopen(KANBAN);
    tm.shows(&pane, "> Note B");
}

#[test]
fn clean_help_embeds_the_actual_board() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help kanban");
    tm.shows(&pane, "plugin/kanban.lua");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "local function group(thread)");
}

#[test]
fn matching_local_and_remote_ids_stay_distinct_when_the_waiting_host_goes_offline() {
    let mut laptop = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&laptop, &dev);
    dev.start();
    laptop.start();
    dev.run(&["say", "Permission scope"]);
    let tm = client(&laptop);
    let pane = tm.all_threads(&laptop, &[]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "50"]);
    tm.command(&pane, "Kanban");
    // A remote catalog can arrive after the initial local selection.
    tm.shows_row(&pane, "question devbox/main");
    tm.keys(&pane, &["h"]);
    tm.shows_row(&pane, "> main\nquestion devbox/main");
    tm.keys(&pane, &["l"]);
    tm.shows_row(&pane, "> main\nparked laptop/main");
    tm.keys(&pane, &["h"]);
    tm.shows_row(&pane, "> main\nquestion devbox/main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question on devbox");
    tm.keys(&pane, &["BSpace"]);
    tm.shows_row(&pane, "> main\nquestion devbox/main");
    dev.stop();
    tm.shows_row(&pane, "> main\noffline devbox/main");
    tm.keys(&pane, &["Enter", "/", "laptop/main", "Enter"]);
    tm.shows_row(&pane, "Kanban 1");
    tm.shows_row(&pane, "> main\nparked laptop/main");
}

#[test]
fn two_boards_keep_distinct_queries_and_scroll_through_a_resize_and_rename() {
    let (orb, tm) = setup();
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        r#"require("plug").place({["kanban.lua"]="split"})"#,
    )
    .unwrap();
    let mut last = String::new();
    for index in 1..=9 {
        last = park(&orb, &format!("Task {index}"));
    }
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "48"]);
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "> Task 1");
    tm.keys(&pane, &["/devbox/default", "Enter"]);
    tm.shows(&pane, "> default");
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "▶ Pane 3");
    tm.keys(&pane, &["/Task", "Enter"]);
    tm.shows_row(&pane, "Kanban 9");
    tm.keys(&pane, &["jjjjjjjj"]);
    tm.shows(&pane, "> Task 9");
    assert!(!tm.capture(&pane).contains("Kanban  9"));
    tm.run(&["resize-window", "-t", &pane, "-x", "50"]);
    tm.shows(&pane, "Other  1");
    tm.shows(&pane, "> Task 9");
    tm.shows(&pane, "> default");
    orb.run(&["--thread", &last, "rename-thread", "Task 0"]);
    tm.shows(&pane, "> Task 0");
    tm.shows(&pane, "/Task");
    tm.keys(&pane, &["C-b", "Up", "/", "C-u", "none", "Enter"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "No matches");
    tm.shows(&pane, "> Task 0");
    tm.run(&["resize-window", "-t", &pane, "-x", "120"]);
    tm.shows(&pane, "/Task · h previous group · j next card");
    tm.shows(&pane, "No matches");
    tm.shows(&pane, "> Task 0");
}
