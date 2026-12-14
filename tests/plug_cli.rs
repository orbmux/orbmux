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
fn clean_skips_config() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(config.join("init.lua"), "error('bad config')").unwrap();
    fs::write(config.join("plugin/oops.lua"), "while true do end").unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--clean"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "Clean mode");
    assert!(!tm.capture(&pane).contains("bad config"));
    tm.keys(&pane, &["q"]);
    tm.keys(&pane, &["q"]);
}
