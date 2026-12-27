#[allow(dead_code)]
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;

fn explain(orb: &Orb, name: &str) -> String {
    let output = plug::shell(orb)
        .args(["plug", "explain", name])
        .output()
        .unwrap();
    let report = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{report}");
    assert!(
        !report.contains("Client")
            && !report.contains("PRIVATE")
            && !report.contains('\x1b')
            && !report.contains(orb.dir.to_str().unwrap()),
        "{report}"
    );
    report
}

fn contains(report: &str, parts: &[&str]) {
    for part in parts {
        assert!(report.contains(part), "missing {part} in {report}");
    }
}

#[test]
fn conflicts_and_dependencies_are_actionable_before_install() {
    let orb = Orb::new();
    let files = plug::config(&orb.dir).join("lua/plugins");
    fs::create_dir_all(&files).unwrap();
    fs::write(
        files.join("one.lua"),
        r#"return {
        {"one/board", opts={secret="PRIVATE"}},
        {"team/tools", branch="main"},
        {"team/reader", dependencies={"team/old"}},
        {"team/modern", api=99},
    }"#,
    )
    .unwrap();
    fs::write(
        files.join("two.lua"),
        r#"return {
        {"two/board"}, {"team/tools", tag="v1"},
        {"team/old", enabled=false}
    }"#,
    )
    .unwrap();
    contains(
        &explain(&orb, "board"),
        &[
            "Unresolved",
            "one/board",
            "two/board",
            "one.lua",
            "two.lua",
            "alias",
        ],
    );
    contains(
        &explain(&orb, "tools"),
        &["branch:main", "tag:v1", "one.lua", "two.lua", "edit"],
    );
    contains(
        &explain(&orb, "modern"),
        &[
            "requires API 99",
            "client provides API 1",
            "one.lua",
            "compatible",
        ],
    );
    contains(
        &explain(&orb, "reader"),
        &["reader -> old", "disabled", "two.lua", "one.lua", "enable"],
    );
    contains(&explain(&orb, "old"), &["Disabled", "two.lua"]);
    contains(&explain(&orb, "PRIVATE\x1b[2J"), &["Unknown plugin"]);
    assert!(!orb.dir.join("config/orbmux/plug-lock.json").exists());
    assert!(!orb.dir.join("state/orbmux/plug").exists());
    assert!(!orb.dir.join("data/orbmux/plug").exists());
}

#[test]
fn private_options_script_errors_and_credentials_never_reach_the_report() {
    let orb = Orb::new();
    let root = plug::config(&orb.dir);
    fs::write(root.join("plugin/broken.lua"), "error('PRIVATE')").unwrap();
    fs::write(root.join("init.lua"), r#"require('plug').setup({
        {"ssh://PRIVATE@example.org/board.git", cmd="Board", opts={
            title="PRIVATE\27[2J", ["PRIVATE[2J"]="bad", ["look.color"]=false, look={color="PRIVATE"}
        }}
    })"#).unwrap();
    let report = explain(&orb, "board");
    contains(
        &report,
        &[
            "example.org/board.git",
            "opts.title",
            "opts.look.color",
            "opts[\"look.color\"]",
            "personal/init.lua",
        ],
    );
    contains(&explain(&orb, "broken.lua"), &["plugin/broken.lua"]);
    fs::write(root.join("init.lua"), "error('PRIVATE')").unwrap();
    contains(&explain(&orb, "board"), &["init.lua", "--clean"]);
}

#[test]
fn keyboard_explain_preserves_selection_and_separates_a_failed_reload() {
    let mut orb = Orb::new();
    let config = plug::config(&orb.dir);
    fs::write(config.join("plugin/first.lua"), "-- first").unwrap();
    fs::write(
        config.join("plugin/second.lua"),
        "orb.command('Second', function() end)",
    )
    .unwrap();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug");
    tm.shows(&pane, "Loaded  second.lua");
    tm.keys(&pane, &["j", "e"]);
    tm.shows(&pane, "Disk  second.lua");
    tm.shows(&pane, "Client  active");
    tm.keys(&pane, &["Home", "BSpace", "Enter"]);
    tm.shows(&pane, "plugin/second.lua");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");

    fs::write(config.join("plugin/second.lua"), "error('PRIVATE')").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Plug explain second.lua");
    tm.shows(&pane, "previous selection kept");
    assert!(!tm.capture(&pane).contains("PRIVATE"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "help explain");
    tm.shows(&pane, "requires API");
    tm.shows(&pane, "Client differs from disk");
}

#[test]
fn report_limits_large_option_maps_and_never_renders_unsafe_refs() {
    let orb = Orb::new();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"
        local opts = { [string.rep("PRIVATE", 100)] = true }
        for i = 1, 1500 do opts["visible" .. i] = "PRIVATE" end
        require("plug").setup({{"team/board", branch="PRIVATE@host", opts=opts}})
    "#,
    )
    .unwrap();
    let report = explain(&orb, "board");
    contains(
        &report,
        &["[hidden ref]", "opts.[hidden]", "More entries omitted"],
    );
    assert!(report.lines().count() <= 513 && report.lines().all(|l| l.len() <= 1024));
}

#[test]
fn recovery_can_explain_a_cold_api_mismatch_and_clean_mode_skips_the_profile() {
    let mut orb = Orb::new();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        "require('plug').setup({{'team/board',api=42}})",
    )
    .unwrap();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Dashboard unavailable");
    tm.command(&pane, "Plug explain board");
    tm.shows(&pane, "Disk  board · Unresolved");
    tm.shows(&pane, "requires API 42");
    tm.shows(&pane, "personal/init.lua");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Dashboard unavailable");
    let clean = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&clean, "[0] default");
    tm.command(&clean, "Plug explain board");
    tm.shows(&clean, "user Lua and plugins are disabled");
    assert!(!tm.capture(&clean).contains("API 42"));
}

#[test]
fn named_reload_failure_is_visible_until_the_repair_succeeds() {
    let mut orb = Orb::new();
    let config = plug::config(&orb.dir);
    fs::create_dir_all(config.join("local/plugin")).unwrap();
    let script = config.join("local/plugin/init.lua");
    fs::write(&script, "-- working").unwrap();
    fs::write(
        config.join("init.lua"),
        "require('plug').setup({{dir='local'}})",
    )
    .unwrap();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    fs::write(&script, "error('PRIVATE')").unwrap();
    tm.command(&pane, "Plug reload local");
    tm.shows(&pane, "Reload failed · local");
    tm.command(&pane, "Plug explain local");
    tm.shows(&pane, "previous selection kept");
    assert!(!tm.capture(&pane).contains("PRIVATE"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    fs::write(&script, "-- repaired").unwrap();
    tm.command(&pane, "Plug reload local");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Plug explain local");
    tm.shows(&pane, "Client  active");
    tm.shows(&pane, "Source  personal/local");
    assert!(!tm.capture(&pane).contains("previous selection kept"));
}

#[test]
fn unused_manager_rows_explain_the_remaining_lock_without_claiming_an_owner() {
    let orb = Orb::new();
    let config = plug::config(&orb.dir);
    fs::write(config.join("plug-lock.json"),r#"{"version":1,"plugins":{
        "board":{"source":"https://github.com/team/board.git","requested":"tag:v2","commit":"0123456789012345678901234567890123456789"}
    }}"#).unwrap();
    contains(
        &explain(&orb, "board"),
        &[
            "Unused",
            "team/board",
            "tag:v2",
            "0123456789012345678901234567890123456789",
        ],
    );
}
