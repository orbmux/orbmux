//! Composer loading, private Vim editing and recovery in real terminals.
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

fn script(orb: &Orb) {
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("plugin/modal.lua"),
        r#"
        orb.ui.composer("modal", function(v)
            assert(not v.text and not v.cursor and not v.key and not v.registers)
            return {vim=true,rows={{text="My private "..v.kind},"editor","controls"}}
        end)
    "#,
    )
    .unwrap();
    fs::write(
        config.join("init.lua"),
        r#"require('plug').composer({plugin='modal.lua',view='modal'})"#,
    )
    .unwrap();
}

fn reload(tm: &tmux::Tmux, pane: &str) {
    tm.keys(pane, &["C-o", "Plug reload", "Enter"]);
}

#[test]
fn vim_edits_the_same_reply_and_standard_reload_returns_to_plain_typing() {
    let mut orb = Orb::new();
    orb.start();
    script(&orb);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "My private prompt");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["i", "hello world", "Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["0", "c", "w", "new"]);
    tm.shows(&pane, "new world");
    tm.shows(&pane, "INSERT");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["u"]);
    tm.shows(&pane, "hello world");
    tm.keys(&pane, &["A", "Enter", "second", "F3", " line"]);
    tm.shows(&pane, "second line");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
    fs::write(plug::config(&orb.dir).join("init.lua"), "").unwrap();
    reload(&tm, &pane);
    tm.shows(&pane, "Enter send | F5 draft");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "second line!");
    assert!(!tm.capture(&pane).contains("INSERT"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "hello world");
    tm.shows(&pane, "second line!");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn disabling_a_live_composer_keeps_the_draft_until_a_valid_reload() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    let init = config.join("init.lua");
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["n", "my original"]);
    tm.shows(&pane, "my original");
    fs::write(&init, "require('plug').composer(false)").unwrap();
    reload(&tm, &pane);
    tm.shows(&pane, "Composer disabled");
    assert!(!tm.capture(&pane).contains("my original"));
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[200~PASTED\x1b[201~"]);
    tm.keys(&pane, &["hidden", "F5", "Enter"]);
    fs::write(
        &init,
        "require('plug').composer({plugin='missing.lua',view='a'})",
    )
    .unwrap();
    reload(&tm, &pane);
    tm.shows(&pane, "missing.lua");
    tm.shows(&pane, "Composer disabled");
    fs::write(&init, "").unwrap();
    reload(&tm, &pane);
    tm.shows(&pane, "my original");
    let output = tm.capture(&pane);
    assert!(
        !output.contains("hidden") && !output.contains("PASTED"),
        "{output}"
    );
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn clean_mode_ignores_disabled_composer_and_ordinary_clients_never_fall_back() {
    let mut orb = Orb::new();
    orb.start();
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        "require('plug').composer(false)",
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "Composer disabled");
    tm.keys(&pane, &["hidden", "Enter", "Escape"]);
    tm.shows(&pane, "Write a prompt");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
    let clean = tm.dashboard(&orb, &["--clean", "--thread", "devbox/default"]);
    tm.shows(&clean, "Write a prompt");
    tm.keys(&clean, &["i", "default editor"]);
    tm.shows(&clean, "default editor");
}

#[test]
fn enter_on_a_parked_modal_reply_sends_the_reviewed_text_once() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Run both suites"]);
    script(&orb);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "i", "Message snapshots"]);
    tm.shows(&pane, "INSERT");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "Local draft");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
    tm.keys(&pane, &["Enter"]);
    let state = native::until(
        || orb.run(&["status"]),
        |state| state["turns"].as_array().unwrap().len() == 2,
    );
    assert_eq!(state["turns"][1]["input"]["text"], "Message snapshots");
}
