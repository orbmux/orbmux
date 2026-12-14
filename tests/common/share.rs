use super::{WAITING, common::Orb, git::Repo, plug};
use std::fs;

use super::remote;

const INSTALL: &str = r#"require("plug").setup({ "alice/waiting.orbmux" })"#;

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
