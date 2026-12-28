//! Real editor saves and independent clients on one private tmux server.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::{fs, os::unix::fs::symlink, path::PathBuf};
use tmux::Tmux;

const COLUMNS: &str = include_str!("../examples/columns.orbmux/plugin/columns.lua");

fn setup(dev: bool) -> (Orb, Tmux, String, PathBuf) {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    let checkout = orb.dir.join("checkout");
    fs::create_dir_all(checkout.join("plugin")).unwrap();
    symlink(&checkout, config.join("columns.orbmux")).unwrap();
    let options = if dev { ", dev = true" } else { "" };
    fs::write(
        config.join("init.lua"),
        format!(r#"require("plug").setup({{{{dir="columns.orbmux", name="columns"{options}}}}})"#),
    )
    .unwrap();
    let script = checkout.join("plugin/columns.lua");
    fs::write(&script, COLUMNS).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    (orb, tm, pane, script)
}

fn health(tm: &Tmux, pane: &str, watching: bool) -> String {
    tm.command(pane, "Plug health");
    tm.shows(pane, "git version");
    let frame = tm.capture(pane);
    assert_eq!(frame.contains("Watching · columns"), watching, "{frame}");
    tm.keys(pane, &["q"]);
    frame
}

fn open(tm: &Tmux, pane: &str, title: &str) {
    tm.command(pane, "Columns");
    tm.shows(pane, title);
    tm.shows(pane, "> Plan [-]");
}

#[test]
fn save_by_rename_and_repair_preserve_both_tabs_only_in_the_opted_in_client() {
    let (orb, tm, pane, script) = setup(false);
    let manual = tm.dashboard(&orb, &[]);
    tm.shows(&manual, "[0] default");
    open(&tm, &manual, "Columns v1");
    health(&tm, &manual, false);

    tm.command(&pane, "Plug dev columns");
    tm.shows(&pane, "Watching · columns");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    health(&tm, &pane, true);
    open(&tm, &pane, "Columns v1");
    tm.keys(&pane, &["l", "x"]);
    tm.shows(&pane, "> Build [+]");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Tab 2 · review");
    open(&tm, &pane, "Columns v1");
    tm.keys(&pane, &["x"]);
    tm.shows(&pane, "> Plan [+]");

    let temp = script.with_extension("lua.tmp");
    fs::write(&temp, COLUMNS.replace("Columns v1", "Columns v2")).unwrap();
    fs::rename(&temp, &script).unwrap();
    tm.shows(&pane, "Reloaded · columns");
    tm.shows(&pane, "Columns v2");
    tm.shows(&pane, "> Plan [+]");
    tm.shows(&pane, "Build [-]");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "Columns v2");
    tm.shows(&pane, "> Build [+]");
    tm.shows(&pane, "Plan [-]");

    fs::write(&script, format!("local =\n{COLUMNS}")).unwrap();
    tm.shows(&pane, "Reload failed · columns");
    let error = health(&tm, &pane, true);
    assert!(error.contains("plugin/columns.lua:1"), "{error}");
    tm.shows(&pane, "Columns v2");
    tm.keys(&pane, &["l", "x"]);
    tm.shows(&pane, "> Review [+]");
    fs::write(&script, COLUMNS.replace("Columns v1", "Columns v3")).unwrap();
    tm.shows(&pane, "Columns v3");
    tm.shows(&pane, "> Review [+]");
    tm.shows(&pane, "Build [+]");
    tm.command(&pane, "Tab next");
    tm.shows(&pane, "Tab 2 · review");
    tm.shows(&pane, "Columns v3");
    tm.shows(&pane, "> Plan [+]");
    tm.shows(&pane, "Review [-]");
    let report = health(&tm, &pane, true);
    assert!(!report.contains("Reload failed"), "{report}");
    tm.shows(&manual, "Columns v1");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn a_module_saved_by_rename_refreshes_once_and_keeps_the_selected_thread() {
    let (orb, tm, pane, script) = setup(false);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Enter open");
    for name in ["Alpha", "Beta"] {
        orb.run(&[
            "park",
            "private draft",
            "--session",
            "devbox/default",
            "--name",
            name,
        ]);
    }
    tm.shows(&pane, "Beta");
    let modules = orb.dir.join("checkout/lua/board");
    fs::create_dir_all(&modules).unwrap();
    let module = modules.join("title.lua");
    fs::write(&module, "return 'Initial'").unwrap();
    // Expose successful activations in the title so duplicate reloads are observable.
    let counter = r#"
        local title = require("board.title")
        local reloads = 0
        orb.lifecycle({
          on_save = function() return {version = 1, reloads = reloads} end,
          on_restore = function(old) reloads = old.reloads + 1 end,
        })
    "#;
    let board = include_str!("../examples/kanban.orbmux/plugin/kanban.lua").replace(
        r#""Kanban  " .. total"#,
        r#"title .. " #" .. reloads .. "  " .. total"#,
    );
    fs::write(script, format!("{counter}{board}")).unwrap();
    tm.command(&pane, "Plug dev columns");
    tm.shows(&pane, "Watching · columns");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "Initial #0");
    tm.shows(&pane, "> Alpha");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Beta");
    let temp = module.with_extension("lua.tmp");
    for title in ["Partial", "Complete"] {
        fs::write(&temp, format!("return '{title}'")).unwrap();
        fs::rename(&temp, &module).unwrap();
    }
    tm.shows(&pane, "Complete #1");
    tm.shows(&pane, "> Beta");
    fs::write(&module, "return 'Next'").unwrap();
    tm.shows(&pane, "Next #2");
    tm.shows(&pane, "> Beta");
}

#[test]
fn off_overrides_dev_across_full_reload_until_this_client_exits() {
    let (orb, tm, pane, script) = setup(true);
    health(&tm, &pane, true);
    tm.command(&pane, "Plug dev columns off");
    tm.shows(&pane, "Watch off · columns");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    health(&tm, &pane, false);
    open(&tm, &pane, "Columns v1");
    let other = tm.dashboard(&orb, &[]);
    tm.shows(&other, "[0] default");
    open(&tm, &other, "Columns v1");
    fs::write(&script, COLUMNS.replace("Columns v1", "Columns v2")).unwrap();
    tm.shows(&other, "Columns v2");
    tm.shows(&pane, "Columns v1");
    tm.command(&pane, "Plug reload columns");
    tm.shows(&pane, "Columns v2");
    health(&tm, &pane, false);

    tm.run(&["kill-pane", "-t", &pane]);
    let restarted = tm.dashboard(&orb, &[]);
    tm.shows(&restarted, "[0] default");
    open(&tm, &restarted, "Columns v2");
    fs::write(&script, COLUMNS.replace("Columns v1", "Columns v3")).unwrap();
    tm.shows(&restarted, "Columns v3");
    tm.shows(&other, "Columns v3");
}

#[test]
fn retargeting_the_checkout_stops_the_watch_without_approving_the_new_directory() {
    let (orb, tm, pane, _script) = setup(true);
    health(&tm, &pane, true);
    let approvals = orb.dir.join("state/orbmux/plug/approvals.json");
    let reviewed = fs::read(&approvals).unwrap();
    let other = orb.dir.join("unreviewed");
    fs::create_dir_all(other.join("plugin")).unwrap();
    fs::write(
        other.join("plugin/columns.lua"),
        COLUMNS.replace("Columns", "Unreviewed"),
    )
    .unwrap();
    let link = orb.dir.join("new-link");
    symlink(other, &link).unwrap();
    fs::rename(link, plug::config(&orb.dir).join("columns.orbmux")).unwrap();
    tm.shows(&pane, "Watch stopped · columns");
    let report = health(&tm, &pane, false);
    assert!(report.contains("Watch stopped · columns"), "{report}");
    tm.command(&pane, "Unreviewed");
    tm.shows(&pane, "Unknown command");
    assert_eq!(fs::read(approvals).unwrap(), reviewed);
}

#[test]
fn revoking_approval_stops_the_watch_and_retires_the_old_commands() {
    let (orb, tm, pane, script) = setup(true);
    health(&tm, &pane, true);
    open(&tm, &pane, "Columns v1");
    let approvals = orb.dir.join("state/orbmux/plug/approvals.json");
    fs::write(&approvals, "[]").unwrap();
    fs::write(script, COLUMNS.replace("Columns v1", "Columns v2")).unwrap();
    tm.shows(&pane, "Watch stopped · columns");
    tm.shows(&pane, "Run :Columns to reopen the board.");
    health(&tm, &pane, false);
    tm.command(&pane, "Columns");
    tm.shows(&pane, "Unknown command");
    assert_eq!(fs::read_to_string(approvals).unwrap(), "[]");
}
