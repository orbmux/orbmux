//! Exercise the published commands without requiring an active desktop session.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;

use common::Orb;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples");
const TARGET: &str = "devbox/default";

fn client(dir: &Path, program: &str, example: &str) -> Command {
    let mut command = Command::new(program);
    command
        .arg(Path::new(EXAMPLES).join(example))
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("ORBMUX_EDITOR_GRANT")
        .env_remove("ORBMUX_ADDRESS")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env("PATH", format!("{}:/usr/bin:/bin", dir.display()))
        .current_dir(dir);
    command
}

fn script(dir: &Path, name: &str, contents: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\nset -eu\n{contents}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[tokio::test]
async fn waiting_alerts_resume_refresh_and_stop_after_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path();
    // Simulate records already authorized and decoded by the public CLI.
    script(
        dir,
        "orbmux",
        r#"
        echo "$*" >> calls
        case $(wc -l < calls) in
            1) cat snapshot; exit 7 ;;
            2) cat replay; exit 9 ;;
            3) cat fresh; exit 3 ;;
            *) exit 99 ;;
        esac"#,
    );
    script(dir, "notify-send", r#"printf '%s\n' "$@" >> alerts"#);
    let waiting = json!({"thread":TARGET,"session":"devbox/work","thread_name":"PRIVATE",
        "status":"waiting_for_you","online":true,"pending_request":"approval"});
    let mut offline = waiting.clone();
    offline["online"] = json!(false);
    let mut working = waiting.clone();
    working["status"] = json!("working");
    working["pending_request"] = Value::Null;
    let mut question = waiting.clone();
    question["pending_request"] = json!("question");
    let mut other = offline.clone();
    other["thread"] = json!("devbox/offline");
    let frames = |file: &str, data: Vec<Value>| {
        let wire: String = data
            .into_iter()
            .map(|data| format!("{}\n", json!({"version":1,"data":data})))
            .collect();
        fs::write(dir.join(file), wire).unwrap();
    };
    frames(
        "snapshot",
        vec![
            json!({"kind":"snapshot","cursor":"start","threads":[waiting,other]}),
            json!({"kind":"thread.connectivity","thread":TARGET,"cursor":"down","row":offline}),
            json!({"kind":"thread.connectivity","thread":TARGET,"cursor":"back","row":waiting}),
        ],
    );
    frames(
        "replay",
        vec![
            json!({"kind":"ready","cursor":"back"}),
            json!({"kind":"thread.updated","thread":TARGET,"cursor":"reset","row":working}),
            json!({"kind":"request.pending","thread":TARGET,"cursor":"next","row":question}),
            json!({"kind":"thread.updated","thread":TARGET,"cursor":"repeat","row":question}),
        ],
    );
    frames(
        "fresh",
        vec![json!({"kind":"snapshot","cursor":"new","threads":[question]})],
    );
    let mut cmd = client(dir, "python3", "notify_waiting.py");
    cmd.args([
        "--address",
        "127.0.0.1:12345",
        "--grant-file",
        "observer grant",
    ]);
    let output = tokio::time::timeout(
        Duration::from_secs(8),
        tokio::process::Command::from(cmd)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        output.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("PRIVATE"));
    let calls = fs::read_to_string(dir.join("calls")).unwrap();
    let calls: Vec<_> = calls.lines().collect();
    assert_eq!(calls.len(), 3);
    for line in &calls {
        assert!(line.starts_with("events subscribe "));
        assert!(line.contains("--address 127.0.0.1:12345"));
        assert!(line.contains("--grant-file observer grant"));
    }
    assert!(calls[0].contains("--snapshot"));
    assert!(calls[1].contains("--after back"));
    assert!(calls[2].contains("--snapshot"));
    let alerts = fs::read_to_string(dir.join("alerts")).unwrap();
    assert_eq!(
        alerts.lines().collect::<Vec<_>>(),
        [
            "--app-name=Orbmux",
            "--",
            "Orbmux",
            "devbox/default needs approval",
            "--app-name=Orbmux",
            "--",
            "Orbmux",
            "devbox/default has a question",
        ]
    );
}

#[test]
fn editor_pipe_preserves_the_selection_and_never_submits_or_uses_operator_defaults() {
    let mut orb = Orb::new();
    orb.start();
    symlink(env!("CARGO_BIN_EXE_orbmux"), orb.dir.join("orbmux")).unwrap();
    let project = orb.dir.join("repo with spaces");
    assert!(
        Command::new("git")
            .args(["init", "-q", "--template="])
            .arg(&project)
            .status()
            .unwrap()
            .success()
    );
    let path = project.to_str().unwrap();
    let grant = orb.run(&[
        "integration",
        "grant",
        "editor",
        "--scope",
        "thread:devbox/default",
        "--preset",
        "custom",
        "--allow",
        "bindings.resolve",
        "--allow",
        "prompts.compose",
    ]);
    let file = orb.dir.join("editor grant.json");
    fs::write(&file, grant.to_string()).unwrap();
    let cfg = hosts::config(&orb);
    let selection = "  PRIVATE 🦀\r\nline two\n\n";
    let input = orb.dir.join("selection");
    fs::write(&input, selection).unwrap();
    let pipe = |args: &[&str], credential: bool, code: i32| {
        let mut cmd = client(&orb.dir, "sh", "compose-selection.sh");
        cmd.env("ORBMUX_ADDRESS", cfg["listen"].as_str().unwrap());
        if credential {
            cmd.env("ORBMUX_EDITOR_GRANT", &file);
        }
        let out = cmd
            .args(args)
            .stdin(Stdio::from(fs::File::open(&input).unwrap()))
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(code), "{err}");
        assert!(!err.contains("PRIVATE") && !err.contains("orbint_"));
        if code == 0 {
            let receipt: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(
                receipt,
                json!({"version":1,"data":{"thread":TARGET,"state":"draft"}})
            );
        } else {
            assert!(out.stdout.is_empty());
        }
    };
    pipe(&["--thread", TARGET], false, 2);
    pipe(&[], true, 2);
    pipe(&["--project", path], true, 5);
    assert!(orb.run(&["status"])["draft"].is_null());
    let set = orb.run(&["bindings", "set", "--project", path, "--thread", TARGET]);
    let pin = set["data"]["binding"].as_str().unwrap();
    pipe(&["--project", path], true, 0);
    pipe(&["--buffer", pin], true, 6);
    assert_eq!(orb.run(&["status"])["draft"], selection);
    assert!(!orb.dir.join("launches").exists());
    orb.run(&["integration", "revoke", "editor"]);
    pipe(&["--thread", TARGET], true, 3);
}
