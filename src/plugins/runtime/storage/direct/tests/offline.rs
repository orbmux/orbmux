use super::*;
use crate::model::now;

fn enable(server: &Server) {
    let mut state = server.state.lock().unwrap();
    state.capabilities["plugin_receipts"] = json!(true);
    state.capabilities["plugin_watch"] = json!(true);
}

#[test]
fn loading_a_profile_is_local_and_stamp_tracks_path_and_both_files() {
    let server = server();
    let load = |path: &Path| Client::load(path, &server.source).unwrap();
    let client = load(&server.profile);
    assert!(!client.receipts());
    let stamp = client.stamp();
    assert_eq!(stamp.len(), 64);
    assert!(stamp.bytes().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(stamp, load(&server.profile).stamp());
    let other = server.profile.with_file_name("other.json");
    fs::hard_link(&server.profile, &other).unwrap();
    assert_ne!(stamp, load(&other).stamp());
    let grant = server.profile.with_file_name("grant.json");
    let mut previous = stamp;
    for file in [&server.profile, &grant] {
        let temp = file.with_extension("tmp");
        fs::copy(file, &temp).unwrap();
        fs::rename(&temp, file).unwrap();
        let next = load(&server.profile).stamp();
        assert_ne!(previous, next);
        previous = next;
    }
    assert_eq!(client.validate_local(), Err(MISMATCH));
    assert!(server.state.lock().unwrap().operations.is_empty());
}

#[test]
fn connection_refused_is_retryable_and_local_approval_still_required() {
    let Server {
        _runtime,
        profile,
        source,
        _temp,
        ..
    } = server();
    drop(_runtime);
    let mut client = Client::load(&profile, &source).unwrap();
    assert_eq!(client.check(), Err(OFFLINE));
    assert_eq!(client.get("card"), Err(OFFLINE));
    assert_eq!(
        client.watch(&BTreeMap::from([("card".into(), None)])),
        Err(OFFLINE)
    );
    assert_eq!(
        client.apply("card", None, 0, Uuid::new_v4(), now()).err(),
        Some(OFFLINE)
    );
    assert!(!client.receipts());
    client.validate_local().unwrap();
    client.review_source(|| false);
    assert!(matches!(client.check(), Err(e) if e != OFFLINE));
    client.review_source(|| true);
    assert!(client.validate_local().is_err());
}

#[test]
fn lost_receipt_retries_the_exact_mutation_without_following_normal_set_or_delete() {
    let server = server();
    enable(&server);
    let operation = Uuid::new_v4();
    let issued = now();
    let first = Client::open(&server.profile, &server.source).unwrap();
    assert!(first.receipts());
    server.state.lock().unwrap().drop_response = Some("/api/v1/plugin-data/apply");
    let apply = |client: &Client| client.apply("card", Some(json!(false)), 3, operation, issued);
    assert_eq!(apply(&first).err(), Some(OFFLINE));
    first.validate_local().unwrap();
    assert!(first.receipts());
    server.state.lock().unwrap().drop_response = None;
    let second = Client::open(&server.profile, &server.source).unwrap();
    assert_eq!(first.stamp(), second.stamp());
    assert!(matches!(
        apply(&second),
        Ok(Change::Committed(Record {
            revision: 4,
            value: Some(Value::Bool(false))
        }))
    ));
    assert!(matches!(
        second.apply("card", None, 4, Uuid::new_v4(), issued),
        Ok(Change::Committed(Record {
            revision: 5,
            value: None
        }))
    ));
    let fake = server.state.lock().unwrap();
    assert_eq!(fake.posts.len(), 3);
    assert_eq!(fake.posts[0], fake.posts[1]);
    assert_eq!(
        fake.posts[0],
        json!({
            "binding":first.binding(),"key":"card","value":false,
            "expected_revision":3,"operation_id":operation,"issued_at":issued,
        })
    );
    assert!(fake.posts[2].get("value").is_none());
    assert!(
        fake.operations
            .iter()
            .all(|p| p == "/api/v1/capabilities" || p == "/api/v1/plugin-data/apply")
    );
}

#[test]
fn only_transport_loss_can_fall_back_to_the_offline_queue() {
    let server = server();
    enable(&server);
    let client = Client::open(&server.profile, &server.source).unwrap();
    let cursors = BTreeMap::from([("theme".into(), None)]);
    let lose = |route| server.state.lock().unwrap().drop_response = Some(route);
    lose("/api/v1/plugin-data/watch");
    assert_eq!(client.watch(&cursors), Err(OFFLINE));
    lose("/api/v1/plugin-data/get");
    assert_eq!(client.get("theme"), Err(OFFLINE));
    lose("/api/v1/capabilities");
    assert_eq!(client.check(), Err(OFFLINE));
    server.state.lock().unwrap().drop_response = None;
    assert!(client.check().unwrap());
    assert!(client.get("theme").is_ok());
    server.state.lock().unwrap().deny_read = true;
    assert_eq!(client.get("theme"), Err(EXPIRED));
    assert!(client.validate_local().is_err());
}

#[test]
fn denial_after_dispatch_beats_a_lost_receipt() {
    let server = server();
    enable(&server);
    let client = Client::open(&server.profile, &server.source).unwrap();
    {
        let mut state = server.state.lock().unwrap();
        state.drop_response = Some("/api/v1/plugin-data/apply");
        state.revoking = true;
    }
    assert_eq!(
        client.apply("theme", None, 0, Uuid::new_v4(), now()).err(),
        Some(MISMATCH)
    );
    assert!(client.validate_local().is_err());
}

#[test]
fn apply_checks_capability_echo_and_revision_before_accepting_a_receipt() {
    let server = server();
    let open = || Client::open(&server.profile, &server.source).unwrap();
    let apply = |client: &Client| client.apply("theme", None, 3, Uuid::new_v4(), now());
    assert_eq!(apply(&open()).err(), Some(UNSUPPORTED));
    enable(&server);
    let client = open();
    for (id, value) in [(Uuid::nil(), None), (Uuid::new_v4(), Some(Value::Null))] {
        assert!(client.apply("theme", value, 3, id, now()).is_err());
    }
    assert!(server.state.lock().unwrap().posts.is_empty());
    let reply = |fields| server.state.lock().unwrap().apply_fields = fields;
    for fields in [
        json!({"operation_id":Uuid::new_v4()}),
        json!({"issued_at":1}),
        json!({"revision":3}),
        json!({"status":"conflict","revision":3}),
        json!({"status":"rejected","revision":5}),
        json!({"value":true}),
        json!({"status":"unknown"}),
        json!({"status":"unavailable","revision":0}),
        json!({"binding":null}),
    ] {
        reply(fields);
        assert!(matches!(apply(&open()),Err(e) if e!=OFFLINE));
    }
    for status in ["mismatch", "expired"] {
        reply(json!({"status":status,"revision":0}));
        assert!(matches!(apply(&client), Ok(Change::Uncertain)));
    }
    reply(json!({"status":"rejected","revision":0}));
    assert!(matches!(apply(&client), Ok(Change::Rejected)));
    reply(json!({"status":"conflict","revision":7}));
    assert!(matches!(apply(&client), Ok(Change::Conflict(7))));
    server.state.lock().unwrap().capabilities["operations"] =
        json!(["capabilities.read", "plugin-data.read"]);
    assert_eq!(apply(&client).err(), Some(READ_ONLY));
    assert!(!client.check().unwrap());
}

// Serve one raw discovery response. Axum would repair malformed HTTP, so
// exercise reqwest's actual transport error paths over a private socket.
fn raw_probe(server: &Server, response: Option<&'static [u8]>) -> Client {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = server
        ._runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let mut profile: Value = serde_json::from_slice(&fs::read(&server.profile).unwrap()).unwrap();
    profile["address"] = json!(listener.local_addr().unwrap());
    fs::write(&server.profile, profile.to_string()).unwrap();
    server._runtime.spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = [0u8; 2048];
        let mut n = 0;
        while !bytes[..n].windows(4).any(|s| s == b"\r\n\r\n") {
            let count = socket.read(&mut bytes[n..]).await.unwrap();
            assert!(count > 0);
            n += count;
        }
        if let Some(response) = response {
            socket.write_all(response).await.unwrap();
        } else {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
    Client::load(&server.profile, &server.source).unwrap()
}

#[test]
fn http_errors_and_invalid_http_never_grant_offline_access() {
    let server = server();
    for response in [
        &b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n"[..],
        b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nbad",
        b"this is not HTTP\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: invalid\r\n\r\n",
    ] {
        let client = raw_probe(&server, Some(response));
        assert!(matches!(client.check(),Err(err) if err!=OFFLINE));
        assert!(client.validate_local().is_err());
    }
}

#[test]
fn timeout_and_early_eof_without_a_response_are_transient() {
    let server = server();
    for response in [
        None,
        Some(&b""[..]),
        Some(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n{}"),
    ] {
        let client = raw_probe(&server, response);
        assert_eq!(client.check(), Err(OFFLINE));
        assert!(client.validate_local().is_ok());
    }
}

#[test]
fn postflight_disconnect_cannot_turn_a_refusal_into_an_automatic_resend() {
    for status in ["mismatch", "expired", "rejected", "conflict", "committed"] {
        let server = server();
        enable(&server);
        let client = Client::open(&server.profile, &server.source).unwrap();
        {
            let mut state = server.state.lock().unwrap();
            state.drop_postflight = true;
            if status != "committed" {
                state.apply_fields = json!({"status":status,"revision":0});
            }
        }
        let result = client.apply("theme", None, 2, Uuid::new_v4(), now());
        if status == "committed" {
            // Confirmation requires reauthentication and the same operation ID.
            assert_eq!(result.err(), Some(OFFLINE));
        } else {
            assert!(matches!(result, Ok(Change::Uncertain)), "{status}");
        }
        assert_eq!(server.state.lock().unwrap().posts.len(), 1);
    }
}

#[test]
fn local_disapproval_wins_even_during_connection_loss() {
    let server = server();
    enable(&server);
    let mut client = Client::open(&server.profile, &server.source).unwrap();
    let live = Arc::new(AtomicBool::new(true));
    client.guard(live.clone());
    {
        let mut state = server.state.lock().unwrap();
        state.revoke_local = Some(("/api/v1/plugin-data/apply", live.clone()));
        state.drop_response = Some("/api/v1/plugin-data/apply");
    }
    assert_eq!(
        client.apply("theme", None, 0, Uuid::new_v4(), now()).err(),
        Some(EXPIRED)
    );
    live.store(true, Ordering::Release);
    assert!(client.validate_local().is_err());
}
