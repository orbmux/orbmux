#[allow(dead_code)]
mod common;
#[path = "common/plug.rs"]
mod plug;
#[path = "common/tmux.rs"]
#[allow(dead_code)]
mod tmux;

use common::Orb;
use std::fs;

#[test]
fn source_exports_standalone_plugins_without_a_profile_or_git() {
    let home = tempfile::tempdir().unwrap();
    let plug = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_orbmux"))
            .env_clear()
            .env("PATH", home.path())
            .current_dir(home.path())
            .arg("plug")
            .args(args)
            .output()
            .unwrap()
    };
    let export = |role: &str| {
        let output = plug(&["source", role]);
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty());
        assert_eq!(
            output.stdout,
            fs::read(format!("src/plugins/bundled/{role}.lua")).unwrap()
        );
        output.stdout
    };
    let dashboard = export("dashboard");
    let reader = export("reader");
    let composer = export("composer");
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
    fs::write(home.path().join("mine.lua"), dashboard).unwrap();
    fs::write(home.path().join("reader.lua"), reader).unwrap();
    fs::write(home.path().join("composer.lua"), composer).unwrap();
    fs::write(home.path().join("sample.json"), r#"{"dashboard":{}}"#).unwrap();
    let test = plug(&[
        "test",
        "mine.lua",
        "--fixture",
        "sample.json",
        "--dashboard",
        "dashboard",
    ]);
    assert!(test.status.success(), "{test:?}");
    let report: serde_json::Value = serde_json::from_slice(&test.stdout).unwrap();
    assert_eq!(
        report["panels"]["members"]["active"]["empty_session"],
        "No threads"
    );
    let test = plug(&[
        "test",
        "reader.lua",
        "--fixture",
        "sample.json",
        "--reader",
        "reader",
    ]);
    assert!(test.status.success(), "{test:?}");
    let report: serde_json::Value = serde_json::from_slice(&test.stdout).unwrap();
    assert_eq!(report, serde_json::json!({"kind": "reader"}));
    let test = plug(&[
        "test",
        "composer.lua",
        "--fixture",
        "sample.json",
        "--composer",
        "composer",
    ]);
    assert!(test.status.success(), "{test:?}");
    let report: serde_json::Value = serde_json::from_slice(&test.stdout).unwrap();
    assert_eq!(report, serde_json::json!({"kind":"composer"}));
}

#[test]
fn health_without_orb() {
    let orb = Orb::new();
    fs::write(&orb.config, "malformed").unwrap();
    fs::write(orb.dir.join("work/init.lua"), "error('checkout')").unwrap();
    let out = plug::shell(&orb).args(["plug", "health"]).output().unwrap();
    assert!(out.status.success(), "{:?}", out);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains(orb.dir.join("config/orbmux").to_str().unwrap()) && text.contains("git"),
        "{text}"
    );
    assert!(!orb.dir.join("orb.log").exists() && !text.contains("checkout"));
    assert!(
        !plug::shell(&orb)
            .args(["--thread", "devbox/default", "plug", "health"])
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn portable_directory_reports_the_copied_file_and_clean_skips_it() {
    let mut orb = Orb::new();
    let dir = plug::config(&orb.dir);
    fs::create_dir_all(dir.join("lua/plugins")).unwrap();
    fs::write(dir.join("lua/plugins/board.lua"), "error('PRIVATE_MARKER')").unwrap();
    fs::write(dir.join("plugin/oops.lua"), "error('PRIVATE_SCRIPT')").unwrap();
    let out = plug::shell(&orb).args(["plug", "health"]).output().unwrap();
    assert!(out.status.success());
    let report = String::from_utf8(out.stdout).unwrap();
    assert!(report.contains("lua/plugins/board.lua:1"), "{report}");
    assert!(!report.contains("PRIVATE_") && !report.contains("fix init.lua"));
    assert!(!dir.join("init.lua").exists() && !dir.join("plug-lock.json").exists());
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "Clean mode");
    assert!(!tm.capture(&pane).contains("PRIVATE_"));
}

#[test]
fn clean_skips_config() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(config.join("init.lua"), "error('bad config')").unwrap();
    fs::write(config.join("plugin/oops.lua"), "while true do end").unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&pane, "[0] default");
    for role in ["dashboard", "reader", "composer"] {
        tm.command(&pane, &format!("help bundled-{role}"));
        tm.shows(&pane, &format!("orbmux plug source {role}"));
        tm.keys(&pane, &["e"]);
        tm.shows(&pane, "Backspace back");
        tm.shows(&pane, &format!("{role}.lua"));
        if role != "dashboard" {
            tm.shows(&pane, &format!("orb.ui.{role}"));
        }
        tm.keys(&pane, &["Escape"]);
        tm.shows(&pane, "[0] default");
    }
    tm.command(&pane, "help resolution");
    tm.shows(&pane, "resolve = true");
    tm.shows(&pane, "orbmux --clean");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "---@field resolve? boolean");
    tm.shows(&pane, "---@field api? integer");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "help distributions");
    tm.shows(&pane, "orbmux plug install-distribution alice/orbmux");
    tm.shows(&pane, r#"{ distribution = "alice/orbmux" }"#);
    tm.shows(&pane, "Fetch [y/N]");
    tm.shows(&pane, "plug-lock.json");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "---@field distribution string");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "Clean mode");
    assert!(!tm.capture(&pane).contains("bad config"));
    tm.keys(&pane, &["q"]);
    tm.keys(&pane, &["q"]);
}
