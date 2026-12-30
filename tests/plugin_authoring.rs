//! Exercise first launch and the installed help surface in isolated profiles.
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
use std::{fs, os::unix::fs::PermissionsExt};

fn first_launch(role: &str, width: &str) {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    fs::create_dir_all(dir.join("mine/plugin")).unwrap();
    fs::write(
        dir.join("mine/plugin/main.lua"),
        r#"
orb.ui.dashboard("custom", function()
  return orb.buf.get_or_create("home", {editable=false, text="Reviewed dashboard"})
end)
orb.ui.reader("custom", function()
  return {{text="Reviewed reader"}, "transcript", "status"}
end)
orb.ui.composer("custom", function()
  return {rows={{text="Reviewed composer"}, "editor", "controls"}}
end)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("init.lua"),
        format!(
            r#"
local plug = require("plug")
plug.setup({{{{dir="mine", name="mine"}}}})
plug.{}({{plugin="mine", view="custom"}})
"#,
            role.to_lowercase()
        ),
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.run(&["resize-window", "-t", &pane, "-x", width, "-y", "32"]);
    if role != "Dashboard" {
        tm.shows(&pane, "Active sessions");
        tm.keys(&pane, &["Enter"]);
        tm.shows(&pane, "Enter open");
        tm.keys(&pane, &["Enter"]);
        if role == "Composer" {
            tm.shows(&pane, "Write a prompt");
            tm.keys(&pane, &["i"]);
        }
    }
    tm.shows(&pane, role);
    let screen = tm.capture(&pane);
    assert!(screen.contains(":Plug install"), "{screen}");
    let command = |text| {
        if role == "Composer" {
            tm.keys(&pane, &["C-o", text, "Enter"]);
        } else {
            tm.command(&pane, text);
        }
    };
    let approvals = orb.dir.join("state/orbmux/plug/approvals.json");
    command("checkhealth");
    tm.shows(&pane, "local approval required");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, ":Plug install");
    command("Plug install");
    tm.shows(&pane, "Confirm");
    assert!(!approvals.exists());
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, &format!("Reviewed {}", role.to_lowercase()));
    assert!(approvals.is_file());
}

#[test]
fn dashboard_first_launch() {
    for width in ["50", "120"] {
        first_launch("Dashboard", width);
    }
}
#[test]
fn reader_first_launch() {
    for width in ["50", "120"] {
        first_launch("Reader", width);
    }
}
#[test]
fn composer_first_launch() {
    for width in ["50", "120"] {
        first_launch("Composer", width);
    }
}

#[test]
fn installed_guide_can_replay_its_scenario_without_tools_or_a_profile() {
    let orb = Orb::new();
    let run = |args: &[&str]| {
        let out = plug::shell(&orb)
            .env("PATH", "/no-tools")
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let guide = run(&["plug", "guide"]);
    assert!(guide.contains("orbmux plug new my-board"));
    let scenario = guide
        .split_once("```lua\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    run(&["plug", "new", "my-board"]);
    fs::write(orb.dir.join("work/my-board/question.lua"), scenario).unwrap();
    let result = run(&[
        "plug",
        "playground",
        "my-board",
        "--fixture",
        "my-board/fixture.json",
        "--command",
        "MyBoard",
        "--scenario",
        "my-board/question.lua",
        "--headless",
    ]);
    let report: serde_json::Value = serde_json::from_str(&result).unwrap();
    let steps = report["checkpoints"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[0]["status"], "waiting_for_you");
    assert_eq!(steps[0]["pending"], "question");
    assert_eq!(steps[1]["online"], false);
    assert_eq!(steps[2]["online"], true);
    assert!(!orb.dir.join("state/orbmux/plug").exists());
}

#[test]
fn installed_types_are_identical_to_the_release_and_do_not_load_a_profile() {
    let orb = Orb::new();
    let dir = plug::config(&orb.dir);
    fs::write(dir.join("init.lua"), "error('PRIVATE_MARKER')").unwrap();
    for (name, expected) in [
        ("orb", include_str!("../docs/lua/orb.lua")),
        ("plug", include_str!("../docs/lua/plug.lua")),
    ] {
        let out = plug::shell(&orb)
            .env("PATH", "/no-tools")
            .args(["plug", "types", name])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.stdout, expected.as_bytes());
        assert!(out.stderr.is_empty());
    }
    assert!(!orb.dir.join("state/orbmux/plug").exists());
}

#[test]
fn missing_source_and_invalid_factory_get_distinct_repairs() {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    fs::write(
        dir.join("init.lua"),
        r#"
local plug = require("plug")
plug.setup({{dir="missing", name="mine"}})
plug.dashboard({plugin="mine", view="home"})
"#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Dashboard unavailable");
    let screen = tm.capture(&pane);
    assert!(
        screen.contains("restore the directory") && !screen.contains(":Plug install"),
        "{screen}"
    );
    fs::write(
        dir.join("plugin/mine.lua"),
        "orb.ui.dashboard('home', function() return 1 end)",
    )
    .unwrap();
    fs::write(
        dir.join("init.lua"),
        "require('plug').dashboard({plugin='mine.lua', view='home'})",
    )
    .unwrap();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Dashboard unavailable");
    let screen = tm.capture(&pane);
    assert!(
        screen.contains("Check orb.ui.dashboard")
            && screen.contains(":Plug reload")
            && !screen.contains(":Plug install"),
        "{screen}"
    );
}

#[test]
fn health_reports_conflicts_tools_and_deferred_owners_without_activating_or_granting() {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    fs::create_dir_all(dir.join("later/plugin")).unwrap();
    fs::write(
        dir.join("later/plugin/open.lua"),
        r#"
orb.log.info("DEFERRED_ACTIVATION")
orb.command("Later", function() end)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("init.lua"),
        r#"
require("plug").setup({{dir="later",name="later",cmd="Later"}})
"#,
    )
    .unwrap();
    for file in ["a.lua", "b.lua"] {
        fs::write(
            dir.join("plugin").join(file),
            r#"
orb.command("Shared", function() end, { desc="PRIVATE_DESCRIPTION" })
orb.on("ThreadSelected", function() end)
"#,
        )
        .unwrap();
    }
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "env",
        "PATH=/no-tools",
        env!("CARGO_BIN_EXE_orbmux"),
        "-c",
        orb.config.to_str().unwrap(),
        "dashboard",
    ]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug install");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    let approvals = orb.dir.join("state/orbmux/plug/approvals.json");
    let reviewed = fs::read(&approvals).unwrap();
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Enter open");
    tm.keys(&pane, &["Enter", "i", "PRIVATE_DRAFT", "F5"]);
    tm.shows(&pane, "PRIVATE_DRAFT");
    for command in ["checkhealth", "Plug health"] {
        tm.command(&pane, command);
        tm.shows(&pane, "git unavailable");
        let screen = tm.capture(&pane);
        for expected in [
            "1 on demand",
            "later · local · approved",
            ":Later · later",
            ":Shared · a.lua",
            "event ThreadSelected · a.lua",
            "Shared: a.lua takes priority over b.lua",
            "Rename",
            "lua-language-server unavailable",
            "install Git",
        ] {
            assert!(screen.contains(expected), "missing {expected} in {screen}");
        }
        assert!(
            !screen.contains("PRIVATE_") && !screen.contains("DEFERRED_ACTIVATION"),
            "{screen}"
        );
        assert_eq!(fs::read(&approvals).unwrap(), reviewed);
        tm.keys(&pane, &["q"]);
        tm.shows(&pane, "PRIVATE_DRAFT");
    }
    tm.command(&pane, "Messages");
    tm.shows(&pane, "Messages");
    assert!(!tm.capture(&pane).contains("DEFERRED_ACTIVATION"));
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Later");
    tm.command(&pane, "Messages");
    tm.shows(&pane, "DEFERRED_ACTIVATION");
    assert_eq!(tm.capture(&pane).matches("DEFERRED_ACTIVATION").count(), 1);
}

#[test]
fn profile_checks_never_invoke_path_tools_or_print_private_values() {
    let mut orb = Orb::new();
    let dir = plug::config(&orb.dir);
    let bin = orb.dir.join("bin");
    fs::create_dir(&bin).unwrap();
    let git = bin.join("git");
    fs::write(
        &git,
        "#!/bin/sh\necho ran > \"$HOME/invoked\"\necho PRIVATE_TOOL\n",
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(bin.join("lua-language-server"), "not executable").unwrap();
    let check = || {
        let out = plug::shell(&orb)
            .env("PATH", &bin)
            .args(["plug", "health"])
            .output()
            .unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        assert!(!orb.dir.join("invoked").exists());
        assert!(!text.contains("PRIVATE_"), "{text}");
        assert!(
            text.contains("git available") && text.contains("lua-language-server unavailable"),
            "{text}"
        );
        text
    };
    fs::write(
        dir.join("init.lua"),
        r#"require('plug').setup({
      {'alice/my-board', opts={token='PRIVATE_OPT'}},
      {url='https://user:PRIVATE_URL@example.invalid/x.git'}
    })"#,
    )
    .unwrap();
    assert!(check().contains("my-board · Git · missing"));
    assert!(!orb.dir.join("state/orbmux/plug").exists());
    assert!(!dir.join("plug-lock.json").exists());
    fs::write(dir.join("init.lua"), "error('PRIVATE_CONFIG')").unwrap();
    fs::write(dir.join("plug-lock.json"), r#"{"version":"PRIVATE_LOCK"}"#).unwrap();
    let report = check();
    assert!(
        report.contains("fix init.lua") && report.contains("restore a valid plug-lock.json"),
        "{report}"
    );
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Dashboard unavailable");
    tm.command(&pane, "checkhealth");
    tm.shows(&pane, "fix init.lua");
    assert!(!tm.capture(&pane).contains("PRIVATE_"));
}
