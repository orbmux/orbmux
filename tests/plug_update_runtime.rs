//! A reviewed update can still fail at the size of a particular client.
#[allow(dead_code)]
mod common;
#[allow(dead_code)]
#[path = "common/git.rs"]
mod git;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use git::Repo;
use serde_json::Value;
use std::{fs, process::Command};
use tmux::Tmux;

fn accept(tm: &Tmux, action: &str, commit: &str) {
    let bin = env!("CARGO_BIN_EXE_orbmux");
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        &format!("'{bin}' plug {action}; echo exit=$?; exec cat"),
    ]);
    tm.run(&["resize-window", "-t", &pane, "-x", "180", "-y", "52"]);
    tm.shows(&pane, "Confirm [y/N/d for diff]");
    tm.shows(&pane, commit);
    tm.keys(&pane, &["y", "Enter"]);
    tm.shows(&pane, "exit=0");
}

const PERSONAL: &str = "require('plug').setup({{distribution='alice/ui'}})";
const NEW: &str = r#"
orb.ui.dashboard("dashboard", function()
    return orb.buf.get_or_create("dashboard", {editable=false}), {render=function(c)
        if c.width >= 90 then error("bad canvas") end
        c:text(1, 1, "New dashboard")
        c:buffer(2, 1, c.width, c.height - 1)
    end}
end)
"#;

#[test]
fn failed_first_draw_keeps_the_approved_client_and_unsent_draft() {
    let mut orb = Orb::new();
    orb.start();
    let repo = Repo::new();
    repo.commit(
        "init.lua",
        "require('plug').dashboard({plugin='home.lua',view='dashboard'})",
    );
    let old = repo.commit(
        "plugin/home.lua",
        concat!(
            include_str!("../src/plugins/bundled/dashboard.lua"),
            "\norb.command('Legacy', function() orb.ui.threads({title='Old code',filter=function() return true end}) end)"
        ),
    );
    let config = plug::config(&orb.dir);
    fs::write(config.join("init.lua"), PERSONAL).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let mut cmd = Command::new("git");
    repo.env(&mut cmd);
    for (name, value) in cmd.get_envs() {
        tm.run(&[
            "set-environment",
            "-g",
            name.to_str().unwrap(),
            value.unwrap().to_str().unwrap(),
        ]);
    }
    accept(&tm, "install", &old);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["0"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "private draft", "F5"]);
    tm.shows(&pane, "private draft");
    let other = tm.dashboard(&orb, &[]);
    tm.run(&["resize-window", "-t", &other, "-x", "70"]);
    tm.shows(&other, "[0] default");

    let new = repo.commit("plugin/home.lua", NEW);
    accept(&tm, "update", &new);
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reload failed");
    tm.shows(&pane, ":Plug rollback");
    tm.shows(&pane, "private draft");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, &format!("Active {}", &old[..8]));
    tm.shows(&pane, &format!("disk {}", &new[..8]));
    tm.shows(&pane, ":Plug rollback");
    assert!(!tm.capture(&pane).contains("private draft"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "private draft");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "Host devbox");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
    assert_eq!(
        fs::read_to_string(config.join("init.lua")).unwrap(),
        PERSONAL
    );

    // The disk selection is valid for a second, narrower client. Only that
    // client should adopt it, and only after an explicit reload.
    tm.shows(&other, "[0] default");
    tm.command(&other, "Plug reload");
    tm.shows(&other, "New dashboard");
    tm.shows(&pane, "Host devbox");
    tm.command(&pane, "Legacy");
    tm.shows(&pane, "Old code");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Host devbox");

    // Only the rejected client still needs this tree. Its directory lock
    // must continue to prevent collection, independently of rollback history.
    let old_tree = fs::read_dir(orb.dir.join("data/orbmux/plug"))
        .unwrap()
        .map(|dir| dir.unwrap().path().join(&old))
        .find(|path| path.is_dir())
        .unwrap();
    assert!(matches!(
        fs::File::open(old_tree).unwrap().try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));

    // The old lease never substitutes for permission to invoke old code.
    let path = orb.dir.join("state/orbmux/plug/approvals.json");
    let mut grants: Vec<Value> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    grants.retain(|grant| grant["Distribution"]["commit"] != old);
    assert_eq!(grants.len(), 1);
    fs::write(&path, serde_json::to_vec(&grants).unwrap()).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Dashboard unavailable");
    tm.command(&pane, "Legacy");
    tm.shows(&pane, "Unknown command :Legacy");
    tm.shows(&other, "New dashboard");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}
