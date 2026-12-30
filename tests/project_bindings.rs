//! Independent editors share an orb's checkout binding but keep their own buffer pins.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use hosts::config;
use serde_json::{Value, json};
use std::{
    fs,
    io::Seek,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};
use uuid::Uuid;

const MAIN: &str = "devbox/default";
const REPO: &str = "PRIVATE repo";

fn git(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Orbmux", "-c", "user.email=orb@example.org"])
        .args([
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn checkout(orb: &Orb) -> String {
    git(&orb.dir, &["init", "--template=", "-b", "main", REPO]);
    orb.dir.join(REPO).to_str().unwrap().into()
}

fn set(orb: &Orb, project: &str, thread: &str) -> Value {
    let reply = orb.run(&["bindings", "set", "--project", project, "--thread", thread]);
    let data = &reply["data"];
    assert_eq!(data["source"], "project");
    assert_eq!(data["thread"], thread);
    assert!(!data.to_string().contains("PRIVATE"));
    assert_eq!(data["project"].as_str().unwrap().len(), 64);
    data.clone()
}

struct Editor {
    address: String,
    path: PathBuf,
    token: String,
}

impl Editor {
    fn new(orb: &Orb, name: &str, scope: &str) -> Self {
        let grant = orb.run(&[
            "integration",
            "grant",
            name,
            "--scope",
            scope,
            "--preset",
            "custom",
            "--allow=bindings.resolve",
            "--allow=conversations.read",
            "--allow=prompts.compose",
            "--allow=prompts.submit",
        ]);
        Self::from_grant(orb, grant)
    }

    fn from_grant(orb: &Orb, grant: Value) -> Self {
        let path = orb
            .dir
            .join(format!("{}.grant", grant["name"].as_str().unwrap()));
        fs::write(&path, grant.to_string()).unwrap();
        Self {
            address: config(orb)["listen"].as_str().unwrap().into(),
            path,
            token: grant["token"].as_str().unwrap().into(),
        }
    }

    fn call(&self, args: &[&str], input: &str, code: i32) -> Value {
        let file = self.path.with_extension("input");
        fs::write(&file, input).unwrap();
        let mut stdin = fs::File::open(file).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_orbmux"))
            .current_dir(self.path.parent().unwrap().join(REPO))
            .env_remove("HOME")
            .env_remove("XDG_CONFIG_HOME")
            .args(args)
            .arg("--address")
            .arg(&self.address)
            .arg("--grant-file")
            .arg(&self.path)
            .stdin(stdin.try_clone().unwrap())
            .output()
            .unwrap();
        let err = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(code), "{args:?} {err}");
        if code != 0 {
            // Both file descriptors share the offset. Failed selection must
            // leave even a non-empty editor selection completely unread.
            assert_eq!(stdin.stream_position().unwrap(), 0);
            assert!(output.stdout.is_empty() && !err.is_empty());
            assert!(!err.contains("PRIVATE") && !err.contains(&self.token));
            return Value::Null;
        }
        assert!(err.is_empty());
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(reply["version"], 1);
        reply["data"].clone()
    }

    fn read(&self, args: &[&str]) -> Value {
        self.call(args, "", 0)
    }

    fn resolve(&self, project: &str) -> Value {
        self.read(&["bindings", "resolve", "--project", project])
    }
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

async fn empty_thread(orb: &Orb) -> String {
    let cfg = config(orb);
    let id = Uuid::new_v4();
    http()
        .post(format!(
            "http://{}/threads?empty_thread_id={id}",
            cfg["listen"].as_str().unwrap()
        ))
        .bearer_auth(cfg["control_token"].as_str().unwrap())
        .json(&json!({"session":MAIN, "text":"", "name":"Second"}))
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    format!("devbox/{id}")
}

#[tokio::test]
async fn two_clients_share_the_checkout_across_restart_but_linked_worktrees_are_independent() {
    let mut orb = Orb::new();
    let repo = checkout(&orb);
    let root = Path::new(&repo);
    git(root, &["commit", "--allow-empty", "-m", "initial"]);
    git(root, &["worktree", "add", "--detach", "../linked"]);
    let nested = root.join("src");
    fs::create_dir(&nested).unwrap();
    let linked = orb.dir.join("linked");
    let linked = linked.to_str().unwrap();

    orb.start();
    let second = empty_thread(&orb).await;
    let a = Editor::new(&orb, "a", "host:devbox");
    let b = Editor::new(&orb, "b", "session:devbox/default");
    let original = set(&orb, &repo, MAIN);
    assert_eq!(original["session"], MAIN);
    assert_eq!(a.resolve(&repo), original);
    b.call(&["bindings", "resolve", "--project", linked], "", 5);
    let other = set(&orb, linked, &second);
    assert_ne!(other["project"], original["project"]);
    orb.run(&["rename-session", MAIN, "Renamed"]);
    orb.stop();
    orb.start();
    assert_eq!(a.resolve(&repo), original);
    assert_eq!(b.resolve(nested.to_str().unwrap()), original);
    assert_eq!(a.resolve(linked), other);
    orb.run(&["archive-thread"]);
    a.call(&["bindings", "resolve", "--project", &repo], "", 5);
    let cleared = orb.run(&["bindings", "clear", "--project", &repo]);
    assert_eq!(
        cleared["data"],
        json!({"project":original["project"],"cleared":true})
    );
    orb.run(&["restore-thread"]);
    a.call(
        &["compose", "--stdin", "--project", &repo],
        "PRIVATE missing",
        5,
    );
    assert!(orb.run(&["status"])["draft"].is_null());
    assert_eq!(b.resolve(linked), other);
}

#[tokio::test]
async fn scoped_buffer_is_private_to_the_editor_and_explicit_targets_win() {
    let mut orb = Orb::new();
    let repo = checkout(&orb);
    orb.start();
    let second = empty_thread(&orb).await;
    let project = set(&orb, &repo, &second);
    let editor = Editor::new(&orb, "editor", "thread:devbox/default");
    let other = Editor::new(&orb, "other", "host:devbox");
    editor.call(&["bindings", "resolve", "--project", &repo], "", 5);
    editor.call(&["compose", "--stdin"], "PRIVATE no target", 2);
    editor.call(
        &["submit", "--stdin", "--project", &repo],
        "PRIVATE out of scope",
        5,
    );

    let explicit = editor.read(&["bindings", "resolve", "--thread", MAIN]);
    assert_eq!(explicit["source"], "explicit");
    assert!(explicit.get("project").is_none());
    let pin = explicit["binding"].as_str().unwrap();
    let buffer = editor.read(&["bindings", "resolve", "--buffer", pin]);
    assert_eq!(
        buffer,
        json!({"thread":MAIN, "session":MAIN, "source":"buffer", "binding":pin})
    );
    let text = "  PRIVATE selection 🦀\n\nNext line\r\n";
    assert_eq!(
        editor.call(
            &["compose", "--stdin", "--buffer", pin, "--project", &repo],
            text,
            0
        ),
        json!({"thread":MAIN,"state":"draft"})
    );
    assert_eq!(orb.run(&["status"])["draft"], text);
    assert_eq!(
        editor.read(&[
            "conversation",
            "--thread",
            MAIN,
            "--buffer=bad",
            "--project=/missing"
        ]),
        json!({"thread":MAIN, "messages":[]})
    );
    assert_eq!(other.resolve(&repo), project);
    assert_eq!(
        other.read(&["conversation", "--project", &repo])["thread"],
        second
    );
    assert!(!orb.dir.join("launches").exists());

    // A pin never conveys authority to manage the shared checkout.
    let client = http();
    for (route, body) in [
        ("set", json!({"thread":MAIN,"project":project["project"]})),
        ("clear", json!({"project":project["project"]})),
    ] {
        let reply = client
            .post(format!("http://{}/api/v1/bindings/{route}", editor.address))
            .bearer_auth(&editor.token)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), 403);
    }
    assert_eq!(other.resolve(&repo), project);
    orb.run(&["integration", "revoke", "editor"]);
    editor.call(&["conversation", "--buffer", pin], "", 3);
}

#[tokio::test]
async fn rebind_after_resolution_rejects_the_original_project_write() {
    let mut orb = Orb::new();
    let repo = checkout(&orb);
    orb.start();
    let second = empty_thread(&orb).await;
    let editor = Editor::new(&orb, "editor", "host:devbox");
    set(&orb, &repo, MAIN);
    let selected = editor.resolve(&repo);
    set(&orb, &repo, &second);

    // Both targets are authorized and idle, so the project precondition is essential.
    let reply = http()
        .post(format!("http://{}/api/v1/compose", editor.address))
        .bearer_auth(&editor.token)
        .json(&json!({"thread":MAIN, "project":selected["project"],
            "binding":selected["binding"], "text":"PRIVATE stale write"}))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 409);
    let body = reply.json::<Value>().await.unwrap();
    assert_eq!(body["error"]["code"], "binding_conflict");
    assert!(!body.to_string().contains("PRIVATE"));
    for key in [MAIN, &second] {
        assert!(orb.run(&["--thread", key, "status"])["draft"].is_null());
    }

    // A stale higher-priority selector must not fall through to a valid project.
    let mut replacement = Orb::new();
    replacement.start();
    let stale = replacement.run(&["bindings", "resolve", "--thread", MAIN]);
    let stale = stale["data"]["binding"].as_str().unwrap();
    assert_ne!(stale, selected["binding"].as_str().unwrap());
    editor.call(
        &["submit", "--stdin", "--buffer", stale, "--project", &repo],
        "PRIVATE no fallback",
        6,
    );
    assert!(!orb.dir.join("launches").exists());
    assert_eq!(
        editor.call(
            &["submit", "--stdin", "--project", &repo],
            "Run both suites",
            0
        ),
        json!({"thread":second,"state":"queued"})
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let row = editor.read(&["conversation", "--project", &repo]);
        if row["messages"][0]["text"] == "Run both suites" {
            assert_eq!(row["thread"], second);
            break;
        }
        assert!(Instant::now() < deadline, "missing submitted prompt");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(orb.run(&["conversation"])["data"]["messages"], json!([]));
}

#[test]
fn editor_preset_can_act_on_an_explicit_target_without_resolving_a_binding() {
    let mut orb = Orb::new();
    let repo = checkout(&orb);
    orb.start();
    set(&orb, &repo, MAIN);
    let grant = orb.run(&[
        "integration",
        "grant",
        "legacy",
        "--scope",
        "orb",
        "--preset",
        "editor",
    ]);
    let legacy = Editor::from_grant(&orb, grant);
    legacy.call(&["bindings", "resolve", "--thread", MAIN], "", 4);
    legacy.call(
        &["compose", "--stdin", "--project", &repo],
        "PRIVATE denied",
        4,
    );
    let explicit = ["compose", "--stdin", "--thread", MAIN, "--project=/missing"];
    assert_eq!(
        legacy.call(&explicit, "PRIVATE explicit", 0)["thread"],
        MAIN
    );
    assert_eq!(orb.run(&["status"])["draft"], "PRIVATE explicit");
}
