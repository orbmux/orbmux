use super::{WAITING, common::Orb, git::Repo, plug};
use std::fs;

use super::remote;

const INSTALL: &str = r#"require("plug").setup({ "alice/waiting.orbmux" })"#;

#[test]
fn source_conflict_keeps_the_live_command_and_requires_new_consent() {
    // Both URLs serve the exact same commit. Only the source identity changes.
    let repo = Repo::new();
    let commit = repo.commit("plugin/waiting.lua", WAITING);
    let mut orb = Orb::new();
    let config = plug::config(&orb.dir);
    let dir = config.join("lua/plugins");
    fs::create_dir_all(&dir).unwrap();
    let old = dir.join("first.lua");
    let new = dir.join("second.lua");
    fs::write(&old, "return {'alice/waiting.orbmux'}").unwrap();
    orb.start();
    let tm = remote(&orb, &repo);
    tm.approve("install");
    let lock = config.join("plug-lock.json");
    let approvals = orb.dir.join("state/orbmux/plug/approvals.json");
    let installed = || (fs::read(&lock).unwrap(), fs::read(&approvals).unwrap());
    let before = installed();
    let storage_id = |success| super::run(&orb, &repo, &["storage-id", "waiting.orbmux"], success);
    assert!(storage_id(true).contains("alice/waiting.orbmux"));
    let pane = tm.dashboard(&orb, &[]);
    let waiting = || {
        tm.shows(&pane, "[0] default");
        tm.command(&pane, "Waiting");
        tm.shows(&pane, "Waiting for you · 0");
        tm.keys(&pane, &["q"]);
    };
    waiting();

    fs::write(
        &new,
        "return {{'bob/waiting.orbmux',opts={note='PRIVATE_OPTION'}}}",
    )
    .unwrap();
    for (args, success) in [
        (&["health"][..], true),
        (&["install", "waiting.orbmux"][..], false),
        (&["clean", "waiting.orbmux"][..], false),
    ] {
        let report = super::run(&orb, &repo, args, success);
        for expected in [
            "first.lua",
            "second.lua",
            "alice/waiting.orbmux",
            "bob/waiting.orbmux",
            "--clean",
        ] {
            assert!(report.contains(expected), "{report}");
        }
        assert!(!report.contains("PRIVATE_OPTION"), "{report}");
    }
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "waiting.orbmux");
    assert!(!tm.capture(&pane).contains("PRIVATE_OPTION"));
    tm.keys(&pane, &["Escape"]);
    waiting();
    assert_eq!(installed(), before);

    // A cold client must report the conflict instead of replaying the old setup.
    let cold = tm.dashboard(&orb, &[]);
    tm.shows(&cold, "--clean");
    tm.shows(&cold, "first.lua");
    tm.shows(&cold, "second.lua");
    assert!(!tm.capture(&cold).contains("PRIVATE_OPTION"));
    assert_eq!(installed(), before);

    fs::remove_file(old).unwrap();
    fs::write(&new, "return {{'bob/waiting.orbmux',resolve=true,api=99}}").unwrap();
    let blocked = super::run(&orb, &repo, &["install", "waiting.orbmux"], false);
    for expected in ["waiting.orbmux", "API", "99", "second.lua"] {
        assert!(blocked.contains(expected), "{blocked}");
    }
    assert!(!blocked.contains("pending confirmation"));
    assert_eq!(installed(), before);

    fs::write(new, "return {{'bob/waiting.orbmux',resolve=true,api=1}}").unwrap();
    storage_id(false);
    let review = tm.review("install");
    tm.shows(&review, "Replacement pending");
    tm.shows(&review, "bob/waiting.orbmux");
    tm.shows(&review, &commit);
    tm.answer(&review, "n", false);
    assert_eq!(installed(), before);
    storage_id(false);
    tm.approve("install");
    let entry = &super::lock(&orb)["plugins"]["waiting.orbmux"];
    assert_eq!(entry["commit"], commit);
    assert_eq!(entry["source"], "https://github.com/bob/waiting.orbmux.git");
    assert_ne!(installed().1, before.1);
    assert!(storage_id(true).contains("bob/waiting.orbmux"));
}

#[test]
fn portable_board_help_is_available_before_installation() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "help portable");
    tm.shows(&pane, "lua/plugins/kanban.lua");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "alice/cards.orbmux");
    tm.shows(&pane, "<cmd>Kanban<cr>");
}

#[test]
fn portable_board_installs_and_updates_from_just_the_copied_declaration() {
    let board = Repo::new();
    let cards = Repo::new();
    // Only the two independent upstreams are reachable in this fixture.
    fs::write(
        board.ssh_command(),
        format!(
            r#"#!/bin/sh
set -eu
for arg; do last="$arg"; done
case "$last" in
    "git-upload-pack '/alice/kanban.orbmux.git'") exec git upload-pack "$(dirname "$0")" ;;
    "git-upload-pack '/alice/cards.orbmux.git'") exec git upload-pack '{}' ;;
    *) exit 1 ;;
esac
"#,
            cards.path().join(".git").display()
        ),
    )
    .unwrap();
    let library = cards.commit("lua/cards.lua", "return {}");
    // Give the example board a configurable heading from the library.
    let script = include_str!("../../examples/kanban.orbmux/plugin/kanban.lua")
        .replace("\"Kanban  \" .. total", "cards.title .. '  ' .. total");
    board.commit(
        "plugin/kanban.lua",
        &format!("local cards = require('cards')\n{script}"),
    );
    let setup = r#"
        local cards = require("cards")
        return { setup = function(opts)
            assert(cards.title == nil)
            cards.title = opts.title .. " v1"
        end }
    "#;
    let first = board.commit("lua/kanban.lua", setup);
    let mut orb = Orb::new();
    let config = orb.dir.join("config/orbmux");
    let root = config.join("init.lua");
    let file = config.join("lua/plugins/kanban.lua");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let original = fs::read("examples/portable/lua/plugins/kanban.lua").unwrap();
    fs::write(&file, &original).unwrap();
    let preview = super::run(&orb, &board, &["install"], false);
    for expected in [
        "alice/kanban.orbmux",
        "alice/cards.orbmux",
        &first,
        &library,
    ] {
        assert!(preview.contains(expected), "{preview}");
    }
    assert!(!root.exists() && !config.join("plug-lock.json").exists());
    orb.start();
    let tm = remote(&orb, &board);
    let review = tm.review("install");
    fs::write(&root, "require('plug').setup('plugins')").unwrap();
    assert!(tm.answer(&review, "y", false).contains("stale"));
    assert!(!config.join("plug-lock.json").exists());
    fs::remove_file(&root).unwrap();

    let review = tm.review("install");
    fs::write(&root, "error('PRIVATE_ROOT_MARKER')").unwrap();
    let response = tm.answer(&review, "y", false);
    let history = fs::read_to_string(orb.dir.join("state/orbmux/plug/history.log")).unwrap();
    for text in [response, history] {
        assert!(
            text.contains("stale") && text.contains("init.lua:1"),
            "{text}"
        );
        assert!(!text.contains("PRIVATE_ROOT_MARKER"), "{text}");
    }
    assert!(!config.join("plug-lock.json").exists());
    fs::remove_file(&root).unwrap();

    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug install");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Plug");
    tm.shows(&pane, "On demand  kanban");
    tm.keys(&pane, &["q", "C-b", "K"]);
    tm.shows_row(&pane, "My board v1 1");
    tm.keys(&pane, &["q"]);
    fs::write(&file, "error('PRIVATE_MARKER')").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "lua/plugins/kanban.lua");
    assert!(!tm.capture(&pane).contains("PRIVATE_MARKER"));
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Kanban");
    tm.shows_row(&pane, "My board v1 1");
    tm.keys(&pane, &["q"]);
    fs::write(&file, &original).unwrap();
    let second = board.commit("lua/kanban.lua", &setup.replace("v1", "v2"));
    tm.command(&pane, "Plug update kanban");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Kanban");
    tm.shows_row(&pane, "My board v2 1");
    let lock = super::lock(&orb);
    assert_eq!(lock["plugins"]["kanban"]["commit"], second);
    assert_eq!(lock["plugins"]["cards.orbmux"]["commit"], library);
    assert_eq!(fs::read(file).unwrap(), original);
    assert!(!root.exists());
}

#[test]
fn share_unchanged_waiting() {
    let repo = Repo::new();
    let mut alice = Orb::new();
    alice.start();
    let config = plug::config(&alice.dir);
    fs::write(config.join("plugin/waiting.lua"), WAITING).unwrap();
    let tm = plug::client(&alice, &alice.dir);
    let pane = tm.dashboard(&alice, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Waiting for you · 0");
    tm.keys(&pane, &["q"]);
    let rel = "plugin/waiting.lua";
    fs::create_dir_all(repo.path().join("plugin")).unwrap();
    fs::rename(config.join(rel), repo.path().join(rel)).unwrap();
    fs::write(
        config.join("init.lua"),
        format!(
            r#"require("plug").setup({{{{dir="{}"}}}})"#,
            repo.path().display()
        ),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, repo.path().to_str().unwrap());
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    fs::write(
        repo.path().join(rel),
        WAITING.replace("Waiting for you", "Local preview"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Local preview · 0");
    let id = repo.commit(rel, WAITING);
    assert_eq!(
        repo.git(&["show", "HEAD:plugin/waiting.lua"]),
        WAITING.trim()
    );

    let mut bob = Orb::new();
    bob.start();
    let config = plug::config(&bob.dir);
    let tm = remote(&bob, &repo);
    let pane = tm.dashboard(&bob, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "a draft: unsent", "F5"]);
    tm.shows(&pane, "a draft: unsent");
    fs::write(config.join("init.lua"), INSTALL).unwrap();
    tm.command(&pane, "Plug install");
    tm.shows(&pane, "alice/waiting.orbmux");
    tm.shows(&pane, &id);
    tm.shows(&pane, "panes");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["d"]);
    tm.shows(&pane, "orb.command");
    tm.keys(&pane, &["d", "y"]);
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Waiting for you · 0");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "a draft: unsent");
    assert_eq!(bob.run(&["status"])["turns"], serde_json::json!([]));
    assert_eq!(tm.run(&["show", "-gv", "prefix"]), "C-b");
}

#[test]
fn documented_install_and_opts() {
    let guide = fs::read_to_string("docs/plugins.md").unwrap();
    let snippet = guide.lines().find(|line| *line == INSTALL).unwrap();
    let repo = Repo::new();
    repo.commit("plugin/waiting.lua", WAITING);
    repo.commit(
        "lua/waiting/init.lua",
        r#"
        local called=false
        return { setup=function(opts)
            assert(not called)
            called=true
            orb.command("Configured",function()
                orb.ui.threads({title=opts.title,filter=function()return true end})
            end)
        end }
    "#,
    );
    let mut orb = Orb::new();
    orb.start();
    let init = plug::config(&orb.dir).join("init.lua");
    fs::write(&init, snippet).unwrap();
    let tm = remote(&orb, &repo);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug install");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Waiting for you · 0");
    tm.keys(&pane, &["q"]);
    fs::write(
        &init,
        r#"require("plug").setup({{"alice/waiting.orbmux",opts={title="With options"}}})"#,
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Configured");
    tm.shows(&pane, "With options · 1");
}

#[test]
fn restore_approved_lock_in_running_client() {
    let repo = Repo::new();
    repo.commit("plugin/waiting.lua", WAITING);
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(config.join("init.lua"), INSTALL).unwrap();
    let tm = remote(&orb, &repo);
    tm.approve("install");
    let path = config.join("plug-lock.json");
    let before = fs::read(&path).unwrap();
    repo.commit(
        "plugin/waiting.lua",
        &WAITING.replace("Waiting for you", "Updated"),
    );
    tm.approve("update");
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Updated · 0");
    tm.keys(&pane, &["q"]);
    fs::write(path, before).unwrap();
    tm.shows(&pane, "New plugin lock available");
    tm.command(&pane, "Plug restore");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Waiting");
    tm.shows(&pane, "Waiting for you · 0");
}

#[test]
fn manager_hotkeys_keep_selection() {
    let repo = Repo::new();
    repo.commit("plugin/waiting.lua", WAITING);
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({"alice/one","alice/waiting.orbmux"})"#,
    )
    .unwrap();
    let tm = remote(&orb, &repo);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug");
    tm.shows(&pane, "waiting.orbmux");
    tm.keys(&pane, &["j", "d"]);
    tm.shows(&pane, "orb.command");
    tm.keys(&pane, &["BSpace", "i"]);
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Loaded  waiting.orbmux");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Source  https://github.com/alice/waiting.orbmux.git");
    assert!(tm.capture(&pane).contains("Missing  one"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
}
