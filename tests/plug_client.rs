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
