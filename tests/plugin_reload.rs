//! Exercise named reload through a real client in an isolated tmux server.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::{fs, path::Path};
use tmux::Tmux;

fn script(root: &Path, plugin: &str, body: &str) {
    let path = root.join(plugin).join("plugin");
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("init.lua"), body).unwrap();
}

fn approve(orb: &Orb) -> (Tmux, String) {
    let tm = plug::client(orb, &orb.dir);
    let pane = tm.all_threads(orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    (tm, pane)
}

fn check_command(tm: &Tmux, pane: &str, name: &str, title: &str) {
    tm.command(pane, name);
    tm.shows(pane, title);
    tm.keys(pane, &["q"]);
    tm.shows(pane, "[0] default");
}

#[test]
fn reload_library_updates_loaded_consumers_only() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({
            {dir="First",dependencies={{dir="Library"}}},
            {dir="Second",dependencies={{dir="Library"}}},
            {dir="Dormant",cmd="Later",dependencies={{dir="Library"}}},
            {dir="Counter"}
        })"#,
    )
    .unwrap();
    fs::create_dir_all(config.join("Library/lua")).unwrap();
    let module = config.join("Library/lua/label.lua");
    fs::write(&module, "return 'original'").unwrap();
    let consumer = r#"
        local label = require("label")
        orb.command("NAME", function()
            orb.ui.threads({title="NAME " .. label, filter=function() return true end})
        end)
    "#;
    for (name, command) in [
        ("First", "First"),
        ("Second", "Second"),
        ("Dormant", "Later"),
    ] {
        script(&config, name, &consumer.replace("NAME", command));
    }
    script(
        &config,
        "Counter",
        r#"
        local n = 0
        orb.command("Count", function()
            n = n + 1
            orb.ui.threads({title="Runs " .. n, filter=function() return true end})
        end)
        "#,
    );
    let (tm, pane) = approve(&orb);
    check_command(&tm, &pane, "Count", "Runs 1");
    check_command(&tm, &pane, "First", "First original");
    check_command(&tm, &pane, "Second", "Second original");
    fs::write(&module, "return 'updated'").unwrap();
    tm.command(&pane, "Plug reload Library");
    tm.shows(&pane, "Reloaded");
    check_command(&tm, &pane, "First", "First updated");
    check_command(&tm, &pane, "Second", "Second updated");
    check_command(&tm, &pane, "Count", "Runs 2");
    tm.command(&pane, "Plug");
    tm.shows_row(&pane, "On demand Dormant");
    tm.keys(&pane, &["q"]);
    check_command(&tm, &pane, "Later", "Later updated");
    // The full reload keeps its original behavior.
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    check_command(&tm, &pane, "Count", "Runs 1");

    // Replacing a shared source must retire the old consumers, even on failure.
    let approvals = orb.dir.join("state/orbmux/plug/approvals.json");
    let reviewed = fs::read(&approvals).unwrap();
    fs::rename(config.join("Library"), config.join("OldLibrary")).unwrap();
    fs::create_dir_all(config.join("Library/lua")).unwrap();
    fs::write(&module, "return 'unreviewed'").unwrap();
    tm.command(&pane, "Plug reload Library");
    tm.shows(&pane, "Reload failed · Library");
    tm.command(&pane, "First");
    tm.shows(&pane, "Unknown command");
    assert_eq!(fs::read(approvals).unwrap(), reviewed);
    check_command(&tm, &pane, "Count", "Runs 2");
}

const BOARD: &str = r#"
    local commands, builds = 0, 0
    orb.view.define("board", function()
        builds = builds + 1
        local label = "VERSION built " .. builds .. " calls " .. commands
        local buf = orb.buf.get_or_create("board", {text="seed"})
        orb.keymap.set("!", function(cursor)
            return "VERSION " .. cursor.line
        end, {buffer=buf, desc="Mark"})
        return buf, {render=function(c)
            c:text(1, 1, label)
            c:buffer(2, 1, c.width, c.height - 1)
        end}
    end)
    orb.command("Board", function()
        commands = commands + 1
        orb.view.show("board")
    end)
"#;

#[test]
fn two_open_boards_rebuild_without_replaying_commands_and_roll_back_together() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({{dir="Board"}})"#,
    )
    .unwrap();
    script(&config, "Board", &BOARD.replace("VERSION", "old"));
    let (tm, pane) = approve(&orb);
    tm.keys(&pane, &["0"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "private draft", "F5"]);
    tm.shows(&pane, "private draft");
    tm.command(&pane, "Board");
    tm.shows(&pane, "old built 1 calls 1");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "old seed");
    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.command(&pane, "Board");
    tm.shows(&pane, "old built 2 calls 2");
    tm.shows(&pane, "old seed");
    script(&config, "Board", &BOARD.replace("VERSION", "new"));
    tm.command(&pane, "Plug reload Board");
    tm.shows(&pane, "new built 1 calls 0");
    tm.shows(&pane, "new built 2 calls 0");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "new old seed");

    // The bad edit passes a generic 80-column preview. It fails in the actual split.
    let broken = BOARD.replace("VERSION", "broken").replace(
        "c:text(1, 1, label)",
        "if c.width < 60 then error('bad draw') end c:text(1, 1, label)",
    );
    script(&config, "Board", &broken);
    tm.command(&pane, "Plug reload Board");
    // The narrow footer holds the owner. The health report has the source and error.
    tm.shows(&pane, "Reload failed · Board");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "bad draw");
    tm.shows(&pane, "plugin/init.lua");
    assert!(!tm.capture(&pane).contains("private draft"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "new built 1 calls 0");
    tm.shows(&pane, "new built 2 calls 0");
    tm.keys(&pane, &["C-b", "Left", "!"]);
    tm.shows(&pane, "new new old seed");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains("broken") && !frame.contains("private draft"),
        "{frame}"
    );
    script(&config, "Board", &BOARD.replace("VERSION", "repaired"));
    tm.command(&pane, "Plug reload Board");
    tm.shows(&pane, "repaired built 1 calls 0");
    tm.shows(&pane, "repaired built 2 calls 0");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "git version");
    let health = tm.capture(&pane);
    assert!(!health.contains("bad draw"), "{health}");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "new new old seed");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "private draft");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn reload_dashboard_behind_an_unrelated_legacy_view_keeps_its_mappings() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"
        local plug = require("plug")
        plug.setup({{dir="inbox.orbmux", name="inbox"}})
        plug.dashboard({plugin="inbox", view="home"})
        "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/scratch.lua"),
        include_str!("../examples/scratch.orbmux/plugin/scratch.lua"),
    )
    .unwrap();
    let home = r#"
        orb.ui.dashboard("home", function()
            local buf = orb.buf.get_or_create("home", {editable=false})
            return buf, {threads=true, filter=true, regions=function(c, threads, query)
                c:text(1, 1, "Inbox [" .. query .. "]")
            end}
        end)
    "#;
    script(&config, "inbox.orbmux", home);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Dashboard unavailable");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Inbox []");
    tm.keys(&pane, &["/pending", "Enter"]);
    tm.shows(&pane, "Inbox [pending]");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "t Toggle task");
    tm.keys(&pane, &["i", "keep me", "Escape"]);
    tm.shows(&pane, "NORMAL");
    script(&config, "inbox.orbmux", &home.replace("Inbox", "Updated"));
    tm.command(&pane, "Plug reload inbox");
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "[ ] keep me");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Updated [pending]");
}

#[test]
fn dashboard_panels_survive_a_failed_canvas_draw_until_repaired() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"
        local plug = require("plug")
        plug.setup({{dir="home"}})
        plug.dashboard({plugin="home", view="dashboard"})
        "#,
    )
    .unwrap();
    script(
        &config,
        "home",
        include_str!("../src/plugins/bundled/dashboard.lua"),
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Dashboard unavailable");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Tab host");
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "Host devbox");

    // A host-rendered panel has no Lua canvas yet. Validate its replacement at
    // the real terminal width before removing the old dashboard and its keys.
    let canvas = r#"
        orb.ui.dashboard("dashboard", function()
            local buf = orb.buf.get_or_create("dashboard", {editable=false})
            return buf, {render=function(c)
                if c.width >= 90 then error("bad canvas") end
                c:text(1, 1, "Repaired canvas")
                c:buffer(2, 1, c.width, c.height - 1)
            end}
        end)
    "#;
    script(&config, "home", canvas);
    tm.command(&pane, "Plug reload home");
    tm.shows(&pane, "Reload failed · home");
    tm.shows(&pane, "Host devbox");
    tm.keys(&pane, &["0"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Host devbox");

    let repaired = canvas.replace(r#"if c.width >= 90 then error("bad canvas") end"#, "");
    script(&config, "home", &repaired);
    tm.command(&pane, "Plug reload home");
    tm.shows(&pane, "Repaired canvas");
    assert!(!tm.capture(&pane).contains("Host devbox"));
}

#[test]
fn legacy_view_requires_explicit_close_before_named_reload() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({{dir="Legacy"}})"#,
    )
    .unwrap();
    let source = r#"
        orb.command("Legacy", function()
            local buf = orb.buf.get_or_create("notes", {text="legacy notes"})
            orb.keymap.set("!", function(cursor)
                return "retained " .. cursor.line
            end, {buffer=buf, desc="Mark"})
            orb.view.open(buf)
        end)
    "#;
    script(&config, "Legacy", source);
    let (tm, pane) = approve(&orb);
    tm.command(&pane, "Legacy");
    tm.shows(&pane, "legacy notes");
    script(&config, "Legacy", &source.replace("Legacy", "Repaired"));
    tm.command(&pane, "Plug reload Legacy");
    tm.shows(&pane, "retry");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "retained legacy notes");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload Legacy");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Repaired");
    tm.shows(&pane, "retained legacy notes");
}
