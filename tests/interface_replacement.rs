//! Run the guide with the shipped files, local Plug approvals and private tmux servers.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;
#[allow(dead_code)]
#[path = "common/native.rs"]
mod native;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use native::{Rig, until};
use std::{fs, os::unix::fs::symlink, path::Path};

const GUIDE: &str = "examples/interfaces";

fn install(orb: &Orb) {
    let dir = plug::config(&orb.dir);
    let tm = plug::client(orb, &orb.dir);
    let pane = tm.all_threads(orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help interfaces");
    tm.shows(&pane, "interface-policy");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "plug.connect");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Plug health");
    for owner in ["bundled/dashboard", "bundled/reader", "bundled/composer"] {
        tm.shows(&pane, owner);
    }
    tm.keys(&pane, &["q"]);
    // Both profiles point at the same physical checkouts. Neither has a lock
    // or an approval copied into it.
    for name in ["dashboard.orbmux", "reading.orbmux", "reply.orbmux"] {
        let path = Path::new("examples").join(name);
        assert!(path.is_dir(), "missing plugin {name}");
        symlink(path.canonicalize().unwrap(), dir.join(name)).unwrap();
    }
    let publish = |source: &str| {
        fs::copy(Path::new(GUIDE).join(source), dir.join("init.lua")).unwrap();
        tm.command(&pane, "Plug install");
        tm.shows(&pane, "Confirm");
        tm.keys(&pane, &["y"]);
    };
    publish("dashboard.lua");
    tm.shows(&pane, "j/k move");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "Dashboard · inbox");
    tm.shows(&pane, "Reader · bundled/reader");
    tm.shows(&pane, "Composer · bundled/composer");
    assert!(!tm.capture(&pane).contains("bundled/dashboard"));
    tm.keys(&pane, &["q"]);
    fs::copy(
        Path::new(GUIDE).join("plugin/route.lua"),
        dir.join("plugin/route.lua"),
    )
    .unwrap();
    publish("init.lua");
    tm.shows(&pane, "Preview  laptop/main");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "Reader · reading");
    tm.shows(&pane, "Composer · reply");
    assert!(!tm.capture(&pane).contains("bundled/"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Preview  laptop/main");
}

fn terminal(orb: &Orb) -> Rig {
    let rig = Rig::start(orb);
    for (name, dir) in [
        ("HOME", ""),
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_DATA_HOME", "data"),
    ] {
        rig.terminals.run(&[
            "set-environment",
            "-g",
            name,
            orb.dir.join(dir).to_str().unwrap(),
        ]);
    }
    let editor = orb.dir.join("editor.py");
    fs::write(
        &editor,
        r#"import sys
from pathlib import Path
path = Path(sys.argv[1])
draft = path.read_text().rstrip("\n")
fail = draft.endswith(" edited")
path.write_text(draft + (" rejected" if fail else " edited") + "\n")
sys.exit(1 if fail else 0)
"#,
    )
    .unwrap();
    rig.terminals.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        &format!("python3 '{}'", editor.display()),
    ]);
    rig.server.run(&["set", "-g", "prefix", "C-a"]);
    rig.install();
    rig
}

fn trial(width: &str) {
    let mut laptop = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&laptop, &dev);
    dev.start();
    laptop.start();
    install(&laptop);
    let rig = terminal(&laptop);
    let tm = &rig.terminals;
    let source = rig
        .server
        .run(&["split-window", "-P", "-F", "#{pane_id}", "/bin/sh"]);
    let client = rig.attach("plain");
    client.at(&source);
    let pane = &client.pane;
    tm.run(&["resize-window", "-t", pane, "-x", width]);
    client.keys(&["C-a", "a"]);
    client.shows("Preview  laptop/main");
    client.keys(&["Enter"]);
    client.shows("Live laptop/main");
    tm.command(pane, "Window pin");
    client.shows("book · pinned");
    client.keys(&["C-a", "K", "j"]);
    client.shows("> parked  main  devbox/main");
    client.keys(&["Enter"]);
    client.shows("Live devbox/main");
    assert!(tm.capture(pane).contains("Live laptop/main"));
    client.keys(&["BSpace", "C-a", "J"]);
    client.shows("▶ Pane 2 · book");
    tm.command(pane, "Window unpin");
    client.shows("Live laptop/main");
    client.keys(&["C-a", "a"]);
    client.at(&source);
    dev.run(&["say", "Permission scope"]);
    let before = until(
        || dev.run(&["status"]),
        |s| {
            s["summary"]["pending_request"]["kind"] == "question"
                && s["turns"][0]["reply"] == "First ready"
        },
    );
    client.keys(&["C-a", "a"]);
    client.shows(":Tab resume");
    client.shows("Preview  laptop/main");
    client.keys(&["/devbox/main", "Enter"]);
    client.shows("Preview  devbox/main");
    client.keys(&["Enter"]);
    client.shows("Live devbox/main · readable 0");
    client.shows("Which suite?");
    tm.command(pane, "Plug reader reading");
    client.shows("Allow transcript text");
    client.keys(&["y"]);
    client.shows("Live devbox/main · readable 1");
    tm.command(pane, "Plug unreader reading");
    client.shows("Live devbox/main · readable 0");

    client.keys(&["i"]);
    client.shows("Draft · answer");
    client.text("private-64");
    client.keys(&["C-g"]);
    client.shows("› private-64 edited");
    client.keys(&["C-g"]);
    client.shows("Editor exited with exit status: 1");
    client.shows("› private-64 edited");
    assert!(!tm.capture(pane).contains("rejected"));
    client.keys(&["Escape"]);
    client.shows("i or Enter to answer");
    // A bad reader selection must not retire the approved view or collect the draft.
    let config = plug::config(&laptop.dir).join("init.lua");
    let working = fs::read_to_string(&config).unwrap();
    fs::write(
        &config,
        working.replace("view = \"live\"", "view = \"missing\""),
    )
    .unwrap();
    tm.command(pane, "Plug reload");
    client.shows("missing");
    assert!(!tm.capture(pane).contains("private-64"));
    client.keys(&["q"]);
    client.shows("Live devbox/main · readable 0");
    tm.command(pane, "Plug health");
    client.shows("Reader · reading");
    assert!(!tm.capture(pane).contains("private-64"));
    client.keys(&["q"]);
    fs::write(config, working).unwrap();
    tm.command(pane, "Plug reload");
    client.shows("Reloaded");
    client.shows("Live devbox/main · readable 0");
    client.keys(&["i"]);
    client.shows("› private-64 edited");
    client.keys(&["Escape"]);
    client.shows("i or Enter to answer");
    client.keys(&["C-a", "a"]);
    client.at(&source);
    assert_eq!(dev.run(&["status"])["turns"], before["turns"]);
    assert!(!laptop.run(&["list"]).to_string().contains("private-64"));

    // Close the terminal completely before recovering from disk.
    tm.run(&["kill-pane", "-t", pane]);
    laptop.stop();
    laptop.start();
    let resumed = rig.attach("plain");
    resumed.at(&source);
    let next = &resumed.pane;
    tm.run(&["resize-window", "-t", next, "-x", width]);
    resumed.keys(&["C-a", "a"]);
    tm.shows(next, "Preview  laptop/main");
    tm.keys(next, &["/devbox/main", "Enter"]);
    tm.shows(next, "Preview  devbox/main");
    tm.keys(next, &["Enter"]);
    tm.shows(next, "Which suite?");
    tm.keys(next, &["i"]);
    tm.shows(next, "› private-64 edited");
    tm.keys(next, &["Escape"]);
    tm.shows(next, "i or Enter to answer");
    let request = &before["summary"]["pending_request"];
    dev.run(&["answer", request["turn_id"].as_str().unwrap(), "-4", "unit"]);
    tm.shows(next, "> approval  main  devbox/main");
    tm.command(next, "Drafts");
    tm.shows(next, "private-64 edited");
    tm.keys(next, &["Enter"]);
    tm.shows(next, "Read only");
    tm.keys(next, &["Escape"]);
    tm.shows(next, "D discard");
    tm.keys(next, &["D"]);
    tm.shows(next, "Discard draft?");
    tm.keys(next, &["y"]);
    tm.shows(next, "Draft discarded");
    tm.command(next, "Drafts");
    tm.shows(next, "No private drafts");
    resumed.keys(&["Escape"]);
    resumed.shows("Live devbox/main");
    resumed.keys(&["C-a", "a"]);
    resumed.at(&source);
    let after = dev.run(&["status"]);
    assert_eq!(after["summary"]["pending_request"]["id"], "allow");
    assert!(!after.to_string().contains("private-64"));
    assert_eq!(laptop.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn narrow_profile_replaces_the_roles_and_recovers_the_remote_answer() {
    trial("50");
}

#[test]
fn wide_profile_replaces_the_roles_and_recovers_the_remote_answer() {
    trial("120");
}
