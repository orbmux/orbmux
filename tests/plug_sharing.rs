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
