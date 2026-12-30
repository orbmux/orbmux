//! Exercise the generated instructions outside the source tree.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn cli(home: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_orbmux"));
    cmd.env_clear()
        .env("HOME", home)
        .env("PATH", home.join("bin"))
        .current_dir(home);
    cmd
}

fn success(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[derive(Debug, PartialEq)]
enum Entry {
    Directory,
    File(Vec<u8>),
    Link(PathBuf),
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Entry> {
    let mut tree = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let data = if path.is_symlink() {
            Entry::Link(fs::read_link(&path).unwrap())
        } else if path.is_dir() {
            tree.extend(snapshot(&path));
            Entry::Directory
        } else {
            Entry::File(fs::read(&path).unwrap())
        };
        tree.insert(path, data);
    }
    tree
}

#[test]
fn generated_readme_runs_with_only_orbmux_on_path() {
    let orb = Orb::new();
    let home = orb.dir.join("empty profile");
    fs::create_dir(&home).unwrap();
    let bin = orb.dir.join("bin");
    fs::create_dir(&bin).unwrap();
    symlink(env!("CARGO_BIN_EXE_orbmux"), bin.join("orbmux")).unwrap();

    let help = success(cli(&home).args(["plug", "new", "--help"]).output().unwrap());
    assert!(
        help.contains("orbmux plug new my-board") && help.contains(":MyBoard"),
        "{help}"
    );
    success(
        cli(&home)
            .args(["plug", "new", "my-board"])
            .output()
            .unwrap(),
    );
    let project = home.join("my-board");
    for file in [
        "plugin/my_board.lua",
        "lua/my_board/init.lua",
        "fixture.json",
        "setup.lua",
        "README.md",
    ] {
        assert!(project.join(file).is_file(), "missing {file}");
    }
    let before = snapshot(&home);
    assert!(before.keys().all(|path| path.starts_with(&project)));
    assert!(!project.join(".git").exists());

    let readme = fs::read_to_string(project.join("README.md")).unwrap();
    let command = |action: &str| {
        let expected = format!("orbmux plug {action} . --fixture fixture.json --command MyBoard");
        readme
            .lines()
            .find(|line| *line == expected)
            .unwrap_or_else(|| panic!("missing {expected} in {readme}"))
    };
    let report = success(
        Command::new("/bin/sh")
            .env_clear()
            .env("HOME", &home)
            .env("PATH", &bin)
            .current_dir(&project)
            .args(["-c", command("test")])
            .output()
            .unwrap(),
    );
    let report: serde_json::Value = serde_json::from_str(&report).unwrap();
    assert_eq!(report["name"], "board");
    let rows = &report["regions"]["drawings"];
    assert_eq!(rows[0]["text"], "MyBoard");
    assert_eq!(rows[1]["text"], "> Review changes");

    let tm = plug::client(&orb, &home);
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "-c",
        project.to_str().unwrap(),
        "/usr/bin/env",
        &format!("PATH={}", bin.display()),
        "/bin/sh",
        "-c",
        &format!("{}; echo exit=$?; exec /bin/cat", command("playground")),
    ]);
    tm.shows(&pane, "Playground");
    tm.shows(&pane, "MyBoard");
    tm.shows(&pane, "> Review changes");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Run tests");
    tm.command(&pane, "help authoring");
    tm.shows(&pane, "orbmux plug new my-board");
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "help orb.view.define");
    tm.shows(&pane, "Register the factory");
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "checkhealth");
    tm.shows(&pane, ":MyBoard · my-board");
    tm.shows(&pane, "view board · my-board");
    tm.shows(&pane, "git unavailable");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "> Run tests");
    tm.command(&pane, "Inspect");
    tm.shows(&pane, "Next thread");
    tm.keys(&pane, &["Escape"]);
    tm.keys(&pane, &["k"]);
    tm.shows(&pane, "> Review changes");
    tm.keys(&pane, &["C-c"]);
    tm.shows(&pane, "exit=0");
    assert_eq!(snapshot(&home), before);
}

#[test]
fn setup_loads_after_approval_and_reloads_the_edited_module() {
    let mut orb = Orb::new();
    // The setup snippet must treat quotes and template markers as path data.
    let work = orb.dir.join(r#"local plugins "Jim's" \ {{name}}"#);
    fs::create_dir(&work).unwrap();
    let project = work.join("my-board");
    success(
        cli(&orb.dir)
            .args(["plug", "new"])
            .arg(&project)
            .output()
            .unwrap(),
    );
    let config = plug::config(&orb.dir);
    fs::copy(project.join("setup.lua"), config.join("init.lua")).unwrap();
    orb.start();
    orb.run(&[
        "park",
        "private draft",
        "--session",
        "devbox/default",
        "--name",
        "Live thread",
    ]);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Live thread");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "MyBoard");
    tm.shows(&pane, "MyBoard");
    tm.shows(&pane, "> Live thread");
    let module = project.join("lua/my_board/init.lua");
    let edited = fs::read_to_string(&module)
        .unwrap()
        .replace("MyBoard", "Edited heading");
    fs::write(module, edited).unwrap();
    tm.shows(&pane, "Reloaded · my-board");
    tm.shows(&pane, "Edited heading");
    tm.shows(&pane, "> Live thread");
}

#[test]
fn invalid_names_and_occupied_paths_leave_project_and_profile_untouched() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let config = home.join(".config/orbmux");
    let state = home.join(".local/state/orbmux/plug");
    fs::create_dir_all(&config).unwrap();
    fs::create_dir_all(&state).unwrap();
    fs::write(config.join("init.lua"), "error('profile loaded')").unwrap();
    fs::write(state.join("approvals.json"), "sentinel").unwrap();
    fs::create_dir(home.join("bin")).unwrap();
    let git = home.join("bin/git");
    fs::write(
        &git,
        "#!/bin/sh\necho called > \"$HOME/git-called\"\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(home.join("file"), "keep").unwrap();
    fs::create_dir(home.join("empty")).unwrap();
    fs::create_dir(home.join("occupied")).unwrap();
    fs::write(home.join("occupied/keep"), "original").unwrap();
    symlink("occupied", home.join("link")).unwrap();
    symlink("missing", home.join("dangling")).unwrap();
    let before = snapshot(home);
    for (name, reason) in [
        ("file", "already exists"),
        ("empty", "already exists"),
        ("occupied", "already exists"),
        ("link", "already exists"),
        ("dangling", "already exists"),
        ("bad name", "invalid plugin name"),
        ("bad.lua", "invalid plugin name"),
        ("bad\nname", "invalid plugin name"),
        ("bad--name", "invalid plugin name"),
        ("3bad", "invalid plugin name"),
    ] {
        let output = cli(home).args(["plug", "new", name]).output().unwrap();
        assert!(!output.status.success(), "{name:?}: {output:?}");
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains(reason), "{name:?}: {error}");
        assert_eq!(snapshot(home), before, "{name:?}");
    }
    success(
        cli(home)
            .args(["plug", "new", "another-board"])
            .output()
            .unwrap(),
    );
    let project = home.join("another-board");
    let mut after = snapshot(home);
    after.retain(|path, _| !path.starts_with(&project));
    assert_eq!(after, before);
    assert!(project.join("plugin/another_board.lua").is_file());
}
