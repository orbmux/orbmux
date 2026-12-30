#[allow(dead_code)]
mod common;
#[path = "common/git.rs"]
mod git;
#[allow(dead_code)]
#[path = "common/native.rs"]
mod native;
#[path = "common/plug.rs"]
mod plug;
#[path = "common/share.rs"]
mod share;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;
#[path = "plug_sharing/trial.rs"]
mod trial;
#[path = "common/trial_terminal.rs"]
mod trial_terminal;

use common::Orb;
use git::Repo;
use serde_json::json;
use std::fs;

const WAITING: &str = include_str!("../examples/waiting.orbmux/plugin/waiting.lua");

fn setup(orb: &Orb, list: &str) {
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        format!("require('plug').setup({{ {list} }})"),
    )
    .unwrap();
}

fn run(orb: &Orb, repo: &Repo, args: &[&str], success: bool) -> String {
    let mut command = plug::shell(orb);
    repo.env(&mut command);
    let output = command.arg("plug").args(args).output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.status.success(), success, "plug {args:?}: {text}");
    text
}

#[test]
fn preview_does_not_run_code() {
    let repo = Repo::new();
    repo.commit("plugin/waiting.lua", WAITING);
    let id = repo.commit(
        "plugin/broken.lua",
        "error('ran downloaded code') -- \x1b[2J",
    );
    let orb = Orb::new();
    setup(
        &orb,
        "{'alice/waiting.orbmux', dependencies = {'alice/library'}}",
    );
    let check = run(&orb, &repo, &["check", "waiting.orbmux"], true);
    for expected in [
        "https://github.com/alice/waiting.orbmux.git",
        "library",
        &id,
    ] {
        assert!(check.contains(expected), "{check}");
    }
    let install = run(&orb, &repo, &["install"], false);
    assert!(
        install.contains("confirm") && install.contains(&id),
        "{install}"
    );
    assert!(!install.contains('\x1b'));
    for path in [
        "config/orbmux/plug-lock.json",
        "state/orbmux/plug",
        "data/orbmux/plug",
    ] {
        assert!(!orb.dir.join(path).exists(), "unexpected {path}");
    }
}

#[test]
fn replacement_requires_review() {
    let repo = Repo::new();
    let old = repo.commit("plugin/waiting.lua", WAITING);
    repo.git(&["tag", "stable"]);
    let next = repo.commit("plugin/waiting.lua", "-- next");
    repo.git(&["tag", "--force", "stable"]);
    let orb = Orb::new();
    let lock = plug::config(&orb.dir).join("plug-lock.json");
    let original = json!({"version":1,"plugins":{"waiting.orbmux":{
        "source":repo.source(),"requested":"tag:stable","commit":old,
    }}})
    .to_string();
    fs::write(&lock, &original).unwrap();
    setup(&orb, &format!("{{url='{}', tag='stable'}}", repo.source()));
    let check = run(&orb, &repo, &["check"], true);
    assert!(
        check.contains("moved") && check.contains(&old) && check.contains(&next),
        "{check}"
    );

    for (spec, candidate) in [
        (
            "{url='ssh://git@fixture/bob/waiting.orbmux'}".to_owned(),
            next.as_str(),
        ),
        (
            format!("{{url='{}', commit='{next}'}}", repo.source()),
            next.as_str(),
        ),
        (
            format!("{{dir='{}', name='waiting.orbmux'}}", repo.path().display()),
            repo.path().to_str().unwrap(),
        ),
    ] {
        setup(&orb, &spec);
        let preview = run(&orb, &repo, &["install"], false);
        assert!(
            preview.contains("Replacement pending")
                && preview.contains(&old)
                && preview.contains(candidate),
            "{preview}"
        );
        assert_eq!(fs::read_to_string(&lock).unwrap(), original);
    }
}

#[test]
fn preview_rejects_non_files_and_unsafe_sources() {
    let repo = Repo::new();
    let orb = Orb::new();
    setup(&orb, "'alice/waiting.orbmux'");
    repo.commit("plugin/waiting.lua", WAITING);
    std::os::unix::fs::symlink("/tmp", repo.path().join("lua")).unwrap();
    repo.git(&["add", "lua"]);
    repo.git(&["commit", "-qm", "unsafe tree"]);
    let error = run(&orb, &repo, &["check"], false);
    assert!(error.contains("symlink"), "{error}");
    for url in [
        "file:///etc",
        "ext::false",
        "https://user:SECRET@fixture/evil.git",
    ] {
        setup(&orb, &format!("{{url='{url}'}}"));
        let error = run(&orb, &repo, &["check"], false);
        assert!(!error.contains("SECRET"), "{error}");
    }
}

fn remote(orb: &Orb, repo: &Repo) -> tmux::Tmux {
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

impl tmux::Tmux {
    fn review(&self, args: &str) -> String {
        let bin = env!("CARGO_BIN_EXE_orbmux");
        let pane = self.run(&[
            "new-window",
            "-P",
            "-F",
            "#{pane_id}",
            &format!("'{bin}' plug {args}; echo exit=$?; exec cat"),
        ]);
        self.shows(&pane, "Confirm");
        pane
    }

    fn answer(&self, pane: &str, answer: &str, success: bool) -> String {
        self.keys(pane, &[answer, "Enter"]);
        self.shows(pane, if success { "exit=0" } else { "exit=1" });
        // A path in the CLI error can push a word across a soft wrap.
        self.run(&["capture-pane", "-p", "-J", "-t", pane])
    }

    fn approve(&self, args: &str) {
        self.answer(&self.review(args), "y", true);
    }
}

fn lockfile(orb: &Orb) -> std::path::PathBuf {
    plug::config(&orb.dir).join("plug-lock.json")
}

fn lock(orb: &Orb) -> serde_json::Value {
    serde_json::from_slice(&fs::read(lockfile(orb)).unwrap()).unwrap()
}

#[test]
fn generated_board_installs_in_a_second_profile_at_the_reviewed_commit() {
    let author = Orb::new();
    let project = author.dir.join("work/my-board");
    let out = plug::shell(&author)
        .args(["plug", "new", "my-board"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let repo = Repo::new();
    for file in ["plugin/my_board.lua", "lua/my_board/init.lua"] {
        repo.commit(file, &fs::read_to_string(project.join(file)).unwrap());
    }
    let commit = repo.git(&["rev-parse", "HEAD"]);
    repo.commit("plugin/my_board.lua", "error('newer revision')");
    let mut tester = Orb::new();
    setup(&tester, &format!("{{'alice/my-board', commit='{commit}'}}"));
    let tm = remote(&tester, &repo);
    let approvals = tester.dir.join("state/orbmux/plug/approvals.json");
    let pane = tm.review("install");
    tm.shows(&pane, &commit);
    assert!(!approvals.exists());
    tm.answer(&pane, "y", true);
    assert_eq!(lock(&tester)["plugins"]["my-board"]["commit"], commit);
    assert!(approvals.is_file());
    assert!(!author.dir.join("state/orbmux/plug/approvals.json").exists());
    tester.start();
    let pane = tm.dashboard(&tester, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "MyBoard");
    tm.shows(&pane, "MyBoard");
    tm.command(&pane, "checkhealth");
    tm.shows(&pane, "my-board · Git · approved");
    tm.shows(&pane, ":MyBoard · my-board");
}

#[test]
fn reviewed_commit_wins() {
    let repo = Repo::new();
    let first = repo.commit("plugin/waiting.lua", WAITING);
    let orb = Orb::new();
    setup(&orb, "'alice/waiting.orbmux'");
    let tm = remote(&orb, &repo);
    let pane = tm.review("install");
    tm.shows(&pane, &first);
    repo.commit("plugin/waiting.lua", "error('moved branch executed')");
    tm.answer(&pane, "y", true);
    let entry = &lock(&orb)["plugins"]["waiting.orbmux"];
    assert_eq!(
        entry,
        &json!({"source":"https://github.com/alice/waiting.orbmux.git","requested":"HEAD","commit":first})
    );
    assert!(run(&orb, &repo, &["install"], true).contains("Unchanged"));
    assert!(
        !fs::read_to_string(lockfile(&orb))
            .unwrap()
            .contains("/tmp/")
    );

    setup(
        &orb,
        &format!("{{dir='{}',name='waiting.orbmux'}}", repo.path().display()),
    );
    let pane = tm.review("install");
    tm.answer(&pane, "n", false);
    assert_eq!(lock(&orb)["plugins"]["waiting.orbmux"], *entry);
    fs::write(repo.path().join("plugin/waiting.lua"), WAITING).unwrap();
    tm.approve("install");
    assert_eq!(lock(&orb)["plugins"], json!({}));
}

#[test]
fn edited_import_aborts() {
    let repo = Repo::new();
    repo.commit("plugin/waiting.lua", WAITING);
    let orb = Orb::new();
    let config = plug::config(&orb.dir);
    let dir = config.join("lua/plugins");
    fs::create_dir_all(&dir).unwrap();
    fs::write(config.join("init.lua"), "require('plug').setup('plugins')").unwrap();
    fs::write(dir.join("init.lua"), "return {'alice/waiting.orbmux'}").unwrap();
    let tm = remote(&orb, &repo);
    for file in ["init.lua", "extra.lua"] {
        let pane = tm.review("install");
        fs::write(
            dir.join(file),
            if file == "init.lua" {
                "return {'alice/waiting.orbmux'} -- edit"
            } else {
                "return {}"
            },
        )
        .unwrap();
        let error = tm.answer(&pane, "y", false);
        assert!(error.contains("stale"), "{error}");
        assert!(!lockfile(&orb).exists());
        assert!(!orb.dir.join("state/orbmux/plug/approvals.json").exists());
    }
}

#[test]
fn bad_dependency_preserves_lock() {
    let repo = Repo::new();
    let good = repo.commit("plugin/waiting.lua", WAITING);
    let orb = Orb::new();
    setup(&orb, "'alice/waiting.orbmux'");
    let tm = remote(&orb, &repo);
    tm.approve("install");
    let before = fs::read(lockfile(&orb)).unwrap();
    repo.commit("plugin/waiting.lua", "error('bad dependency')");
    setup(
        &orb,
        &format!(
            "'alice/waiting.orbmux', {{'alice/other',commit='{good}'}}, {{'alice/parent',dependencies={{'alice/library'}}}}"
        ),
    );
    let error = tm.answer(&tm.review("install"), "y", false);
    assert!(error.contains("bad dependency"), "{error}");
    assert_eq!(fs::read(lockfile(&orb)).unwrap(), before);
    tm.approve("install other");
    assert_eq!(lock(&orb)["plugins"]["other"]["commit"], good);
    assert!(lock(&orb)["plugins"].get("library").is_none());

    repo.commit("lua/optional.lua", "this is invalid Lua");
    setup(&orb, "{'alice/optional', cmd='Optional'}");
    let error = tm.answer(&tm.review("install"), "y", false);
    assert!(error.contains("optional.lua"), "{error}");
}

#[test]
fn restore_on_second_machine() {
    let repo = Repo::new();
    let first = repo.commit("plugin/waiting.lua", WAITING);
    let alice = Orb::new();
    setup(&alice, "'alice/waiting.orbmux'");
    remote(&alice, &repo).approve("install");
    let mut bob = Orb::new();
    let config = plug::config(&bob.dir);
    for file in ["init.lua", "plug-lock.json"] {
        fs::copy(plug::config(&alice.dir).join(file), config.join(file)).unwrap();
    }
    let next = repo.commit("plugin/waiting.lua", "error('moved branch executed')");
    let preview = run(&bob, &repo, &["restore"], false);
    assert!(
        preview.contains(&first) && !preview.contains(&next),
        "{preview}"
    );
    let tm = remote(&bob, &repo);
    bob.start();
    let unavailable = tm.dashboard(&bob, &[]);
    tm.shows(&unavailable, "[0] default");
    tm.command(&unavailable, "Waiting");
    tm.shows(&unavailable, "Unknown command :Waiting");
    tm.keys(&unavailable, &["q"]);
    tm.approve("restore");
    tm.run(&["set-environment", "-g", "GIT_SSH_COMMAND", "/bin/false"]);
    let offline = tm.dashboard(&bob, &[]);
    tm.shows(&offline, "[0] default");
    tm.command(&offline, "Waiting");
    tm.shows(&offline, "Waiting for you · 0");
    tm.keys(&offline, &["q", "q"]);
    assert_eq!(lock(&alice), lock(&bob));
    assert!(run(&bob, &repo, &["restore"], true).contains("Unchanged"));

    setup(&bob, "'bob/waiting.orbmux'");
    let error = run(&bob, &repo, &["restore"], false);
    assert!(error.contains("mismatch"), "{error}");
    setup(&bob, "'alice/waiting.orbmux'");
    let missing = "a".repeat(40);
    let mut broken = lock(&bob);
    broken["plugins"]["waiting.orbmux"]["commit"] = json!(missing);
    fs::write(lockfile(&bob), broken.to_string()).unwrap();
    let error = run(&bob, &repo, &["restore"], false);
    assert!(
        error.contains(&missing) && !error.contains(&next),
        "{error}"
    );
    assert_eq!(lock(&bob), broken);
    setup(&bob, "'alice/other'");
    let error = run(&bob, &repo, &["restore"], false);
    assert!(error.contains("missing"), "{error}");
}

#[test]
fn only_tracking_plugins_advance() {
    let repo = Repo::new();
    let first = repo.commit("plugin/waiting.lua", WAITING);
    repo.git(&["tag", "stable"]);
    let orb = Orb::new();
    let list = format!(
        "'alice/head',{{'alice/tracking',branch='main'}},{{'alice/tagged',tag='stable'}},{{'alice/fixed',commit='{first}'}},{{'alice/pinned',pin=true}},{{'alice/disabled',enabled=true}}"
    );
    setup(&orb, &list);
    let tm = remote(&orb, &repo);
    tm.approve("install");
    let next = repo.commit("plugin/waiting.lua", "-- next");
    repo.git(&["tag", "-f", "stable"]);
    setup(
        &orb,
        &format!(
            "{}, 'alice/missing'",
            list.replace("enabled=true", "enabled=false")
        ),
    );
    tm.approve("update");
    let entries = &lock(&orb)["plugins"];
    for name in ["head", "tracking"] {
        assert_eq!(entries[name]["commit"], next);
    }
    for name in ["tagged", "fixed", "pinned", "disabled"] {
        assert_eq!(entries[name]["commit"], first);
    }
    assert!(entries.get("missing").is_none());
    let check = run(&orb, &repo, &["check", "tagged"], true);
    assert!(
        check.contains("moved") && check.contains(&first) && check.contains(&next),
        "{check}"
    );
}

#[test]
fn recover_failed_update() {
    let repo = Repo::new();
    let first = repo.commit("plugin/waiting.lua", WAITING);
    let mut orb = Orb::new();
    setup(&orb, "{'alice/waiting.orbmux',cmd='Waiting'}");
    let tm = remote(&orb, &repo);
    tm.approve("install");
    let broken = repo.commit("plugin/waiting.lua", "error('activation failed')");
    tm.approve("update");
    assert_eq!(lock(&orb)["plugins"]["waiting.orbmux"]["commit"], broken);
    let latest = repo.commit("plugin/waiting.lua", "error('not a rollback')");
    orb.start();
    let reader = tm.dashboard(&orb, &[]);
    tm.shows(&reader, "[0] default");
    tm.command(&reader, "Waiting");
    tm.shows(&reader, "failed");
    tm.command(&reader, "Waiting");
    tm.shows(&reader, "Unknown command :Waiting");
    let log = run(&orb, &repo, &["log"], true);
    assert!(
        log.contains(&broken) && log.contains("rollback") && log.contains("activation failed"),
        "{log}"
    );
    let pane = tm.review("rollback");
    let text = tm.capture(&pane);
    assert!(text.contains(&first) && !text.contains(&latest), "{text}");
    tm.answer(&pane, "y", true);
    assert_eq!(lock(&orb)["plugins"]["waiting.orbmux"]["commit"], first);
    tm.command(&reader, "Plug reload");
    tm.shows(&reader, "Reloaded");
    tm.command(&reader, "Waiting");
    tm.shows(&reader, "Waiting for you · 0");
}

#[test]
fn two_writers_one_winner() {
    let repo = Repo::new();
    let first = repo.commit("plugin/waiting.lua", WAITING);
    let orb = Orb::new();
    setup(&orb, "'alice/waiting.orbmux'");
    let tm = remote(&orb, &repo);
    let a = tm.review("install");
    let b = tm.review("install");
    tm.keys(&a, &["y", "Enter"]);
    tm.keys(&b, &["y", "Enter"]);
    tm.shows(&a, "exit=");
    tm.shows(&b, "exit=");
    let frames = [tm.capture(&a), tm.capture(&b)];
    assert_eq!(
        frames.iter().filter(|s| s.contains("exit=0")).count(),
        1,
        "{frames:?}"
    );
    assert_eq!(
        frames.iter().filter(|s| s.contains("stale")).count(),
        1,
        "{frames:?}"
    );
    assert_eq!(lock(&orb)["plugins"]["waiting.orbmux"]["commit"], first);
}

#[test]
fn sync_combines_removals() {
    let repo = Repo::new();
    repo.commit("plugin/waiting.lua", WAITING);
    let orb = Orb::new();
    setup(&orb, "'alice/retired', 'alice/keep'");
    let tm = remote(&orb, &repo);
    tm.approve("install");
    let before = fs::read(lockfile(&orb)).unwrap();
    let latest = repo.commit("plugin/waiting.lua", "-- next");
    setup(&orb, "'alice/new', 'alice/keep'");
    let pane = tm.review("sync");
    let frame = tm.capture(&pane);
    assert!(
        frame.contains("Removals")
            && frame.contains("retired")
            && frame.contains("new")
            && frame.contains(&latest),
        "{frame}"
    );
    tm.answer(&pane, "n", false);
    assert_eq!(fs::read(lockfile(&orb)).unwrap(), before);
    tm.approve("sync");
    let entries = &lock(&orb)["plugins"];
    assert_eq!(entries["new"]["commit"], latest);
    assert_eq!(entries["keep"]["commit"], latest);
    assert!(entries.get("retired").is_none());
}

#[test]
fn deferred_reader_survives_clean() {
    let repo = Repo::new();
    let old = repo.commit("plugin/waiting.lua", WAITING);
    let mut orb = Orb::new();
    setup(&orb, "{'alice/waiting.orbmux',cmd='Waiting'}");
    let tm = remote(&orb, &repo);
    tm.approve("install");
    let root = orb.dir.join("data/orbmux/plug");
    let source = fs::read_dir(&root).unwrap().next().unwrap().unwrap().path();
    assert!(source.join(&old).is_dir());
    let escape = source.join("e".repeat(40));
    std::os::unix::fs::symlink(repo.path(), &escape).unwrap();
    orb.start();
    let reader = tm.dashboard(&orb, &[]);
    tm.shows(&reader, "[0] default");

    let previous = repo.commit("plugin/waiting.lua", "error('second revision')");
    tm.approve("update");
    let latest = repo.commit("plugin/waiting.lua", "error('latest revision')");
    tm.approve("update");
    tm.approve("clean");
    assert!(source.join(&old).is_dir());
    tm.command(&reader, "Waiting");
    tm.shows(&reader, "Waiting for you · 0");
    tm.keys(&reader, &["q", "q"]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while tm
        .run(&["list-panes", "-a", "-F", "#{pane_id}"])
        .lines()
        .any(|id| id == reader)
    {
        assert!(
            std::time::Instant::now() < deadline,
            "reader failed to exit"
        );
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    tm.approve("clean");
    assert!(!source.join(old).exists());
    assert!(source.join(previous).is_dir() && source.join(latest).is_dir());
    assert!(escape.is_symlink() && repo.path().join("plugin/waiting.lua").is_file());
}

#[test]
fn validate_git_parent_with_approved_local_dependency() {
    let repo = Repo::new();
    let script = "assert(require('helper').ok)";
    let first = repo.commit("plugin/waiting.lua", script);
    let list = "{'alice/waiting.orbmux', dependencies={{dir='local_helper'}}}";
    let author = Orb::new();
    let clone = Orb::new();
    for orb in [&author, &clone] {
        let lua = plug::config(&orb.dir).join("local_helper/lua");
        fs::create_dir_all(&lua).unwrap();
        fs::write(lua.join("helper.lua"), "return {ok=true}").unwrap();
        setup(orb, list);
    }
    let tm = remote(&author, &repo);
    tm.approve("install");
    let next = repo.commit("plugin/waiting.lua", &format!("{script} -- update"));
    tm.approve("update waiting.orbmux");
    assert_eq!(lock(&author)["plugins"]["waiting.orbmux"]["commit"], next);
    tm.approve("rollback");
    assert_eq!(lock(&author)["plugins"]["waiting.orbmux"]["commit"], first);

    let tm = remote(&clone, &repo);
    tm.approve("install local_helper");
    fs::copy(lockfile(&author), lockfile(&clone)).unwrap();
    tm.approve("restore");
    assert_eq!(lock(&clone), lock(&author));
}

#[test]
fn interruption_before_publication_preserves_startup() {
    let repo = Repo::new();
    let first = repo.commit("plugin/waiting.lua", WAITING);
    let mut orb = Orb::new();
    setup(&orb, "'alice/waiting.orbmux'");
    let tm = remote(&orb, &repo);
    tm.approve("install");
    let before = fs::read(lockfile(&orb)).unwrap();
    repo.commit("plugin/waiting.lua", "-- staged, never published");
    let pane = tm.review("update");
    // Make publishing the recovery file fail after the new tree is staged.
    let backup = orb.dir.join("state/orbmux/plug/previous.json");
    fs::rename(&backup, backup.with_extension("old")).unwrap();
    fs::create_dir(&backup).unwrap();
    tm.answer(&pane, "y", false);
    assert_eq!(fs::read(lockfile(&orb)).unwrap(), before);
    assert_eq!(lock(&orb)["plugins"]["waiting.orbmux"]["commit"], first);
    orb.start();
    let reader = tm.dashboard(&orb, &[]);
    tm.shows(&reader, "[0] default");
    tm.command(&reader, "Waiting");
    tm.shows(&reader, "Waiting for you · 0");
}

#[test]
fn reused_unapproved_snapshot_offers_full_diff() {
    let repo = Repo::new();
    repo.commit("plugin/waiting.lua", WAITING);
    let orb = Orb::new();
    setup(&orb, "'alice/waiting.orbmux'");
    let tm = remote(&orb, &repo);
    tm.approve("install");
    tm.run(&[
        "set-environment",
        "-g",
        "XDG_STATE_HOME",
        orb.dir.join("fresh-state").to_str().unwrap(),
    ]);
    tm.run(&["set-environment", "-g", "GIT_SSH_COMMAND", "/bin/false"]);
    let pane = tm.review("restore");
    tm.keys(&pane, &["d", "Enter"]);
    tm.shows(&pane, "orb.command");
    tm.answer(&pane, "y", true);
}

#[test]
fn health_rejects_nonregular_and_oversized_lock_without_blocking() {
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    let orb = Orb::new();
    let lock = lockfile(&orb);
    assert!(
        Command::new("mkfifo")
            .arg(&lock)
            .status()
            .unwrap()
            .success()
    );
    let mut health = plug::shell(&orb)
        .args(["plug", "health"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while health.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = health.kill();
            let _ = health.wait();
            panic!("Plug health waited for a FIFO writer");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let text = String::from_utf8(health.wait_with_output().unwrap().stdout).unwrap();
    assert!(text.contains("regular file"), "{text}");
    fs::remove_file(&lock).unwrap();
    fs::File::create(lock)
        .unwrap()
        .set_len(32 * 1024 * 1024)
        .unwrap();
    let text = String::from_utf8(
        plug::shell(&orb)
            .args(["plug", "health"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert!(text.contains("too large"), "{text}");
}
