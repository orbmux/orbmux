//! Exercise Git-owned interfaces on private upload-pack and tmux servers.
#[allow(dead_code)]
mod common;
#[allow(dead_code)]
#[path = "common/git.rs"]
mod git;
#[allow(dead_code)]
#[path = "common/native.rs"]
mod native;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use git::Repo;
use std::fs;

#[test]
fn a_personal_filename_cannot_take_over_a_distributions_attachment() {
    let orb = Orb::new();
    let config = plug::config(&orb.dir);
    let repo = Repo::new();
    repo.commit("init.lua", "require('plug').attach({script='route.lua'})");
    repo.commit(
        "plugin/route.lua",
        "orb.on('OrbAttached',function() return 'resume' end)",
    );
    fs::write(
        config.join("init.lua"),
        "require('plug').setup({{distribution='alice/ui'}})",
    )
    .unwrap();
    fs::write(
        config.join("plugin/route.lua"),
        "error('PERSONAL_EXECUTED')",
    )
    .unwrap();
    let mut command = plug::shell(&orb);
    repo.env(&mut command);
    let output = command.args(["plug", "install"]).output().unwrap();
    let message = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.status.success());
    for label in ["alice/ui", "route.lua", "rename"] {
        assert!(message.contains(label), "{message}");
    }
    assert!(!message.contains("PERSONAL_EXECUTED"));
    assert!(!config.join("plug-lock.json").exists());
    assert!(!orb.dir.join("state/orbmux/plug/approvals.json").exists());
}

const PERSONAL: &str = r#"
local plug = require("plug")
plug.setup({{distribution="alice/ui"}, {distribution="bob/ui"}})
plug.reader({plugin="reading.lua", view="live"})
"#;

const ALICE: &str = r#"
local plug = require("plug")
plug.dashboard({plugin="home.lua", view="home"})
plug.reader(false)
plug.composer({plugin="reply.lua", view="draft"})
"#;

const BOB: &str = r#"
local plug = require("plug")
plug.layout({focus="threads", rows={
  {name="threads", plugin="home.lua", view="home", size=9},
  {name="book", plugin="reading.lua", view="preview"},
}})
plug.style({windows={threads={statusline={{formatter=true}}}}})
plug.attach({script="route.lua"})
plug.connect({script="route.lua", reader="book"})
"#;

const ROUTE: &str = r#"
local calls = 0
orb.on("OrbAttached", function(event)
  calls = calls + 1
  return "resume"
end)
orb.ui.statusline(function(_, width)
  return "visits " .. calls .. " width " .. width
end)
orb.on("ThreadSelected", function(event)
  if event.window == "threads" then
    orb.call("book", "show", event.thread)
  end
end)
"#;

// The same module in every root must stay local. Mutate the returned table
// so executing sibling scripts in a single Lua VM also fails validation.
fn publish(repo: &Repo, author: &str, setup: &str, scripts: &[(&str, &str)]) -> String {
    repo.commit("init.lua", setup);
    repo.commit("lua/label.lua", &format!("return {{author='{author}'}}"));
    for (name, body) in scripts {
        repo.commit(
            &format!("plugin/{name}"),
            &format!(
                r#"
local label = require('label')
assert(label.author == '{author}' and not label.seen)
label.seen = true
{body}
"#
            ),
        );
    }
    repo.git(&["rev-parse", "HEAD"])
}

fn review_client(orb: &Orb, repo: &Repo) -> tmux::Tmux {
    let tm = plug::client(orb, &orb.dir);
    let mut cmd = std::process::Command::new("git");
    repo.env(&mut cmd);
    for (name, value) in cmd.get_envs() {
        tm.run(&[
            "set-environment",
            "-g",
            name.to_str().unwrap(),
            value.unwrap().to_str().unwrap(),
        ]);
    }
    tm
}

fn review(tm: &tmux::Tmux, action: &str) -> String {
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        &format!(
            "'{}' plug {action}; echo exit=$?; exec cat",
            env!("CARGO_BIN_EXE_orbmux")
        ),
    ]);
    tm.run(&["resize-window", "-t", &pane, "-x", "180", "-y", "52"]);
    tm.shows(&pane, "Confirm [y/N/d for diff]");
    pane
}

#[test]
fn a_downloaded_script_cannot_fall_back_to_a_personal_module() {
    let orb = Orb::new();
    let config = plug::config(&orb.dir);
    fs::create_dir(config.join("lua")).unwrap();
    fs::write(config.join("lua/private_helper.lua"), "return true").unwrap();
    let repo = Repo::new();
    repo.commit("init.lua", "require('plug').setup({})");
    repo.commit("plugin/check.lua", "assert(require('private_helper'))");
    let tm = review_client(&orb, &repo);
    let pane = review(&tm, "install-distribution alice/ui");
    tm.shows(&pane, "check.lua");
    tm.keys(&pane, &["y", "Enter"]);
    tm.shows(&pane, "exit=1");
    tm.shows(&pane, "validation");
    assert!(!config.join("init.lua").exists());
    assert!(!config.join("plug-lock.json").exists());
    assert!(!orb.dir.join("state/orbmux/plug/approvals.json").exists());
}

fn install(orb: &Orb) {
    let alice = Repo::new();
    let bob = Repo::new();
    let a = publish(
        &alice,
        "alice",
        ALICE,
        &[
            (
                "home.lua",
                include_str!("../examples/dashboard.orbmux/plugin/dashboard.lua"),
            ),
            (
                "reply.lua",
                include_str!("../examples/reply.orbmux/plugin/reply.lua"),
            ),
        ],
    );
    let b = publish(
        &bob,
        "bob",
        BOB,
        &[
            (
                "reading.lua",
                include_str!("../examples/reading.orbmux/plugin/reading.lua"),
            ),
            ("route.lua", ROUTE),
        ],
    );
    fs::write(
        alice.ssh_command(),
        format!(
            r#"#!/bin/sh
set -eu
for arg; do last="$arg"; done
case "$last" in
  "git-upload-pack '/alice/ui.git'") exec git upload-pack '{}/.git' ;;
  "git-upload-pack '/bob/ui.git'") exec git upload-pack '{}/.git' ;;
  *) exit 1 ;;
esac
"#,
            alice.path().display(),
            bob.path().display()
        ),
    )
    .unwrap();
    let original = Orb::new();
    let config = plug::config(&original.dir);
    fs::write(config.join("init.lua"), PERSONAL).unwrap();
    fs::create_dir_all(config.join("lua")).unwrap();
    fs::write(
        config.join("lua/label.lua"),
        "error('personal module leaked')",
    )
    .unwrap();

    let tm = review_client(&original, &alice);
    let pane = review(&tm, "install");
    let report = tm.capture(&pane).to_ascii_lowercase();
    for token in [
        a.as_str(),
        b.as_str(),
        "home.lua",
        "reply.lua",
        "route.lua",
        "reading.lua",
        "attach",
        "connect",
        "book",
    ] {
        assert!(report.contains(token), "{token} missing in {report}");
    }
    tm.keys(&pane, &["y", "Enter"]);
    tm.shows(&pane, "exit=0");
    assert_eq!(
        fs::read_to_string(config.join("init.lua")).unwrap(),
        PERSONAL
    );

    // Transfer only the profile after both branches have moved. The recipient
    // must review the original commits and grant its own approvals.
    let tips = [
        alice.commit("init.lua", &format!("{ALICE}\n-- next")),
        bob.commit("init.lua", &format!("{BOB}\n-- next")),
    ];
    let recipient = plug::config(&orb.dir);
    fs::create_dir_all(recipient.join("lua")).unwrap();
    for file in ["init.lua", "lua/label.lua", "plug-lock.json"] {
        fs::copy(config.join(file), recipient.join(file)).unwrap();
    }
    let approvals = orb.dir.join("state/orbmux/plug/approvals.json");
    let locked = fs::read(config.join("plug-lock.json")).unwrap();
    let tm = review_client(orb, &alice);
    for action in ["restore", "update", "rollback"] {
        let pane = review(&tm, action);
        if action == "restore" {
            assert!(!approvals.exists());
            let preview = tm.capture(&pane);
            assert!(tips.iter().all(|tip| !preview.contains(tip)));
        }
        let expected = if action == "update" {
            [&tips[0], &tips[1]]
        } else {
            [&a, &b]
        };
        for revision in expected {
            tm.shows(&pane, revision);
        }
        tm.keys(&pane, &["y", "Enter"]);
        tm.shows(&pane, "exit=0");
        let applied = fs::read(recipient.join("plug-lock.json")).unwrap();
        let selected: serde_json::Value = serde_json::from_slice(&applied).unwrap();
        let grants = fs::read_to_string(&approvals).unwrap();
        for (author, revision) in ["alice", "bob"].into_iter().zip(expected) {
            let url = format!("https://github.com/{author}/ui.git");
            assert_eq!(selected["distributions"][url]["commit"], *revision);
            assert!(grants.contains(revision));
        }
        if action != "update" {
            assert_eq!(applied, locked);
        }
        for file in ["init.lua", "lua/label.lua"] {
            assert_eq!(
                fs::read(recipient.join(file)).unwrap(),
                fs::read(config.join(file)).unwrap()
            );
        }
    }
}

fn trial(width: &str) {
    let mut orb = Orb::new();
    install(&orb);
    // Start with no fixture repositories, network access or Git configuration.
    orb.start();
    let rig = native::Rig::start(&orb);
    let tm = &rig.terminals;
    for (name, dir) in [
        ("HOME", ""),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_DATA_HOME", "data"),
    ] {
        tm.run(&[
            "set-environment",
            "-g",
            name,
            orb.dir.join(dir).to_str().unwrap(),
        ]);
    }
    tm.run(&["set-environment", "-g", "GIT_ALLOW_PROTOCOL", ""]);
    let editor = r#"sh -c 'if grep -q edited "$1"; then echo rejected > "$1"; exit 1; fi; printf "%s edited\n" "$(cat "$1")" > "$1"' editor"#;
    tm.run(&["set-environment", "-g", "EDITOR", editor]);
    rig.server.run(&["set", "-g", "prefix", "C-a"]);
    rig.install();
    let source = rig
        .server
        .run(&["split-window", "-P", "-F", "#{pane_id}", "/bin/sh"]);
    let client = rig.attach("plain");
    let pane = &client.pane;
    client.at(&source);
    tm.run(&["resize-window", "-t", pane, "-x", width]);
    client.keys(&["C-a", "a"]);
    client.shows("Preview  devbox/default");
    client.shows("visits 1");
    client.keys(&["Enter"]);
    client.shows("Live devbox/default");
    client.keys(&["i"]);
    client.shows("Draft ·");
    client.text("private-85");
    client.keys(&["C-g"]);
    client.shows("private-85 edited");
    client.keys(&["C-g"]);
    client.shows("Editor exited with exit status: 1");
    client.shows("private-85 edited");
    assert!(!tm.capture(pane).contains("rejected"));
    client.keys(&["Escape"]);
    client.shows("Live devbox/default");
    let wider = (width.parse::<usize>().unwrap() + 1).to_string();
    tm.run(&["resize-window", "-t", pane, "-x", &wider]);
    client.shows(&format!("visits 1 width {wider}"));
    client.keys(&["C-a", "a"]);
    client.at(&source);
    client.keys(&["C-a", "a"]);
    client.shows("Live devbox/default");
    tm.run(&["resize-window", "-t", pane, "-x", width]);
    client.shows(&format!("visits 2 width {width}"));

    let config = plug::config(&orb.dir);
    let init = config.join("init.lua");
    let lock = fs::read(config.join("plug-lock.json")).unwrap();
    fs::write(
        &init,
        format!("{PERSONAL}\nplug.layout({{name='threads',plugin='home.lua',view='home'}})"),
    )
    .unwrap();
    tm.command(pane, "Plug reload");
    // The short notice clips long source paths. Health retains both origins.
    client.shows("unknown window book");
    tm.command(pane, "Plug health");
    native::until(
        || tm.capture(pane).split_whitespace().collect::<String>(),
        |s| s.contains("unknownwindowbook") && s.contains("bob/ui") && s.contains("init.lua"),
    );
    assert!(!tm.capture(pane).contains("private-85"));
    client.keys(&["q"]);
    client.shows("Live devbox/default");
    client.keys(&["i"]);
    client.shows("private-85 edited");
    client.keys(&["Escape"]);
    let clean = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&clean, "[0] default");
    assert!(!tm.capture(&clean).contains("private-85"));
    tm.run(&["kill-pane", "-t", &clean]);
    fs::write(&init, PERSONAL).unwrap();
    tm.command(pane, "Plug reload");
    client.shows("Reloaded");
    client.shows("Live devbox/default");
    client.keys(&["i"]);
    client.shows("private-85 edited");
    client.keys(&["C-a", "a"]);
    client.at(&source);
    let before = orb.run(&["status"]);
    assert!(!orb.run(&["list"]).to_string().contains("private-85"));
    assert!(!before.to_string().contains("private-85"));
    assert_eq!(before["turns"], serde_json::json!([]));

    // Restart both processes so an in-memory draft cannot satisfy the check.
    tm.run(&["kill-pane", "-t", pane]);
    orb.stop();
    orb.start();
    let resumed = rig.attach("plain");
    let next = &resumed.pane;
    resumed.at(&source);
    tm.run(&["resize-window", "-t", next, "-x", width]);
    resumed.keys(&["C-a", "a"]);
    resumed.shows("Preview  devbox/default");
    assert!(!tm.capture(next).contains("private-85"));
    resumed.keys(&["Enter"]);
    resumed.shows("Live devbox/default · readable 0");
    resumed.keys(&["i"]);
    resumed.shows("private-85 edited");
    resumed.keys(&["Escape"]);
    resumed.shows("Live devbox/default");
    tm.command(next, "DraftDiscard");
    resumed.shows("Discard draft?");
    resumed.keys(&["y"]);
    resumed.shows("Draft discarded");
    tm.command(next, "Drafts");
    resumed.shows("No private drafts");
    resumed.keys(&["Escape"]);
    resumed.shows("Live devbox/default");
    resumed.keys(&["C-a", "a"]);
    resumed.at(&source);
    let clean = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&clean, "[0] default");
    tm.command(&clean, "Drafts");
    tm.shows(&clean, "No private drafts");
    assert!(!tm.capture(&clean).contains("private-85"));
    let after = orb.run(&["status"]);
    assert!(!after.to_string().contains("private-85"));
    assert_eq!(after["turns"], serde_json::json!([]));
    assert_eq!(fs::read(config.join("plug-lock.json")).unwrap(), lock);
}

#[test]
fn narrow_composed_interface_retains_draft_and_attachment_count() {
    trial("50");
}

#[test]
fn wide_composed_interface_retains_draft_and_attachment_count() {
    trial("120");
}

#[test]
fn a_reviewed_connection_only_relays_along_the_declared_edge() {
    let mut orb = Orb::new();
    let repo = Repo::new();
    let policy = r#"
local plug = require("plug")
plug.layout({columns={
  {name="source",plugin="source.lua",view="echo"},
  {name="sink",plugin="sink.lua",view="echo"},
}})
plug.connect({script="route.lua",allow={source={"sink"}}})
"#;
    let route = r#"
orb.on("WindowFocused", function(event)
  orb.call(event.window, "forward", event.window)
end)
"#;
    let view = r#"
orb.ui.dashboard("echo", function()
  local buf = orb.buf.get_or_create("echo", {editable=false})
  local status = "waiting"
  orb.export("forward", function(from)
    orb.call(from == "source" and "sink" or "source", "record", from)
  end)
  orb.export("record", function(from) status = "received " .. from end)
  return buf, {regions=function(c) c:text(1,1,status) end}
end)
"#;
    publish(
        &repo,
        "alice",
        policy,
        &[
            ("source.lua", view),
            ("sink.lua", view),
            ("route.lua", route),
        ],
    );
    let tm = review_client(&orb, &repo);
    let pane = review(&tm, "install-distribution alice/ui");
    tm.shows(&pane, "Allow source -> sink");
    tm.keys(&pane, &["y", "Enter"]);
    tm.shows(&pane, "exit=0");
    orb.start();
    let client = tm.dashboard(&orb, &[]);
    tm.shows(&client, "▶ Pane 1 · source");
    tm.command(&client, "Window focus sink");
    tm.shows(&client, "connection not allowed");
    assert!(!tm.capture(&client).contains("received sink"));
    tm.command(&client, "Window focus source");
    tm.shows(&client, "received source");
}
