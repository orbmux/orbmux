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
use serde_json::{Value, json};
use std::{fs, process::Command};
use tmux::Tmux;

const SHORTCUT: &str = "install-distribution alice/setup";
const PLAIN: &str = "require('plug').setup({'team/kanban'})";

// Each name maps to a different local Git repository. The SSH shim records
// every request and cannot contact a remote host.
struct Sources {
    alice: Repo,
    bob: Repo,
    kanban: Repo,
}

impl Sources {
    fn new() -> Self {
        let alice = Repo::new();
        let bob = Repo::new();
        let kanban = Repo::new();
        fs::write(
            alice.ssh_command(),
            format!(
                r#"#!/bin/sh
set -eu
for arg; do last="$arg"; done
echo "$last" >> "$(dirname "$0")/fetches"
case "$last" in
  "git-upload-pack '/alice/setup.git'") exec git upload-pack '{}/.git' ;;
  "git-upload-pack '/bob/base.git'") exec git upload-pack '{}/.git' ;;
  "git-upload-pack '/team/kanban.git'") exec git upload-pack '{}/.git' ;;
  *) exit 1 ;;
esac
"#,
                alice.path().display(),
                bob.path().display(),
                kanban.path().display()
            ),
        )
        .unwrap();
        Self { alice, bob, kanban }
    }

    fn trace(&self) -> Vec<String> {
        fs::read_to_string(self.alice.path().join(".git/fetches"))
            .unwrap_or_default()
            .lines()
            .map(|s| {
                s.trim_start_matches("git-upload-pack '/")
                    .trim_end_matches(".git'")
                    .to_owned()
            })
            .collect()
    }

    fn run(&self, orb: &Orb, args: &str, success: bool) -> String {
        let mut cmd = plug::shell(orb);
        self.alice.env(&mut cmd);
        let output = cmd
            .arg("plug")
            .args(args.split_whitespace())
            .output()
            .unwrap();
        let message = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.success(), success, "{message}");
        message
    }

    fn client(&self, orb: &Orb) -> Tmux {
        let tm = plug::client(orb, &orb.dir);
        let mut cmd = Command::new("git");
        self.alice.env(&mut cmd);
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
}

#[test]
fn unattended_discovery_stops_before_contacting_a_downloaded_source() {
    let orb = Orb::new();
    let sources = Sources::new();
    sources.alice.commit("init.lua", PLAIN);
    let report = sources.run(&orb, SHORTCUT, false);
    assert!(report.contains("team/kanban"), "{report}");
    assert_eq!(sources.trace(), ["alice/setup"]);
    assert!(!orb.dir.join("config/orbmux/init.lua").exists());
    assert!(!orb.dir.join("config/orbmux/plug-lock.json").exists());
    assert!(!orb.dir.join("state/orbmux/plug/approvals.json").exists());
}

impl Tmux {
    fn cli(&self, args: &str) -> String {
        let bin = env!("CARGO_BIN_EXE_orbmux");
        let pane = self.run(&[
            "new-window",
            "-P",
            "-F",
            "#{pane_id}",
            &format!("'{bin}' plug {args}; echo exit=$?; exec cat"),
        ]);
        self.run(&["resize-window", "-t", &pane, "-x", "180", "-y", "52"]);
        pane
    }

    fn fetch(&self, pane: &str, name: &str) {
        self.shows(pane, name);
        self.shows(pane, "Fetch [y/N]");
        self.keys(pane, &["y", "Enter"]);
    }

    fn finish(&self, pane: &str, answer: &str, ok: bool) -> String {
        self.keys(pane, &[answer, "Enter"]);
        self.shows(pane, if ok { "exit=0" } else { "exit=1" });
        self.run(&["capture-pane", "-p", "-J", "-t", pane])
    }
}

const CONFIRM: &str = "Confirm [y/N/d for diff]";
const KANBAN: &str = r#"
orb.command("Kanban",function()
    orb.ui.threads({title="Reviewed board",filter=function() return true end})
end)
"#;

fn approvals(orb: &Orb) -> std::path::PathBuf {
    orb.dir.join("state/orbmux/plug/approvals.json")
}

fn lock(orb: &Orb) -> Value {
    serde_json::from_slice(&fs::read(orb.dir.join("config/orbmux/plug-lock.json")).unwrap())
        .unwrap()
}

fn entry(repo: &str, commit: &str) -> Value {
    json!({"source":format!("https://github.com/{repo}.git"),"requested":"HEAD","commit":commit})
}

#[test]
fn cancelled_discovery_and_failed_validation_leave_no_profile_or_approval() {
    let orb = Orb::new();
    let config = orb.dir.join("config/orbmux");
    let sources = Sources::new();
    sources.alice.commit("init.lua", PLAIN);
    // Fails as soon as the runtime chunk runs. Both reviews must still succeed.
    let id = sources
        .kanban
        .commit("plugin/kanban.lua", "error('not a valid board')");
    let tm = sources.client(&orb);
    let cancelled = tm.cli(SHORTCUT);
    tm.shows(&cancelled, "Fetch [y/N]");
    tm.finish(&cancelled, "n", false);
    assert_eq!(sources.trace(), ["alice/setup"]);
    for answer in ["n", "y"] {
        let pane = tm.cli(SHORTCUT);
        tm.fetch(&pane, "team/kanban");
        tm.shows(&pane, CONFIRM);
        tm.shows(&pane, &id);
        assert!(!config.join("init.lua").exists() && !approvals(&orb).exists());
        let report = tm.finish(&pane, answer, false);
        if answer == "y" {
            assert!(report.contains("validation"), "{report}");
        }
        assert!(!config.join("init.lua").exists() && !config.join("plug-lock.json").exists());
        assert!(!approvals(&orb).exists());
    }
}

#[test]
fn bootstrap_cannot_replace_a_personal_file_or_follow_a_link_even_after_review() {
    let orb = Orb::new();
    let sources = Sources::new();
    sources
        .alice
        .commit("init.lua", "require('plug').setup({})");
    let tm = sources.client(&orb);
    let init = orb.dir.join("config/orbmux/init.lua");
    let outside = orb.dir.join("untouched");
    for symlink in [false, true] {
        let pane = tm.cli(SHORTCUT);
        tm.shows(&pane, CONFIRM);
        fs::create_dir_all(init.parent().unwrap()).unwrap();
        if symlink {
            std::os::unix::fs::symlink(&outside, &init).unwrap();
        } else {
            fs::write(&init, "-- personal").unwrap();
        }
        let trace = sources.trace();
        for message in [
            tm.finish(&pane, "y", false),
            sources.run(&orb, SHORTCUT, false),
        ] {
            assert!(
                message.contains("distribution") && message.contains("alice/setup"),
                "{message}"
            );
        }
        assert_eq!(trace, sources.trace());
        assert!(!approvals(&orb).exists() && !init.with_file_name("plug-lock.json").exists());
        if symlink {
            assert_eq!(fs::read_link(&init).unwrap(), outside);
            assert!(!outside.exists());
        } else {
            assert_eq!(fs::read_to_string(&init).unwrap(), "-- personal");
        }
        fs::remove_file(&init).unwrap();
    }
}

#[test]
fn reviewed_snapshot_starts_offline_without_exporting_approval_or_rewriting_personal_files() {
    let mut orb = Orb::new();
    let sources = Sources::new();
    sources
        .alice
        .commit("lua/plugins/board.lua", "return {'team/kanban'}");
    let root = sources
        .alice
        .commit("init.lua", "require('plug').setup('plugins')");
    let board = sources.kanban.commit("plugin/kanban.lua", KANBAN);
    let tm = sources.client(&orb);
    let pane = tm.cli(SHORTCUT);
    tm.fetch(&pane, "team/kanban");
    tm.shows(&pane, CONFIRM);
    tm.shows(&pane, &root);
    tm.shows(&pane, &board);
    tm.keys(&pane, &["d", "Enter"]);
    tm.shows(&pane, "orb.command");
    tm.shows(&pane, "require('plug')");
    sources.alice.commit("init.lua", "error('moved')");
    sources.kanban.commit("plugin/kanban.lua", "error('moved')");
    tm.finish(&pane, "y", true);
    assert_eq!(
        lock(&orb),
        json!({
            "version":2,
            "distributions":{"https://github.com/alice/setup.git":entry("alice/setup",&root)},
            "plugins":{"kanban":entry("team/kanban",&board)}
        })
    );
    let config = orb.dir.join("config/orbmux");
    let init = fs::read_to_string(config.join("init.lua")).unwrap();
    assert!(
        init.contains("alice/setup") && init.contains("plugins"),
        "{init}"
    );
    assert!(
        fs::read_dir(config.join("lua/plugins"))
            .unwrap()
            .next()
            .is_none()
    );
    let mine = config.join("lua/plugins/mine.lua");
    fs::write(&mine, "return {{'team/kanban',cmd='Kanban'}}").unwrap();
    // Take all remotes offline while retaining a trace of any attempted fetch.
    fs::write(
        sources.alice.ssh_command(),
        "#!/bin/sh\necho offline >> \"$(dirname \"$0\")/fetches\"\nexit 1\n",
    )
    .unwrap();
    orb.start();
    let client = tm.dashboard(&orb, &[]);
    tm.shows(&client, "[0] default");
    tm.command(&client, "Plug");
    tm.shows(&client, "On demand  kanban");
    tm.keys(&client, &["q"]);
    tm.command(&client, "Kanban");
    tm.shows(&client, "Reviewed board");
    assert_eq!(fs::read_to_string(config.join("init.lua")).unwrap(), init);
    assert_eq!(
        fs::read_to_string(mine).unwrap(),
        "return {{'team/kanban',cmd='Kanban'}}"
    );

    let grant = approvals(&orb);
    let saved = fs::read(&grant).unwrap();
    fs::remove_file(&grant).unwrap();
    let denied = sources.run(&orb, "storage-id kanban", false);
    assert!(
        denied.contains("alice/setup") && denied.contains("install"),
        "{denied}"
    );
    assert!(!grant.exists());
    fs::write(&grant, &saved).unwrap();
    assert!(
        sources
            .run(&orb, "storage-id kanban", true)
            .contains("team/kanban")
    );
    let cached = snapshot(&orb, &root).join("tree/init.lua");
    fs::write(&cached, "error('ALTERED_BYTES')").unwrap();
    for _ in 0..2 {
        let report = sources.run(&orb, "storage-id kanban", false);
        assert!(
            report.contains("alice/setup")
                && report.contains("install")
                && !report.contains("ALTERED_BYTES"),
            "{report}"
        );
        if cached.exists() {
            fs::remove_file(&cached).unwrap();
        }
    }
    assert_eq!(fs::read(&grant).unwrap(), saved);
    assert_eq!(sources.trace(), ["alice/setup", "team/kanban"]);
}

#[test]
fn shared_base_uses_the_outer_tested_revisions_until_also_selected_directly() {
    let orb = Orb::new();
    let sources = Sources::new();
    let a = sources.kanban.commit("plugin/kanban.lua", "-- A");
    let b = sources.kanban.commit("plugin/kanban.lua", KANBAN);
    sources
        .kanban
        .commit("plugin/kanban.lua", "error('new upstream')");
    sources.bob.commit("init.lua", PLAIN);
    let base = sources.bob.commit(
        "plug-lock.json",
        &json!({
            "version":1,"plugins":{"kanban":entry("team/kanban",&a)}
        })
        .to_string(),
    );
    sources.bob.commit("init.lua", "error('new base')");
    sources.alice.commit(
        "init.lua",
        "require('plug').setup({{distribution='bob/base'},{distribution='bob/base'}})",
    );
    let outer = sources.alice.commit(
        "plug-lock.json",
        &json!({
            "version":2,
            "distributions":{"https://github.com/bob/base.git":entry("bob/base",&base.to_uppercase())},
            "plugins":{"kanban":entry("team/kanban",&b)}
        })
        .to_string(),
    );
    let tm = sources.client(&orb);
    let pane = tm.cli(SHORTCUT);
    tm.shows(&pane, "bob/base");
    assert_eq!(sources.trace(), ["alice/setup"]);
    tm.fetch(&pane, "bob/base");
    tm.shows(&pane, "team/kanban");
    assert_eq!(sources.trace(), ["alice/setup", "bob/base"]);
    tm.fetch(&pane, "team/kanban");
    tm.shows(&pane, CONFIRM);
    for hash in [&a, &b, &base, &outer] {
        tm.shows(&pane, hash);
    }
    tm.finish(&pane, "y", true);
    let selection = lock(&orb);
    assert_eq!(selection["plugins"]["kanban"], entry("team/kanban", &b));
    assert_eq!(
        selection["distributions"]["https://github.com/bob/base.git"],
        entry("bob/base", &base)
    );
    assert_eq!(sources.trace(), ["alice/setup", "bob/base", "team/kanban"]);
    let saved = fs::read(approvals(&orb)).unwrap();
    let report = sources.run(&orb, "explain kanban", true);
    assert!(
        report.contains(&format!("Distribution recommendation  {b}")),
        "{report}"
    );
    assert!(
        sources
            .run(&orb, "storage-id kanban", true)
            .contains("team/kanban")
    );
    // The same root is now a separate choice. Alice can no longer resolve
    // a disagreement between independently selected publishers.
    fs::write(
        orb.dir.join("config/orbmux/init.lua"),
        "require('plug').setup({{distribution='alice/setup'},{distribution='bob/base'}})",
    )
    .unwrap();
    let error = sources.run(&orb, "install", false);
    let report = sources.run(&orb, "explain kanban", true);
    for part in [&a[..], &b[..], "resolve"] {
        assert!(error.contains(part), "{error}");
        assert!(report.contains(part), "{report}");
    }
    for file in ["alice/setup/plug-lock.json", "bob/base/plug-lock.json"] {
        assert!(report.contains(file), "{report}");
    }
    assert_eq!(selection, lock(&orb));
    assert_eq!(saved, fs::read(approvals(&orb)).unwrap());
    assert_eq!(sources.trace(), ["alice/setup", "bob/base", "team/kanban"]);

    // Alice publishes another setup without an opinion on Kanban.
    // Bob's recommendation still applies for a new user.
    sources.alice.commit(
        "plug-lock.json",
        &json!({
            "version":2,
            "distributions":{"https://github.com/bob/base.git":entry("bob/base",&base)},
            "plugins":{}
        })
        .to_string(),
    );
    let other = Orb::new();
    let tm = sources.client(&other);
    let pane = tm.cli(SHORTCUT);
    tm.fetch(&pane, "bob/base");
    tm.fetch(&pane, "team/kanban");
    tm.shows(&pane, CONFIRM);
    tm.finish(&pane, "y", true);
    assert_eq!(lock(&other)["plugins"]["kanban"], entry("team/kanban", &a));
}

#[test]
fn existing_setup_in_the_client_reviews_new_sources_then_activates_once() {
    let mut orb = Orb::new();
    let sources = Sources::new();
    let root = sources.alice.commit("init.lua", PLAIN);
    let board = sources.kanban.commit("plugin/kanban.lua", KANBAN);
    let init = plug::config(&orb.dir).join("init.lua");
    let text = "require('plug').setup({{distribution='alice/setup'}}) -- my config";
    fs::write(&init, text).unwrap();
    orb.start();
    let tm = sources.client(&orb);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "install");
    assert!(sources.trace().is_empty());
    tm.command(&pane, "Plug install");
    tm.shows(&pane, "team/kanban");
    assert_eq!(sources.trace(), ["alice/setup"]);
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Confirm");
    tm.shows(&pane, &board);
    tm.shows(&pane, &root);
    assert!(!approvals(&orb).exists());
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "Reviewed board");
    assert_eq!(fs::read_to_string(init).unwrap(), text);
    assert_eq!(sources.trace(), ["alice/setup", "team/kanban"]);

    // Bootstrap the same ordinary repository in a clean profile.
    let other = Orb::new();
    let cli = sources.client(&other);
    let review = cli.cli(SHORTCUT);
    cli.fetch(&review, "team/kanban");
    cli.shows(&review, CONFIRM);
    cli.finish(&review, "y", true);
    assert_eq!(lock(&other), lock(&orb));
}

#[test]
fn invalid_nested_roots_report_the_chain_before_any_plugin_fetch() {
    let orb = Orb::new();
    let sources = Sources::new();
    sources.alice.commit(
        "init.lua",
        "require('plug').setup({{distribution='bob/base'}})",
    );
    let tm = sources.client(&orb);
    for (kind, body) in [
        (
            "cycle",
            "require('plug').setup({{distribution='alice/setup'}})",
        ),
        ("dir", "require('plug').setup({'team/kanban',{dir='mine'}})"),
        ("symlink", PLAIN),
    ] {
        if kind == "symlink" {
            std::os::unix::fs::symlink("../profile", sources.bob.path().join("escape")).unwrap();
            sources.bob.git(&["add", "escape"]);
        }
        sources.bob.commit("init.lua", body);
        let pane = tm.cli(SHORTCUT);
        tm.fetch(&pane, "bob/base");
        tm.shows(&pane, "exit=1");
        let text = tm.run(&["capture-pane", "-p", "-J", "-t", &pane]);
        for expected in [kind, "alice/setup", "bob/base", "init.lua"] {
            assert!(text.contains(expected), "{text}");
        }
        assert!(!text.contains(CONFIRM), "{text}");
        assert!(!approvals(&orb).exists() && !orb.dir.join("config/orbmux/init.lua").exists());
    }
    assert_eq!(sources.trace(), ["alice/setup", "bob/base"].repeat(3));
}

#[test]
fn edits_cancel_both_source_consent_and_final_approval_in_an_existing_profile() {
    let orb = Orb::new();
    let sources = Sources::new();
    sources.alice.commit("init.lua", PLAIN);
    sources.kanban.commit("plugin/kanban.lua", KANBAN);
    let tm = sources.client(&orb);
    let config = plug::config(&orb.dir);
    let init = config.join("init.lua");
    let old = r#"{ "version":1, "plugins":{} }"#;
    fs::write(config.join("plug-lock.json"), old).unwrap();
    let original = "require('plug').setup({{distribution='alice/setup'}})";
    let edit = format!("{original} -- edited during review");
    for at_final in [false, true] {
        fs::write(&init, original).unwrap();
        let pane = tm.cli("install");
        tm.shows(&pane, "Fetch [y/N]");
        if at_final {
            tm.fetch(&pane, "team/kanban");
            tm.shows(&pane, CONFIRM);
        }
        let trace = sources.trace();
        fs::write(&init, &edit).unwrap();
        let message = tm.finish(&pane, "y", false);
        assert!(message.contains("stale"), "{message}");
        assert_eq!(trace, sources.trace());
        assert_eq!(fs::read_to_string(&init).unwrap(), edit);
        assert_eq!(
            fs::read_to_string(config.join("plug-lock.json")).unwrap(),
            old
        );
        assert!(!approvals(&orb).exists());
    }
}

fn snapshot(orb: &Orb, root: &str) -> std::path::PathBuf {
    fs::read_dir(orb.dir.join("data/orbmux/plug"))
        .unwrap()
        .map(|dir| dir.unwrap().path().join(root))
        .find(|path| path.is_dir())
        .unwrap()
}

fn installed(orb: &Orb) -> (Sources, Tmux, String) {
    let sources = Sources::new();
    let root = sources.alice.commit("init.lua", PLAIN);
    sources.kanban.commit("plugin/kanban.lua", KANBAN);
    let tm = sources.client(orb);
    let pane = tm.cli(SHORTCUT);
    tm.fetch(&pane, "team/kanban");
    tm.shows(&pane, CONFIRM);
    tm.finish(&pane, "y", true);
    (sources, tm, root)
}

#[test]
fn missing_approved_distribution_still_needs_review_to_repair_the_cache() {
    let mut orb = Orb::new();
    let (sources, tm, root) = installed(&orb);
    let old = (lock(&orb), fs::read(approvals(&orb)).unwrap());
    let cache = snapshot(&orb, &root);
    fs::rename(&cache, orb.dir.join("aside")).unwrap();
    sources.alice.commit("init.lua", "error('moved')");
    let pane = tm.cli("install");
    tm.shows(&pane, CONFIRM);
    tm.shows(&pane, &root);
    assert!(!cache.exists());
    tm.finish(&pane, "y", true);
    assert_eq!(
        fs::read_to_string(cache.join("tree/init.lua")).unwrap(),
        PLAIN
    );
    assert_eq!((lock(&orb), fs::read(approvals(&orb)).unwrap()), old);
    tm.run(&["set-environment", "-g", "GIT_SSH_COMMAND", "/bin/false"]);
    orb.start();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "Reviewed board");
    assert_eq!(
        sources.trace(),
        ["alice/setup", "team/kanban", "alice/setup"]
    );
}

#[test]
fn revoked_distribution_or_plugin_retires_its_command_and_keeps_personal_commands() {
    for (removed, notice) in [("Git", "Reloaded"), ("Distribution", "approval")] {
        let mut orb = Orb::new();
        let (sources, tm, _) = installed(&orb);
        fs::write(
            plug::config(&orb.dir).join("plugin/mine.lua"),
            KANBAN
                .replace("Kanban", "Mine")
                .replace("Reviewed board", "Personal board"),
        )
        .unwrap();
        orb.start();
        let pane = tm.dashboard(&orb, &[]);
        tm.shows(&pane, "[0] default");
        tm.command(&pane, "Kanban");
        tm.shows(&pane, "Reviewed board");
        tm.keys(&pane, &["q"]);
        let path = approvals(&orb);
        let mut ids: Vec<Value> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        ids.retain(|id| id.get(removed).is_none());
        assert_eq!(ids.len(), 1);
        fs::write(&path, serde_json::to_vec(&ids).unwrap()).unwrap();
        tm.command(&pane, "Plug reload");
        tm.shows(&pane, notice);
        tm.keys(&pane, &["Escape"]);
        tm.command(&pane, "Kanban");
        tm.shows(&pane, "Unknown command :Kanban");
        tm.command(&pane, "Mine");
        tm.shows(&pane, "Personal board");
        assert_eq!(sources.trace(), ["alice/setup", "team/kanban"]);
    }
}

#[test]
fn explain_traces_three_files_without_activating_fetching_or_writing() {
    use std::os::unix::fs::MetadataExt;
    let mut orb = Orb::new();
    let sources = Sources::new();
    sources.alice.commit(
        "lua/plugins/board.lua",
        r#"return {{"team/kanban",cmd="Kanban",opts={columns={"PRIVATE"},show_preview=true}}}"#,
    );
    sources.bob.commit(
        "init.lua",
        r#"require('plug').setup({{"team/kanban",opts={sort="PRIVATE"}}})"#,
    );
    sources
        .kanban
        .commit("lua/kanban.lua", "return {setup=function(opts) end}");
    let first = sources.kanban.commit("plugin/kanban.lua", KANBAN);
    let config = plug::config(&orb.dir);
    let init = config.join("init.lua");
    let mine = config.join("lua/plugins/mine.lua");
    fs::create_dir_all(mine.parent().unwrap()).unwrap();
    fs::write(&init, "require('plug').setup({{import='plugins'},{distribution='alice/setup'},{distribution='bob/base'}})").unwrap();
    fs::write(
        &mine,
        r#"return {{"team/kanban",opts={show_preview=false}}}"#,
    )
    .unwrap();
    orb.start();
    let tm = sources.client(&orb);
    let install = tm.cli("install");
    tm.shows(&install, CONFIRM);
    tm.finish(&install, "y", true);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    let snapshot = || {
        let files = [
            &init,
            &mine,
            &config.join("plug-lock.json"),
            &approvals(&orb),
        ]
        .map(|file| {
            let meta = fs::metadata(file).unwrap();
            (
                meta.ino(),
                meta.mtime(),
                meta.mtime_nsec(),
                fs::read(file).unwrap(),
            )
        });
        (sources.trace(), files)
    };
    let commands = || {
        tm.command(&pane, "Commands");
        tm.shows(&pane, ":Kanban");
        let text = tm.capture(&pane);
        tm.keys(&pane, &["Escape"]);
        tm.shows(&pane, "[0] default");
        text
    };
    let compact = |text: &str| text.split_whitespace().collect::<String>();
    let before = snapshot();
    let disk = sources.run(&orb, "explain kanban", true);
    for expected in [
        "opts.columns  alice/setup/lua/plugins/board.lua",
        "opts.sort  bob/base/init.lua",
        "opts.show_preview  personal/lua/plugins/mine.lua\n    replaces alice/setup/lua/plugins/board.lua",
        &first,
    ] {
        assert!(disk.contains(expected), "{disk}");
    }
    assert!(
        !disk.contains("PRIVATE") && !disk.contains("Client"),
        "{disk}"
    );
    assert_eq!(before, snapshot());
    for width in ["50", "120"] {
        tm.run(&["resize-window", "-t", &pane, "-x", width, "-y", "65"]);
        let registered = commands();
        tm.keys(&pane, &[":Plug ex", "Tab", "Space", "kan", "Tab", "Enter"]);
        tm.shows(&pane, "opts.show_preview");
        let text = tm.capture(&pane);
        assert!(compact(&text).contains(&compact(&disk)), "{text}\n{disk}");
        assert!(
            text.contains("0 loaded   1 on demand") && !text.contains("PRIVATE"),
            "{text}"
        );
        tm.keys(&pane, &["q"]);
        tm.shows(&pane, "[0] default");
        assert_eq!(registered, commands());
        assert_eq!(before, snapshot());
    }

    let active = tm.dashboard(&orb, &[]);
    tm.shows(&active, "[0] default");
    tm.command(&active, "Kanban");
    tm.shows(&active, "Reviewed board");
    tm.keys(&active, &["Escape"]);
    tm.shows(&active, "[0] default");
    // A separate shell changes the lock while the dashboard remains open.
    let second = sources
        .kanban
        .commit("plugin/kanban.lua", &format!("{KANBAN}\n-- second"));
    let update = tm.cli("update kanban");
    tm.shows(&update, CONFIRM);
    tm.finish(&update, "y", true);
    let updated = snapshot();
    for (client, state) in [(&active, "Client  active"), (&pane, "Client  on demand")] {
        tm.command(client, "Plug explain kanban");
        tm.shows(client, "Client differs from disk");
        tm.shows(client, state);
        tm.shows(client, &first);
        tm.shows(client, &second);
        tm.shows(client, ":Plug reload");
        tm.keys(client, &["q"]);
        tm.shows(client, "[0] default");
        assert_eq!(updated, snapshot());
    }
    let disk = sources.run(&orb, "explain kanban", true);
    assert!(
        disk.contains(&second) && !disk.contains(&first) && !disk.contains("Client"),
        "{disk}"
    );
    assert_eq!(updated, snapshot());

    fs::write(
        &mine,
        r#"return {{"team/kanban",inherit=false,enabled=false}}"#,
    )
    .unwrap();
    let reset = sources.run(&orb, "explain kanban", true);
    for part in [
        "Disabled",
        "inherit=false",
        "opts.columns  removed",
        "opts.sort  removed",
        "replaces bob/base/init.lua",
    ] {
        assert!(reset.contains(part), "{reset}");
    }
    fs::write(&mine, r#"return {{"other/kanban",resolve=true}}"#).unwrap();
    let choice = sources.run(&orb, "explain kanban", true);
    for part in [
        "resolve=true",
        "Rejected team/kanban",
        "Source  other/kanban",
        "replacement pending",
    ] {
        assert!(choice.contains(part), "{choice}");
    }
    fs::write(&mine, r#"return {{"other/kanban",opts={title="PRIVATE"}}}"#).unwrap();
    let conflicted = snapshot();
    let conflict = sources.run(&orb, "explain kanban", true);
    for part in [
        "alice/setup/lua/plugins/board.lua",
        "personal/lua/plugins/mine.lua",
        "other/kanban",
        "team/kanban",
    ] {
        assert!(conflict.contains(part), "{conflict}");
    }
    for width in ["50", "120"] {
        tm.run(&["resize-window", "-t", &pane, "-x", width, "-y", "65"]);
        tm.command(&pane, "Plug explain kanban");
        tm.shows(&pane, "Unresolved");
        tm.shows(&pane, "resolve=true");
        let text = tm.capture(&pane);
        assert!(
            !text.contains("PRIVATE") && text.contains("0 loaded   1 on demand"),
            "{text}"
        );
        tm.keys(&pane, &["q"]);
        tm.shows(&pane, "[0] default");
        assert_eq!(conflicted, snapshot());
    }
}

#[test]
fn explain_compares_distribution_revisions_even_when_the_plugin_is_unchanged() {
    let mut orb = Orb::new();
    let (sources, tm, first) = installed(&orb);
    let original = lock(&orb);
    orb.start();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    let second = sources
        .alice
        .commit("init.lua", &format!("{PLAIN}\n-- new distribution"));
    fs::write(
        orb.dir.join("config/orbmux/init.lua"),
        format!("require('plug').setup({{{{distribution='alice/setup',commit='{second}'}}}})"),
    )
    .unwrap();
    let install = tm.cli("install");
    tm.shows(&install, CONFIRM);
    tm.finish(&install, "y", true);
    assert_eq!(lock(&orb)["plugins"], original["plugins"]);
    let requests = sources.trace();
    tm.command(&pane, "Plug explain kanban");
    tm.shows(&pane, "Client differs from disk");
    tm.shows(&pane, &format!("Client distribution  alice/setup {first}"));
    tm.shows(&pane, &format!("Distribution  alice/setup {second}"));
    let report = sources.run(&orb, "explain kanban", true);
    assert!(
        report.contains(&second) && !report.contains(&first),
        "{report}"
    );
    assert_eq!(requests, sources.trace());
}

#[path = "plug_distributions/updates.rs"]
mod updates;

#[path = "plug_distributions/tracking.rs"]
mod tracking;

#[path = "plug_distributions/recovery.rs"]
mod recovery;

#[path = "plug_distributions/guide.rs"]
mod guide;

#[path = "plug_distributions/demo.rs"]
mod demo;

#[path = "plug_distributions/workflow.rs"]
mod workflow;
