//! Exercise the live Lua console with approved local plugins and a private tmux server.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

const COUNTER: &str = include_str!("../examples/debug.orbmux/plugin/debug.lua");

fn setup() -> (Orb, Tmux, String) {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({
            {dir="debug.orbmux", name="debug", dev=true},
            {dir="debug-tools", dev=true},
            {dir="closed", dev=true},
            {dir="left", dev=true},
            {dir="left.orbmux", dev=true},
        })"#,
    )
    .unwrap();
    let helpers = r#"
        local state = {count = 7}
        local function nested() orb.thread.compose() end
        local function navigate() nested() end
        local function log() orb.log.info("LOG_MARKER") end
        local function spin() while true do end end
        orb.dev.expose({state=state, navigate=navigate, log=log, spin=spin})
        orb.command("Tools", function()
          orb.ui.thread_picker({title="Tools", items=function(_, query)
            state.retained = query
            return {{index=1, label="Query length " .. #query}}
          end})
        end)
    "#;
    for (name, body) in [
        ("debug.orbmux", COUNTER),
        ("debug-tools", helpers),
        ("closed", "orb.command('Closed', function() end)"),
        ("left", "orb.dev.expose({state={count=1}})"),
        ("left.orbmux", "orb.dev.expose({state={count=2}})"),
    ] {
        let path = config.join(name).join("plugin");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("init.lua"), body).unwrap();
    }
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    (orb, tm, pane)
}

fn counter_instance(tm: &Tmux, pane: &str) -> usize {
    let prefix = "Lua live · debug #";
    tm.shows(pane, prefix);
    tm.capture(pane)
        .split_once(prefix)
        .unwrap()
        .1
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn the_counter_uses_live_state_until_a_named_reload() {
    let (_orb, tm, pane) = setup();
    tm.command(&pane, "Counter");
    tm.shows(&pane, "Counter 0");
    tm.command(&pane, "Lua debug");
    let original = counter_instance(&tm, &pane);
    tm.keys(&pane, &["i", "state.count=40", "Escape"]);
    tm.shows(&pane, "state.count=40");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "OK");
    tm.command(&pane, "lua =bump(2)");
    tm.shows(&pane, "42");
    tm.command(&pane, "lua =render()");
    tm.shows(&pane, "Counter 42");
    tm.command(&pane, "Lua reset");
    tm.shows(&pane, "Lua reset · history cleared");
    tm.shows(&pane, "state.count=40");
    tm.command(&pane, "lua =render()");
    tm.shows(&pane, "Counter 42");
    tm.keys(&pane, &["C-p"]);
    tm.shows(&pane, "History 1/1");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "j add one");
    tm.shows(&pane, "Counter 42");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Counter 43");
    tm.command(&pane, "Plug reload debug");
    tm.shows(&pane, "Reloaded · debug");
    tm.shows(&pane, "Counter 0");
    tm.command(&pane, "Lua debug");
    assert_ne!(counter_instance(&tm, &pane), original);
    tm.keys(&pane, &["C-p"]);
    tm.command(&pane, "lua =('fresh-'..state.count)");
    tm.shows(&pane, "fresh-0");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains("state.count=40") && !frame.contains("Counter 42"),
        "{frame}"
    );
}

#[test]
fn two_similarly_named_plugins_and_scratch_have_separate_data() {
    let (_orb, tm, pane) = setup();
    tm.command(&pane, "Lua debug");
    tm.shows(&pane, "Lua live · debug");
    tm.command(&pane, "lua state.count=18; return 'first-'..state.count");
    tm.shows(&pane, "first-18");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Lua debug-tools");
    tm.shows(&pane, "Lua live · debug-tools");
    tm.command(&pane, "lua =('other-'..state.count)");
    tm.shows(&pane, "other-7");
    tm.keys(&pane, &["C-p"]);
    assert!(!tm.capture(&pane).contains("first-18"));
    tm.command(&pane, "Lua");
    tm.shows(&pane, "Lua scratch");
    tm.command(&pane, "lua =('scratch-'..type(state))");
    tm.shows(&pane, "scratch-nil");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Counter");
    tm.shows(&pane, "Counter 18");
}

#[test]
fn live_calls_cannot_navigate_or_publish_console_text() {
    let (orb, tm, pane) = setup();
    tm.command(&pane, "Lua debug-tools");
    tm.shows(&pane, "Lua live · debug-tools");
    for (i, code) in ["navigate()", "log()", "spin()"].iter().enumerate() {
        tm.command(&pane, &format!("lua {code}"));
        tm.shows(&pane, "Lua error");
        tm.command(&pane, &format!("lua =('after-{i}-'..state.count)"));
        tm.shows(&pane, &format!("after-{i}-7"));
    }
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Messages");
    tm.shows(&pane, "Messages ·");
    let frame = tm.capture(&pane);
    for marker in ["LOG_MARKER", "after-2-7", "navigate()", "spin()"] {
        assert!(!frame.contains(marker), "{frame}");
    }
    let status = orb.run(&["status"]);
    assert!(status["turns"].as_array().unwrap().is_empty(), "{status}");
    assert!(status["draft"].is_null(), "{status}");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn retaining_a_picker_query_blocks_reattachment_until_reload() {
    let (_orb, tm, pane) = setup();
    tm.command(&pane, "Lua debug-tools");
    tm.shows(&pane, "Lua live · debug-tools");
    tm.command(&pane, "lua =('prior-'..state.count)");
    tm.shows(&pane, "prior-7");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Tools");
    tm.shows(&pane, "Query length 0");
    let query = "PRIVATE_QUERY";
    tm.keys(&pane, &[query]);
    tm.shows(&pane, &format!("Query length {}", query.len()));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Lua debug-tools");
    tm.shows(&pane, "Lua error");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains(query) && !frame.contains("prior-7"),
        "{frame}"
    );
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload debug-tools");
    tm.shows(&pane, "Reloaded · debug-tools");
    tm.command(&pane, "Lua debug-tools");
    tm.shows(&pane, "Lua live · debug-tools");
    tm.command(&pane, "lua =('clean-'..type(state.retained))");
    tm.shows(&pane, "clean-nil");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Messages");
    tm.shows(&pane, "Messages ·");
    assert!(!tm.capture(&pane).contains(query));
}

#[test]
fn attachment_requires_both_an_export_and_development_mode() {
    let (_orb, tm, pane) = setup();
    tm.command(&pane, "Lua closed");
    tm.shows(&pane, "no debug exports");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug dev debug off");
    tm.shows(&pane, "Watch off · debug");
    tm.command(&pane, "Lua debug");
    tm.shows(&pane, "requires :Plug dev debug");
    assert!(!tm.capture(&pane).contains("Lua live"));
}

#[test]
fn short_names_cannot_choose_between_two_instances() {
    let (_orb, tm, pane) = setup();
    tm.command(&pane, "Lua left");
    tm.shows(&pane, "ambiguous");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Lua left.orbmux");
    tm.shows(&pane, "Lua live · left.orbmux");
    tm.command(&pane, "lua =('exact-'..state.count)");
    tm.shows(&pane, "exact-2");
}

#[test]
fn a_watched_save_retires_the_live_console_and_its_history() {
    let (orb, tm, pane) = setup();
    tm.command(&pane, "Lua debug");
    tm.shows(&pane, "Lua live · debug");
    tm.keys(&pane, &["i", "=render()", "Escape"]);
    tm.shows(&pane, "=render()");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Counter 0");
    fs::write(
        plug::config(&orb.dir).join("debug.orbmux/plugin/init.lua"),
        COUNTER.replace("count = 0", "count = 91"),
    )
    .unwrap();
    tm.shows(&pane, "Lua detached");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains("Counter 0") && !frame.contains("=render()"),
        "{frame}"
    );
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Lua debug");
    tm.shows(&pane, "Lua live · debug");
    tm.keys(&pane, &["C-p"]);
    tm.command(&pane, "lua =render()");
    tm.shows(&pane, "Counter 91");
    tm.keys(&pane, &["C-p"]);
    tm.shows(&pane, "History 1/1");
    assert!(!tm.capture(&pane).contains("Counter 0"));
}

#[test]
fn stopping_development_retires_the_edited_instance() {
    let (_orb, tm, pane) = setup();
    tm.command(&pane, "Lua debug");
    tm.shows(&pane, "Lua live · debug");
    tm.command(&pane, "lua =bump(54)");
    tm.shows(&pane, "54");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug dev debug off");
    tm.shows(&pane, "debug instance retired");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Plug dev debug");
    tm.shows(&pane, "Watching · debug");
    tm.command(&pane, "Lua debug");
    tm.shows(&pane, "Lua live · debug");
    tm.command(&pane, "lua =render()");
    tm.shows(&pane, "Counter 0");
    tm.keys(&pane, &["C-p"]);
    tm.shows(&pane, "History 1/1");
    assert!(!tm.capture(&pane).contains("bump(54)"));
}

#[test]
fn the_exposure_example_ships_in_offline_help() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help orb.dev.expose");
    tm.shows(&pane, ":Lua debug");
    tm.shows(&pane, ":Plug reload debug");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "orb.dev.expose({");
    tm.shows(&pane, "local function bump(");
}
