#![allow(dead_code)]
use super::{common::Orb, tmux::Tmux};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn config(home: &Path) -> PathBuf {
    let path = home.join("config/orbmux");
    fs::create_dir_all(path.join("plugin")).unwrap();
    path
}

pub fn client(orb: &Orb, home: &Path) -> Tmux {
    let tm = Tmux(orb.dir.join("plug.sock"));
    tm.run(&[
        "-f",
        "/dev/null",
        "new-session",
        "-d",
        "-x",
        "100",
        "-y",
        "32",
        "-s",
        "plugin",
        "/bin/sh",
    ]);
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
            home.join(dir).to_str().unwrap(),
        ]);
    }
    tm
}

pub fn shell(orb: &Orb) -> Command {
    let mut cmd = orb.command();
    cmd.current_dir(orb.dir.join("work"))
        .env("HOME", &orb.dir)
        .env("XDG_CONFIG_HOME", orb.dir.join("config"))
        .env("XDG_DATA_HOME", orb.dir.join("data"))
        .env("XDG_STATE_HOME", orb.dir.join("state"));
    cmd
}

impl Tmux {
    pub fn capture(&self, pane: &str) -> String {
        self.run(&["capture-pane", "-p", "-t", pane])
    }
    pub fn command(&self, pane: &str, text: &str) {
        self.run(&["send-keys", "-t", pane, "-l", &format!(":{text}")]);
        self.keys(pane, &["Enter"]);
    }
}
