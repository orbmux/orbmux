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

fn personal(orb: &Orb, script: &str) {
    fs::write(plug::config(&orb.dir).join("plugin/waiting.lua"), script).unwrap();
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
    let pane = tm.dashboard(&orb, &[]);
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
