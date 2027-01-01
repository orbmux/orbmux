//! Run each role with its own profile, as on separate machines.
#![cfg(all(feature = "terminal", feature = "daemon"))]

#[allow(dead_code)]
mod common;
#[path = "common/tmux.rs"]
mod tmux;

use serde_json::Value;
use std::{
    fs,
    net::{SocketAddr, TcpStream},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, Command, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};
use tempfile::tempdir;
use tmux::Tmux;

const CLIENT: &str = env!("CARGO_BIN_EXE_orbmux");
const SERVER: &str = env!("CARGO_BIN_EXE_orbmuxd");

struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        self.0.wait().unwrap();
    }
}

fn server(dir: &Path) -> Command {
    let mut command = Command::new(SERVER);
    command
        .arg("-c")
        .arg(dir.join("init.lua"))
        .env("XDG_CONFIG_HOME", dir);
    command
}

fn start(dir: &Path, addr: SocketAddr) -> Daemon {
    let mut daemon = Daemon(server(dir).stdin(Stdio::null()).spawn().unwrap());
    let deadline = Instant::now() + Duration::from_secs(5);
    while TcpStream::connect(addr).is_err() {
        assert!(
            daemon.0.try_wait().unwrap().is_none() && Instant::now() < deadline,
            "daemon failed to start"
        );
        sleep(Duration::from_millis(25));
    }
    daemon
}

fn client(home: &Path) -> Command {
    let mut command = Command::new(CLIENT);
    command
        .env("XDG_CONFIG_HOME", home)
        .env("XDG_STATE_HOME", home.join("state"));
    command
}

fn ok(command: &mut Command) -> Value {
    let Output {
        status,
        stdout,
        stderr,
    } = command.output().unwrap();
    assert!(
        status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&stderr)
    );
    serde_json::from_slice(&stdout).unwrap_or(Value::Null)
}

fn fails(command: &mut Command, expected: &str) {
    let out = command.output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && err.contains(expected),
        "{command:?}: {err}"
    );
}

fn address() -> SocketAddr {
    ([127, 0, 0, 1], common::port()).into()
}

#[test]
fn a_terminal_only_profile_controls_a_descendant_and_keeps_private_state_on_the_master() {
    let master = tempdir().unwrap();
    let home = master.path();
    let root = tempdir().unwrap();
    let build = tempdir().unwrap();
    let desk = address();
    let runner = address();
    let link = "private-host-link-fixture";
    for (name, dir, listen, links) in [
        (
            "desk",
            root.path(),
            desk,
            format!(r#"children={{{{host="build",address="{runner}",token="{link}"}}}}"#),
        ),
        (
            "build",
            build.path(),
            runner,
            format!(r#"parent={{path={{"desk"}},token="{link}"}}"#),
        ),
    ] {
        fs::create_dir_all(dir.join("lua/policies")).unwrap();
        fs::write(
            dir.join("lua/policies/limits.lua"),
            "return {max_turns=3,min_interval_seconds=2,concurrent_agents=1}",
        )
        .unwrap();
        fs::write(
            dir.join("init.lua"),
            format!(
                r#"
          local daemon = require("orbmuxd")
          local host = "{name}"
          daemon.setup({{
            thread=host .. "/main", listen="{listen}", control_token=host .. "-private-operator",
            workspace=".", provider="command", limits=require("policies.limits"),
            worker={{"python3", "{}/tests/fixtures/lifecycle_worker.py", "{}"}},
            {links}
          }})
        "#,
                env!("CARGO_MANIFEST_DIR"),
                dir.display()
            ),
        )
        .unwrap();
    }
    let profile = home.join("orbmux/connection.json");
    ok(server(root.path()).arg("profile").arg(&profile));
    let raw = fs::read_to_string(&profile).unwrap();
    assert!(!raw.contains(link) && !raw.contains("worker") && !raw.contains("workspace"));
    assert_eq!(
        profile.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    let _runner = start(build.path(), runner);
    let daemon = start(root.path(), desk);
    // The operator cannot depend on the daemon's working tree or config files.
    fs::rename(root.path().join("init.lua"), root.path().join("saved.lua")).unwrap();
    let hosts = ok(client(home).arg("hosts"));
    assert_eq!(hosts[1]["host"], "build");
    ok(client(home).args(["create-session", "desk/demo", "Terminal demo"]));
    let saved = ok(client(home).args([
        "park",
        "Run both suites",
        "--host",
        "build",
        "--name",
        "Remote suites",
        "--session",
        "desk/demo",
    ]));
    let key = format!("build/{}", saved["thread_id"].as_str().unwrap());
    fails(
        client(home).args(["--thread", &key, "autopilot", "test", "--turns", "4"]),
        "at most 3 turns",
    );
    fails(
        client(home).args([
            "--thread",
            &key,
            "autopilot",
            "test",
            "--every",
            "1",
            "--turns",
            "2",
        ]),
        "at least 2 seconds",
    );
    ok(client(home).args(["--thread", &key, "send"]));
    let tm = Tmux(home.join("tmux.sock"));
    tm.run(&[
        "-f",
        "/dev/null",
        "new-session",
        "-d",
        "-x",
        "110",
        "-y",
        "34",
        "/bin/sh",
    ]);
    for (name, path) in [
        ("XDG_CONFIG_HOME", home.to_owned()),
        ("XDG_STATE_HOME", home.join("state")),
        ("XDG_DATA_HOME", home.join("data")),
    ] {
        tm.run(&["set-environment", "-g", name, path.to_str().unwrap()]);
    }
    // The operator's keymap works across hosts with nothing installed on either daemon.
    fs::create_dir(home.join("orbmux/plugin")).unwrap();
    fs::write(
        home.join("orbmux/plugin/terminal.lua"),
        r#"
        orb.command("MyThreads", function()
            orb.ui.threads({title="My build threads", filter=function(t)
                return t.execution_host == "build"
            end})
        end)
        orb.keymap.set("<prefix>D", "<cmd>MyThreads<cr>")
    "#,
    )
    .unwrap();
    let dashboard = tm.run(&["new-window", "-P", "-F", "#{pane_id}", CLIENT, "dashboard"]);
    tm.shows(&dashboard, "Active sessions");
    tm.keys(&dashboard, &["C-b", "D"]);
    tm.shows(&dashboard, "My build threads");
    tm.shows(&dashboard, "Remote suites");
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        CLIENT,
        "--connect",
        profile.to_str().unwrap(),
        "--thread",
        &key,
        "dashboard",
    ]);
    tm.shows(&pane, "Now checking integration.");
    tm.keys(&pane, &["i", "private draft on desk"]);
    tm.shows(&pane, "private draft on desk");
    let status = ok(client(home).args(["--thread", &key, "status"]));
    assert_eq!(status["summary"]["status"], "turn_finished");
    assert!(!status.to_string().contains("private draft on desk"));
    assert!(
        home.join("state/orbmux/clients")
            .read_dir()
            .unwrap()
            .flatten()
            .any(|e| e.path().join("private-drafts/desk+main.json").is_file())
    );
    assert!(!root.path().join("private-drafts").exists());
    assert!(!build.path().join("private-drafts").exists());
    drop(tm);
    assert_eq!(
        ok(client(home).args(["--thread", &key, "status"]))["thread"],
        key
    );
    drop(daemon);
    // Even an existing legacy config must not cause a fallback on disconnect.
    fs::write(home.join("orbmux/orb.json"), "{}").unwrap();
    fails(client(home).arg("dashboard"), "connecting to orbmuxd");
    for action in ["start", "serve"] {
        fails(client(home).arg(action), "only attaches");
    }
    assert!(!home.join("orbmux/orb.log").exists());
    assert!(!home.join("orbmux/state.json").exists());
}

#[test]
fn private_profiles_are_pinned_and_never_fall_back_to_starting_an_orb() {
    let server_dir = tempdir().unwrap();
    let dir = server_dir.path();
    let master = tempdir().unwrap();
    let home = master.path();
    let listen = address();
    let path = home.join("master.json");
    ok(server(dir).args(["init", "--host", "build", "--listen", &listen.to_string()]));
    fails(server(dir).arg("init"), "will not overwrite");
    ok(server(dir).arg("check"));
    assert!(!dir.join("state.json").exists());
    let forwarded = home.join("forwarded.json");
    ok(server(dir)
        .args(["profile", "--address", "127.0.0.1:17441"])
        .arg(&forwarded));
    let forward: Value = serde_json::from_slice(&fs::read(forwarded).unwrap()).unwrap();
    assert_eq!(forward["address"], "127.0.0.1:17441");
    ok(server(dir).arg("profile").arg(&path));
    fails(server(dir).arg("profile").arg(&path), "will not overwrite");
    let _daemon = start(dir, listen);
    let status = ok(client(home).arg("--connect").arg(&path).arg("status"));
    assert_eq!(status["thread"], "build/main");
    let mut profile: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let write = |p: &Value| fs::write(&path, p.to_string()).unwrap();
    profile["thread"] = "other/main".into();
    write(&profile);
    fails(
        client(home).arg("--connect").arg(&path).arg("list"),
        "different orb",
    );
    fails(
        client(home).arg("--connect").arg(&path).arg("capabilities"),
        "identity does not match",
    );
    fails(
        client(home)
            .arg("--connect")
            .arg(&path)
            .args(["capabilities", "--profile", "other.json"]),
        "scoped credential",
    );
    profile["control_token"] = "wrong-token-1234567".into();
    write(&profile);
    fails(client(home).arg("--connect").arg(&path).arg("list"), "401");
    profile["address"] = "192.0.2.1:7400".into();
    write(&profile);
    fails(
        client(home).arg("--connect").arg(&path).arg("list"),
        "loopback",
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    fails(
        client(home).arg("--connect").arg(&path).arg("list"),
        "private",
    );
    fails(
        client(home).arg("--connect").arg(&path).arg("serve"),
        "operator commands",
    );
}

#[test]
fn the_daemon_caps_workers_and_uses_its_own_plugin_to_order_waiting_turns() {
    let host = tempdir().unwrap();
    let dir = host.path();
    let master = tempdir().unwrap();
    let home = master.path();
    let listen = address();
    fs::create_dir_all(dir.join("lua/plugins")).unwrap();
    fs::write(
        dir.join("lua/plugins/priority.lua"),
        r#"
        assert(not require and not io and not os and not orb)
        return {priority = function(candidate)
            assert(candidate.manual and candidate.provider == "command")
            assert(not candidate.text and not candidate.control_token)
            if candidate.thread == "runner/main" then return 42 end
            return 0
        end}
    "#,
    )
    .unwrap();
    fs::write(
        dir.join("init.lua"),
        format!(
            r#"
        require("orbmuxd").setup({{
            thread="runner/main", listen="{listen}", control_token="private-runner-operator",
            workspace=".", provider="command", plugins={{"priority"}},
            limits={{concurrent_agents=1}},
            worker={{"python3", "{}/tests/fixtures/lifecycle_worker.py", "{}"}},
        }})
    "#,
            env!("CARGO_MANIFEST_DIR"),
            dir.display()
        ),
    )
    .unwrap();
    ok(server(dir)
        .arg("profile")
        .arg(home.join("orbmux/connection.json")));
    let _runner = start(dir, listen);
    let park = |prompt: &str| {
        let saved = ok(client(home).args([
            "park",
            prompt,
            "--name",
            prompt,
            "--session",
            "runner/tests",
        ]));
        format!("runner/{}", saved["thread_id"].as_str().unwrap())
    };
    ok(client(home).args(["create-session", "runner/tests", "Test queue"]));
    let blocker = park("Wait for release");
    let waiting = park("Run both suites");
    let launches = || fs::read_to_string(dir.join("launches")).unwrap_or_default();
    let wait = |n: usize| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while launches().matches('\n').count() < n {
            assert!(
                Instant::now() < deadline,
                "missing launch {n}: {}",
                launches()
            );
            sleep(Duration::from_millis(25));
        }
    };
    ok(client(home).args(["--thread", &blocker, "send"]));
    wait(1);
    ok(client(home).args(["--thread", &waiting, "send"]));
    ok(client(home).args(["say", "Run both suites"]));
    sleep(Duration::from_millis(400));
    assert_eq!(launches().lines().count(), 1);
    fs::write(dir.join("finish"), "").unwrap();
    wait(3);
    let order: Vec<_> = launches()
        .lines()
        .map(|line| {
            serde_json::from_str::<Value>(line).unwrap()[0]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(order, [blocker, "runner/main".to_owned(), waiting]);
}

#[test]
fn check_rejects_bad_modules_limits_and_plugins_before_opening_a_listener() {
    let host = tempdir().unwrap();
    let dir = host.path();
    fs::create_dir_all(dir.join("lua/plugins")).unwrap();
    fs::write(dir.join("lua/loop.lua"), "return require('loop')").unwrap();
    fs::write(dir.join("lua/plugins/broken.lua"), "return {}").unwrap();
    let init = dir.join("init.lua");
    for (field, error) in [
        ("limits={concurrent_agents=0}", "invalid daemon limits"),
        ("limits={typo=1}", "invalid daemon limits"),
        ("limits=require('loop')", "recursive daemon module"),
        ("limits=require('../file')", "invalid daemon module"),
        ("plugins={'broken'}", "expected a priority function"),
        ("plugins={'../other'}", "invalid or duplicate plugin name"),
        ("theme='light'", "invalid daemon setup"),
    ] {
        fs::write(
            &init,
            format!(
                r#"
            require("orbmuxd").setup({{
                thread="runner/main", listen="127.0.0.1:7441",
                control_token="private-runner-operator", {field}
            }})
        "#
            ),
        )
        .unwrap();
        fails(server(dir).arg("check"), error);
    }
    assert!(!dir.join("state.json").exists());
}
