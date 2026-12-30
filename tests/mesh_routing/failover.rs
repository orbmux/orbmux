use super::*;
use reqwest::{Client, Response};

const PROMPT: &str = "Run both suites";

async fn submit(root: &Orb, id: Uuid) -> Response {
    let cfg = config(root);
    Client::builder()
        .no_proxy()
        .timeout(WAIT)
        .build()
        .unwrap()
        .post(format!(
            "http://{}/api/v1/submit",
            cfg["listen"].as_str().unwrap()
        ))
        .bearer_auth(cfg["control_token"].as_str().unwrap())
        .json(&json!({"thread": TARGET, "text": PROMPT, "operation_id": id}))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn operation_id_never_bypasses_a_denial_on_the_preferred_path() {
    for issuer in ["alpha", "dev"] {
        let [root, _alpha, _beta, dev] = diamond(Some(issuer));
        let reply = submit(&root, Uuid::new_v4()).await;
        assert_eq!(reply.status(), 403);
        if issuer == "alpha" {
            let state = fs::read_to_string(root.dir.join("state.json")).unwrap();
            assert!(
                !state.contains("prompt_operations"),
                "a refused preflight wrote a permanent binding"
            );
        }
        assert_eq!(
            reply.json::<Value>().await.unwrap()["error"]["code"],
            "forbidden"
        );
        assert!(!dev.dir.join("launches").exists());
    }
}

// Observe each relay's real request and receipt. Drop only the response
// from alpha after the destination worker has started.
pub(super) async fn observe_path(
    root: &Orb,
    relay: &Orb,
    lose_reply_after: Option<std::path::PathBuf>,
    attempts: std::sync::mpsc::Sender<(String, Value, Value)>,
) -> tokio::task::JoinHandle<std::io::Result<()>> {
    use axum::{
        Router,
        body::{Body, Bytes},
        http::{HeaderMap, StatusCode, Uri},
        response::IntoResponse,
    };
    use futures_util::stream;

    let mut edge = link(root, relay, "orb", true);
    let name = edge["host"].as_str().unwrap().to_owned();
    let base = format!("http://{}", edge["address"].as_str().unwrap());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    edge["address"] = json!(listener.local_addr().unwrap());
    let mut cfg = config(root);
    cfg["mesh"]["links"].as_array_mut().unwrap().push(edge);
    save(root, cfg);

    let http = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let app = Router::new().fallback(move |uri: Uri, headers: HeaderMap, body: Bytes| {
        let request = match uri.path() {
            "/api/v1/capabilities" => http.get(format!("{base}/api/v1/capabilities")),
            "/api/v1/mesh" => http.get(format!("{base}/api/v1/mesh")),
            "/api/v1/submit" => http
                .post(format!("{base}/api/v1/submit"))
                .body(body.clone()),
            unexpected => panic!("unexpected operation {unexpected}"),
        };
        let name = name.clone();
        let attempts = attempts.clone();
        let lose = lose_reply_after.clone();
        async move {
            let response = request.headers(headers).send().await.unwrap();
            let status = response.status();
            let result = response.bytes().await.unwrap();
            if uri.path() == "/api/v1/submit" {
                attempts
                    .send((
                        name,
                        serde_json::from_slice(&body).unwrap(),
                        serde_json::from_slice(&result).unwrap(),
                    ))
                    .unwrap();
                if let Some(launches) = lose
                    && status == StatusCode::OK
                {
                    tokio::time::timeout(WAIT, async {
                        while !fs::read_to_string(&launches).is_ok_and(|s| !s.is_empty()) {
                            tokio::time::sleep(Duration::from_millis(10)).await;
                        }
                    })
                    .await
                    .expect("execution orb never launched the worker");
                    return Body::from_stream(stream::once(async {
                        Err::<Bytes, _>(std::io::Error::from(std::io::ErrorKind::ConnectionReset))
                    }))
                    .into_response();
                }
            }
            // Stopping the listener must also retire pooled discovery connections.
            (
                status,
                [
                    ("content-type", "application/json"),
                    ("connection", "close"),
                ],
                result,
            )
                .into_response()
        }
    });
    tokio::spawn(axum::serve(listener, app).into_future())
}

pub(super) async fn read_events(root: &Orb, args: &[&str]) -> Vec<Value> {
    let mut child = tokio::process::Command::from(root.command())
        .args([
            "events",
            "subscribe",
            "--address",
            config(root)["listen"].as_str().unwrap(),
            "--grant-file",
        ])
        .arg(root.dir.join("observer.json"))
        .args(args)
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let events = tokio::time::timeout(WAIT, async {
        let mut events = Vec::new();
        loop {
            let line = lines
                .next_line()
                .await
                .unwrap()
                .expect("ended event stream");
            assert!(!line.contains(PROMPT));
            let record: Value = serde_json::from_str(&line).unwrap();
            let data = &record["data"];
            events.push(data.clone());
            if data["kind"] == "snapshot" || data["row"]["status"] == "turn_finished" {
                return events;
            }
        }
    })
    .await
    .expect("missing remote event");
    child.kill().await.unwrap();
    events
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lost_accepted_reply_reconciles_through_beta_and_resumes_the_scoped_stream() {
    let [mut root, mut alpha, mut beta, mut dev] =
        [orb("root"), orb("alpha"), orb("beta"), orb("dev")];
    let launches = dev.dir.join("launches");
    connect(&alpha, &dev, "orb", true);
    connect(&beta, &dev, "orb", true);
    let (attempts, received) = std::sync::mpsc::channel();
    let first = observe_path(&root, &alpha, Some(launches.clone()), attempts.clone()).await;
    let second = observe_path(&root, &beta, None, attempts).await;
    for orb in [&mut dev, &mut alpha, &mut beta, &mut root] {
        orb.start();
    }
    assert_eq!(
        wait_for_routes(&root, 2)["selected"],
        json!(["root", "alpha", "dev"])
    );

    let grant = root.run(&[
        "integration",
        "grant",
        "observer",
        "--scope",
        "thread:dev/main",
    ]);
    fs::write(root.dir.join("observer.json"), grant.to_string()).unwrap();
    let before = read_events(&root, &["--snapshot"]).await.remove(0);
    assert_eq!(before["threads"].as_array().unwrap().len(), 1);
    assert_eq!(before["threads"][0]["thread"], TARGET);
    assert_eq!(before["threads"][0]["status"], "parked");

    let id = Uuid::new_v4();
    let reply = submit(&root, id).await;
    assert_eq!(reply.status(), 200);
    let receipt = reply.json::<Value>().await.unwrap();
    assert_eq!(
        receipt,
        json!({"version":1,"data":{"thread":TARGET,"state":"queued","operation_id":id}})
    );
    let body = json!({"thread":TARGET,"text":PROMPT,"operation_id":id});
    assert_eq!(
        received.try_iter().collect::<Vec<_>>(),
        [
            ("alpha".into(), body.clone(), receipt.clone()),
            ("beta".into(), body, receipt.clone())
        ]
    );
    first.abort();
    assert_eq!(
        wait_for_routes(&root, 1)["selected"],
        json!(["root", "beta", "dev"])
    );

    let resume = ["--after", before["cursor"].as_str().unwrap()];
    let after = read_events(&root, &resume).await;
    assert_eq!(after[0]["kind"], "ready");
    assert_eq!(after[0]["cursor"], before["cursor"]);
    assert_eq!(after, read_events(&root, &resume).await);
    for change in &after[1..] {
        assert_eq!(change["thread"], TARGET);
        assert_ne!(change["kind"], "thread.created");
        assert_ne!(change["kind"], "thread.removed");
        assert_ne!(change["cursor"], before["cursor"]);
    }
    let final_rows = read_events(&root, &["--snapshot"]).await.remove(0);
    assert_eq!(final_rows["threads"], json!([after.last().unwrap()["row"]]));
    // Reconcile on a new direct connection after execution has finished.
    // This uses the destination operator instead of either relay's grant.
    let before_retry = fs::read(dev.dir.join("state.json")).unwrap();
    let direct = submit(&dev, id).await;
    assert_eq!(direct.status(), 200);
    assert_eq!(direct.json::<Value>().await.unwrap(), receipt);
    assert_eq!(fs::read(dev.dir.join("state.json")).unwrap(), before_retry);
    assert_eq!(dev.run(&["status"])["turns"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read_to_string(launches).unwrap().lines().count(), 1);
    let history = dev.run(&["conversation"]);
    assert_eq!(history["data"]["messages"].as_array().unwrap().len(), 2);
    assert_eq!(history["data"]["messages"][0]["text"], PROMPT);
    second.abort();
}

#[tokio::test]
async fn restarted_ingress_cannot_rebind_an_id_to_another_orb_at_the_same_address() {
    let (mut root, mut original, mut replacement) = (orb("root"), orb("dev"), orb("dev"));
    connect(&root, &original, "thread:dev/main", true);
    original.start();
    root.start();
    let first = wait_for_routes(&root, 1);
    let id = Uuid::new_v4();
    assert_eq!(submit(&root, id).await.status(), 200);
    root.stop();
    assert!(
        !fs::read_to_string(root.dir.join("state.json"))
            .unwrap()
            .contains(PROMPT)
    );

    let mut cfg = config(&root);
    cfg["mesh"]["links"][0] = link(&root, &replacement, "thread:dev/main", true);
    save(&root, cfg);
    replacement.start();
    root.start();
    let second = wait_for_routes(&root, 1);
    assert_eq!(first["host"], second["host"]);
    assert_ne!(first["id"], second["id"]);
    let retry = submit(&root, id).await;
    assert_eq!(retry.status(), 409);
    assert_eq!(
        retry.json::<Value>().await.unwrap()["error"]["code"],
        "operation_conflict"
    );
    assert!(!replacement.dir.join("launches").exists());
    assert!(
        replacement.run(&["status"])["turns"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

// Each simulated relay sees the same destination. Only a transport loss
// or an explicit retryable route failure may reach the second one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn malformed_or_unsupported_replies_stop_and_retryable_errors_try_only_one_alternate() {
    use axum::{
        Json, Router,
        http::StatusCode,
        routing::{get, post},
    };
    use std::sync::{Arc, Mutex};

    let mut root = orb("root");
    let dev = orb("dev");
    let target = json!({"host":"dev","id":config(&dev)["mesh"]["id"]});
    let relays = [orb("alpha"), orb("beta"), orb("gamma")];
    let (observed, requests) = std::sync::mpsc::channel();
    let mode = Arc::new(Mutex::new("unsupported"));
    let mut servers = Vec::new();
    for relay in &relays {
        connect(&root, relay, "orb", true);
        let cfg = config(relay);
        let name = cfg["thread"]
            .as_str()
            .unwrap()
            .split_once('/')
            .unwrap()
            .0
            .to_owned();
        let source = json!({"host":name,"id":cfg["mesh"]["id"]});
        let ad = json!({"version":1,"data":{"source":source,"destinations":[{
            "path":[source,target],"rows":[{"thread":TARGET,"session":TARGET,"online":true,
                "thread_name":"main","provider":null,"pending_request":null,"status":"parked"}]
        }]}});
        let listener = tokio::net::TcpListener::bind(cfg["listen"].as_str().unwrap())
            .await
            .unwrap();
        let caps_mode = mode.clone();
        let reply_mode = mode.clone();
        let log = observed.clone();
        let capabilities = move || async move {
            let mut caps = json!({"version":1,"data":{"orb":source,
                "operations":["capabilities.read","routes.read","threads.list","prompts.submit"]}});
            if *caps_mode.lock().unwrap() != "unsupported" {
                caps["data"]["prompt_operation_ids"] = json!(true);
            }
            Json(caps)
        };
        let submit = move |Json(body): Json<Value>| async move {
            use axum::{
                body::{Body, Bytes},
                response::IntoResponse,
            };
            log.send((name, body["operation_id"].clone())).unwrap();
            let mut error = json!({"code":"route_unavailable","message":"PRIVATE"});
            match *reply_mode.lock().unwrap() {
                "unsupported" => panic!("sent a keyed prompt to an old peer"),
                "missing message" => {
                    error.as_object_mut().unwrap().remove("message");
                }
                "stale" => {
                    error["retryable"] = json!(false);
                }
                "slow conflict" => {
                    // A known conflict remains terminal even if reading its
                    // error description would exceed the attempt deadline.
                    let body = Body::from_stream(futures_util::stream::pending::<
                        std::io::Result<Bytes>,
                    >());
                    return (StatusCode::CONFLICT, body).into_response();
                }
                "bad receipt" => {
                    return Json(json!({"version":1,"data":{
                        "thread":TARGET,"state":"queued","operation_id":Uuid::new_v4()
                    }}))
                    .into_response();
                }
                _ => {}
            }
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"version":1,"error":error})),
            )
                .into_response()
        };
        let app = Router::new()
            .route("/api/v1/mesh", get(move || async move { Json(ad) }))
            .route("/api/v1/capabilities", get(capabilities))
            .route("/api/v1/submit", post(submit));
        servers.push(tokio::spawn(axum::serve(listener, app).into_future()));
    }
    root.start();
    wait_for_routes(&root, 3);
    for (response, expected) in [
        ("unsupported", vec![]),
        ("bad receipt", vec!["alpha"]),
        ("stale", vec!["alpha"]),
        ("retryable", vec!["alpha", "beta"]),
        ("slow conflict", vec!["alpha"]),
        ("missing message", vec!["alpha"]),
    ] {
        *mode.lock().unwrap() = response;
        let id = Uuid::new_v4();
        let reply = submit(&root, id).await;
        assert_eq!(reply.status(), 503);
        let value = reply.json::<Value>().await.unwrap();
        assert_eq!(value["error"]["code"], "route_unavailable");
        assert!(!value.to_string().contains("PRIVATE"));
        assert_eq!(
            requests.try_iter().collect::<Vec<_>>(),
            expected
                .iter()
                .map(|name| (name.to_string(), json!(id)))
                .collect::<Vec<_>>(),
            "{response}"
        );
    }
    for server in servers {
        server.abort();
    }
}
