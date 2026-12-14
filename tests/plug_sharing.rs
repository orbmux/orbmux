#[allow(dead_code)]
mod common;
#[path = "common/git.rs"]
mod git;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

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
        self.capture(pane)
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
    let bob = Orb::new();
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
    tm.approve("restore");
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
    let orb = Orb::new();
    setup(&orb, "{'alice/waiting.orbmux',cmd='Waiting'}");
    let tm = remote(&orb, &repo);
    tm.approve("install");
    let broken = repo.commit("plugin/waiting.lua", "error('activation failed')");
    tm.approve("update");
    assert_eq!(lock(&orb)["plugins"]["waiting.orbmux"]["commit"], broken);
    let latest = repo.commit("plugin/waiting.lua", "error('not a rollback')");
    let log = run(&orb, &repo, &["log"], true);
    assert!(log.contains(&broken) && log.contains("rollback"), "{log}");
    let pane = tm.review("rollback");
    let text = tm.capture(&pane);
    assert!(text.contains(&first) && !text.contains(&latest), "{text}");
    tm.answer(&pane, "y", true);
    assert_eq!(lock(&orb)["plugins"]["waiting.orbmux"]["commit"], first);
}
