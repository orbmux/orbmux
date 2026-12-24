//! Run the public guide's acceptance exercise on private loopback orbs.
use super::*;
use tokio::time::timeout;

const PROMPT: &str = "Run both suites";

fn until(mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + WAIT;
    while !ready() {
        assert!(Instant::now() < end, "observation timed out");
        sleep(Duration::from_millis(40));
    }
}

fn rows(orb: &Orb) -> Vec<Value> {
    orb.run(&["threads", "list"])["data"]["threads"]
        .as_array()
        .unwrap()
        .clone()
}

fn scoped(root: &Orb, file: &str, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_orbmux"));
    command
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .args(args)
        .arg("--address")
        .arg(config(root)["listen"].as_str().unwrap())
        .arg("--grant-file")
        .arg(root.dir.join(file));
    command
}

fn sender(root: &Orb, args: &[&str], input: Option<&str>) -> Value {
    let mut child = scoped(root, "sender.json", args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(text) = input {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{args:?}");
    let body: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(!body.to_string().contains(PROMPT));
    body["data"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_integration_acceptance() {
    let [mut root, mut alpha, beta, mut dev] = diamond(None);
    let cfg = config(&root);
    let listen = cfg["listen"].as_str().unwrap();
    let parked = dev.run(&[
        "park",
        "PRIVATE prompt",
        "--session",
        TARGET,
        "--name",
        "PRIVATE title",
    ]);
    let thread = format!("dev/{}", parked["thread_id"].as_str().unwrap());
    let observer = root.run(&[
        "integration",
        "grant",
        "observer",
        "--scope",
        &format!("thread:{thread}"),
    ]);
    fs::write(root.dir.join("observer.json"), observer.to_string()).unwrap();
    let grant = root.run(&[
        "integration",
        "grant",
        "sender",
        "--scope",
        "thread:dev/main",
        "--preset",
        "custom",
        "--allow",
        "queue.manage",
        "--allow",
        "prompts.submit",
    ]);
    fs::write(root.dir.join("sender.json"), grant.to_string()).unwrap();

    // Start the real watcher on a waiting thread. Desktop output is tested
    // separately so this can run on a host without a desktop session.
    dev.run(&["--thread", &thread, "send"]);
    until(|| {
        rows(&root)
            .iter()
            .any(|r| r["thread"] == thread && r["status"] == "waiting_for_you")
    });
    let bin = std::path::Path::new(env!("CARGO_BIN_EXE_orbmux"))
        .parent()
        .unwrap();
    let mut watch = tokio::process::Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/notify_waiting.py"
        ))
        .args(["--dry-run", "--address", listen, "--grant-file"])
        .arg(root.dir.join("observer.json"))
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut alerts = BufReader::new(watch.stdout.take().unwrap()).lines();
    let alert = timeout(WAIT, alerts.next_line())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(alert, format!("{thread} needs approval"));
    alpha.stop();
    assert_eq!(
        wait_for_routes(&root, 1)["selected"],
        json!(["root", "beta", "dev"])
    );
    dev.run(&["--thread", &thread, "rename-thread", "PRIVATE renamed"]);
    until(|| {
        rows(&root)
            .iter()
            .any(|r| r["thread"] == thread && r["thread_name"] == "PRIVATE renamed")
    });
    denied(
        scoped(
            &root,
            "observer.json",
            &["conversation", "--thread", &thread],
        )
        .output()
        .unwrap(),
        4,
    );
    let denied_decision = reqwest::Client::builder()
        .no_proxy()
        .timeout(WAIT)
        .build()
        .unwrap()
        .post(format!("http://{listen}/control/respond"))
        .bearer_auth(observer["token"].as_str().unwrap())
        .json(&json!({"turn_id":"test","id":7,"action":"approve"}))
        .send()
        .await
        .unwrap();
    assert_eq!(denied_decision.status(), 401);
    fs::write(dev.dir.join("finish"), "").unwrap();
    until(|| {
        rows(&root)
            .iter()
            .any(|r| r["thread"] == thread && r["status"] == "failed")
    });
    dev.stop();
    // Separate setup activity from the one launch the sender is about to cause.
    let launches = dev.dir.join("launches");
    fs::rename(&launches, dev.dir.join("setup.log")).unwrap();
    until(|| {
        !rows(&root)
            .iter()
            .any(|r| r["thread"] == TARGET && r["online"] == true)
    });
    let id = Uuid::new_v4().to_string();
    let held = sender(
        &root,
        &[
            "queue",
            "add",
            "--thread",
            TARGET,
            "--operation-id",
            &id,
            "--stdin",
        ],
        Some(PROMPT),
    );
    assert_eq!(held["state"], "held");

    // Observe both real relays on the next boot. Lose only alpha's accepted
    // reply, after the execution worker has actually started.
    root.stop();
    let mut fresh = config(&root);
    fresh["mesh"]["links"] = json!([]);
    save(&root, fresh);
    alpha.start();
    let (tx, rx) = std::sync::mpsc::channel();
    let first = failover::observe_path(&root, &alpha, Some(launches.clone()), tx.clone()).await;
    let second = failover::observe_path(&root, &beta, None, tx).await;
    root.start();
    dev.start();
    wait_for_routes(&root, 2);
    assert_eq!(
        sender(&root, &["queue", "list"], None)["items"],
        json!([held])
    );
    assert!(!launches.exists());
    let review = root.run(&["queue", "show", "--operation-id", &id]);
    assert_eq!(review["data"]["text"], PROMPT);
    let delivered = sender(&root, &["queue", "release", "--operation-id", &id], None);
    assert_eq!(delivered["state"], "delivered");
    let attempts = rx.try_iter().collect::<Vec<_>>();
    assert_eq!(attempts.len(), 2);
    for ((relay, body, receipt), expected) in attempts.iter().zip(["alpha", "beta"]) {
        assert_eq!(relay, expected);
        assert_eq!(
            body,
            &json!({"thread":TARGET,"operation_id":id,"text":PROMPT})
        );
        assert_eq!(receipt["data"]["operation_id"], id);
        assert_eq!(receipt["data"]["state"], "queued");
    }
    until(|| {
        rows(&dev)
            .iter()
            .any(|r| r["thread"] == TARGET && r["status"] == "turn_finished")
    });
    assert_eq!(dev.run(&["status"])["turns"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read_to_string(launches).unwrap().lines().count(), 1);

    // Use a cursor from the new daemon with a real, visible change after it.
    let snapshot = failover::read_events(&root, &["--snapshot"])
        .await
        .remove(0);
    assert_eq!(snapshot["threads"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["threads"][0]["thread"], thread);
    dev.run(&["--thread", &thread, "rename-thread", "PRIVATE replay"]);
    until(|| {
        rows(&root)
            .iter()
            .any(|r| r["thread"] == thread && r["thread_name"] == "PRIVATE replay")
    });
    root.run(&["integration", "revoke", "observer"]);
    let mut replay = tokio::process::Command::from(scoped(
        &root,
        "observer.json",
        &[
            "events",
            "subscribe",
            "--after",
            snapshot["cursor"].as_str().unwrap(),
        ],
    ));
    denied(
        timeout(WAIT, replay.kill_on_drop(true).output())
            .await
            .unwrap()
            .unwrap(),
        3,
    );
    let stopped = timeout(WAIT, watch.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    denied(stopped, 3);
    assert!(
        alerts.next_line().await.unwrap().is_none(),
        "duplicate alert"
    );
    first.abort();
    second.abort();
}
