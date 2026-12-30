mod offline;

use super::*;
use axum::{Json, Router, body::Bytes, extract::State, http::HeaderMap, http::Uri};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    sync::{Arc, Mutex},
};

struct Fake {
    operations: Vec<String>,
    capabilities: Value,
    watch_updates: Value,
    apply_fields: Value,
    drop_response: Option<&'static str>,
    drop_postflight: bool,
    revoking: bool,
    posts: Vec<Value>,
    redirected: bool,
    deny_read: bool,
    revoke_local: Option<(&'static str, Arc<AtomicBool>)>,
}

struct Server {
    _runtime: tokio::runtime::Runtime,
    _temp: tempfile::TempDir,
    profile: PathBuf,
    source: String,
    state: Arc<Mutex<Fake>>,
}

async fn handler(
    State(fake): State<Arc<Mutex<Fake>>>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> axum::response::Response {
    use axum::response::{IntoResponse, Redirect};
    let mut state = fake.lock().unwrap();
    assert!(headers.contains_key(EXPECTED));
    assert!(headers.contains_key("authorization"));
    state.operations.push(uri.path().into());
    if let Some((route, approved)) = &state.revoke_local
        && uri.path() == *route
    {
        approved.store(false, Ordering::Release);
    }
    if state.redirected {
        return Redirect::temporary("/elsewhere").into_response();
    }
    let data = if uri.path() == "/api/v1/capabilities" {
        assert!(body.is_empty());
        state.capabilities.clone()
    } else {
        let input: Value = serde_json::from_slice(&body).unwrap();
        let binding = input["binding"].clone();
        assert_eq!(binding, state.capabilities["plugin_data"]);
        state.posts.push(input);
        if state.deny_read {
            return StatusCode::FORBIDDEN.into_response();
        }
        if state.revoking {
            state.capabilities["plugin_data"]["epoch"] = json!(Uuid::new_v4());
        }
        match uri.path() {
            "/api/v1/plugin-data/apply" => {
                if state.drop_postflight {
                    state.drop_response = Some("/api/v1/capabilities");
                }
                let input = state.posts.last().unwrap();
                let mut reply = json!({
                    "binding":binding, "status":"committed",
                    "revision": input["expected_revision"].as_u64().unwrap() + 1,
                    "operation_id":input["operation_id"], "issued_at":input["issued_at"]
                });
                reply
                    .as_object_mut()
                    .unwrap()
                    .extend(state.apply_fields.as_object().unwrap().clone());
                reply
            }
            "/api/v1/plugin-data/watch" => {
                json!({"binding":binding,"status":"ok","updates":state.watch_updates})
            }
            "/api/v1/plugin-data/get" => {
                json!({"binding":binding,"status":"present","revision":1,"value":"PRIVATE_MARKER"})
            }
            "/api/v1/plugin-data/set" => {
                json!({"binding":binding,"status":"committed","revision":1})
            }
            "/api/v1/plugin-data/delete" => {
                json!({"binding":binding,"status":"conflict","revision":1})
            }
            _ => panic!("unexpected direct route"),
        }
    };
    if state.drop_response == Some(uri.path()) {
        // The authority received the request, but the client never gets a
        // complete response. This forces a transport EOF rather than a 5xx.
        use axum::body::Body;
        let lost = Err::<Bytes, _>(std::io::Error::from(std::io::ErrorKind::ConnectionReset));
        return axum::response::Response::new(Body::from_stream(futures_util::stream::iter([
            lost,
        ])));
    }
    Json(json!({"version":1,"data":data})).into_response()
}

fn server() -> Server {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let listener = runtime
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("direct.json");
    let grant = temp.path().join("grant.json");
    let id = Uuid::new_v4();
    let source = format!("local:{}", Uuid::new_v4());
    let access = json!({"daemon_id":id,"scope":"workspace:Release","workspace_id":Uuid::new_v4(),
        "epoch":Uuid::new_v4(),"source":source,"namespace":"board",
        "expires_at":crate::model::now()+3600});
    let operations = json!(["capabilities.read", "plugin-data.read", "plugin-data.write"]);
    let link = json!({"host":"left","id":id,"address":listener.local_addr().unwrap(),"grant_file":"grant.json"});
    fs::write(&profile, link.to_string()).unwrap();
    let issued = json!({"plugin_data":access,"token":format!("orbint_{}","a".repeat(64)),"operations":operations});
    fs::write(&grant, issued.to_string()).unwrap();
    fs::set_permissions(&grant, fs::Permissions::from_mode(0o600)).unwrap();
    let state = Arc::new(Mutex::new(Fake {
        capabilities: json!({"orb":{"host":"left","id":id},"operations":operations,
            "plugin_data":access,"plugin_operations":["plugin-data.read","plugin-data.write"]}),
        watch_updates: json!([{"key":"theme","status":"present","revision":1,"value":"PRIVATE_MARKER"}]),
        operations: vec![],
        posts: vec![],
        apply_fields: json!({}),
        drop_response: None,
        drop_postflight: false,
        revoking: false,
        redirected: false,
        deny_read: false,
        revoke_local: None,
    }));
    let app = Router::new().fallback(handler).with_state(state.clone());
    runtime.spawn(async move { axum::serve(listener, app).await.unwrap() });
    Server {
        _runtime: runtime,
        _temp: temp,
        profile,
        source,
        state,
    }
}

#[test]
fn watch_validates_cursors_and_requires_explicit_support_before_disclosing_keys() {
    let server = server();
    let client = Client::open(&server.profile, &server.source).unwrap();
    let cursors = BTreeMap::from([("theme".into(), None)]);
    assert_eq!(client.watch(&cursors), Err(UNSUPPORTED));
    assert!(server.state.lock().unwrap().posts.is_empty());
    assert!(client.get("theme").is_ok());
    server.state.lock().unwrap().capabilities["plugin_watch"] = json!(true);
    for invalid in [
        BTreeMap::new(),
        BTreeMap::from([("theme\n".to_string(), None)]),
        BTreeMap::from([("theme".to_string(), Some(backend::MAX_REVISION + 1))]),
        (0..=MAX_WATCH_KEYS)
            .map(|key| (key.to_string(), None))
            .collect(),
    ] {
        assert!(client.watch(&invalid).is_err());
    }
    assert_eq!(server.state.lock().unwrap().posts.len(), 1);
    assert!(matches!(
        client.watch(&cursors).unwrap()["theme"],
        WatchUpdate::Snapshot(Some(Record { revision: 1, .. }))
    ));
    assert_eq!(
        server.state.lock().unwrap().posts[1]["cursors"],
        json!([{"key":"theme","after":null}])
    );
}

#[test]
fn revoked_or_closed_watch_never_delivers_an_in_flight_reply() {
    for cancel in [false, true] {
        let server = server();
        let mut client = Client::open(&server.profile, &server.source).unwrap();
        let live = Arc::new(AtomicBool::new(true));
        client.guard(live.clone());
        {
            let mut fake = server.state.lock().unwrap();
            fake.capabilities["plugin_watch"] = json!(true);
            if cancel {
                fake.revoke_local = Some(("/api/v1/plugin-data/watch", live.clone()));
            } else {
                fake.revoking = true;
            }
        }
        let cursors = BTreeMap::from([("theme".into(), Some(0))]);
        assert_eq!(
            client.watch(&cursors),
            Err(if cancel { EXPIRED } else { MISMATCH })
        );
        live.store(true, Ordering::Release);
        assert!(client.check().is_err());
        assert_eq!(server.state.lock().unwrap().posts.len(), 1);
    }
}

#[test]
fn watch_accepts_all_eight_full_records_and_detects_a_skipped_revision() {
    let server = server();
    let client = Client::open(&server.profile, &server.source).unwrap();
    let cursors = (0..MAX_WATCH_KEYS)
        .map(|key| (key.to_string(), None))
        .collect::<BTreeMap<_, _>>();
    let payload = "x".repeat(16 * 1024 - 2);
    let updates: Vec<_> = cursors
        .keys()
        .map(|key| {
            json!({
                "key":key, "status":"present", "revision":7, "value":payload
            })
        })
        .collect();
    {
        let mut fake = server.state.lock().unwrap();
        fake.capabilities["plugin_watch"] = json!(true);
        fake.watch_updates = json!(updates);
    }
    let batch = client.watch(&cursors).unwrap();
    assert_eq!(batch.len(), MAX_WATCH_KEYS);
    for update in batch.values() {
        assert_eq!(
            update,
            &WatchUpdate::Snapshot(Some(Record {
                revision: 7,
                value: Some(json!(payload)),
            }))
        );
    }
    let cursors = BTreeMap::from([
        ("a".into(), Some(3)),
        ("b".into(), Some(2)),
        ("c".into(), Some(0)),
        ("d".into(), Some(1)),
    ]);
    server.state.lock().unwrap().watch_updates = json!([
        {"key":"b","status":"deleted","revision":3},
        {"key":"a","status":"unchanged","revision":3},
        {"key":"c","status":"present","revision":3,"value":false},
        {"key":"d","status":"gap","revision":3}
    ]);
    let batch = client.watch(&cursors).unwrap();
    assert_eq!(batch["a"], WatchUpdate::Unchanged);
    assert_eq!(
        batch["b"],
        WatchUpdate::Snapshot(Some(Record {
            revision: 3,
            value: None
        }))
    );
    assert_eq!(batch["c"], WatchUpdate::Gap);
    assert_eq!(batch["d"], WatchUpdate::Gap);
}

#[test]
fn malformed_watch_batches_never_publish_the_valid_prefix() {
    let server = server();
    server.state.lock().unwrap().capabilities["plugin_watch"] = json!(true);
    let cursors = BTreeMap::from([("a".into(), None), ("b".into(), None)]);
    let first = json!({"key":"a","status":"missing","revision":0});
    for invalid in [
        first.clone(),
        json!({"key":"other","status":"missing","revision":0}),
        json!({"key":"b","status":"unchanged","revision":0}),
        json!({"key":"b","status":"gap","revision":5}),
        json!({"key":"b","status":"deleted","revision":2,"value":"private"}),
        json!({"key":"b","status":"present","revision":1,"value":"x".repeat(16 * 1024)}),
        json!({"key":"b","status":"deleted","revision":backend::MAX_REVISION+1}),
    ] {
        let client = Client::open(&server.profile, &server.source).unwrap();
        server.state.lock().unwrap().watch_updates = json!([first, invalid]);
        assert_eq!(client.watch(&cursors), Err(PROTOCOL));
        assert!(client.validate_local().is_err());
    }
}

#[test]
fn old_or_mismatched_destination_never_receives_plugin_data_or_redirects() {
    let server = server();
    let old = server.state.lock().unwrap().capabilities.clone();
    let open = || Client::open(&server.profile, &server.source).err().unwrap();
    for (field, expected) in [
        ("plugin_operations", UNSUPPORTED),
        ("plugin_data", MISMATCH),
        ("orb", MISMATCH),
    ] {
        let mut capabilities = old.clone();
        capabilities.as_object_mut().unwrap().remove(field);
        server.state.lock().unwrap().capabilities = capabilities;
        assert_eq!(open(), expected);
    }
    let mut wrong = old.clone();
    wrong["orb"]["id"] = json!(Uuid::new_v4());
    server.state.lock().unwrap().capabilities = wrong;
    assert_eq!(open(), MISMATCH);
    server.state.lock().unwrap().redirected = true;
    open();
    let state = server.state.lock().unwrap();
    assert_eq!(state.operations, vec!["/api/v1/capabilities"; 5]);
    assert!(state.posts.is_empty());
}

#[test]
fn write_loss_keeps_reads_but_never_restores_unreviewed_write_authority() {
    let server = server();
    let client = Client::open(&server.profile, &server.source).unwrap();
    assert!(client.review().writable);
    let write = || client.commit("theme", Some(json!(false)), 0);
    assert!(matches!(
        write().unwrap(),
        Change::Committed(Record { revision: 1, .. })
    ));
    assert!(matches!(
        client.commit("theme", None, 0).unwrap(),
        Change::Conflict(1)
    ));
    server.state.lock().unwrap().capabilities["operations"] =
        json!(["capabilities.read", "plugin-data.read"]);
    assert!(write().is_err());
    assert!(!client.check().unwrap());
    assert_eq!(
        client.get("theme").unwrap().unwrap().value,
        Some(json!("PRIVATE_MARKER"))
    );
    server.state.lock().unwrap().capabilities["operations"] =
        json!(["capabilities.read", "plugin-data.read", "plugin-data.write"]);
    assert!(write().is_err());
    assert_eq!(server.state.lock().unwrap().posts.len(), 3);
}

#[test]
fn revoke_during_read_discards_returned_value_and_retires_handle() {
    let server = server();
    let client = Client::open(&server.profile, &server.source).unwrap();
    let original = server.state.lock().unwrap().capabilities.clone();
    server.state.lock().unwrap().revoking = true;
    assert!(!client.get("theme").unwrap_err().contains("PRIVATE_MARKER"));
    server.state.lock().unwrap().capabilities = original;
    assert!(client.check().is_err());
    assert!(client.get("theme").is_err());
    assert_eq!(server.state.lock().unwrap().posts.len(), 1);
}

#[test]
fn a_denied_read_retires_even_if_discovery_still_claims_read() {
    let server = server();
    let client = Client::open(&server.profile, &server.source).unwrap();
    server.state.lock().unwrap().deny_read = true;
    assert_eq!(client.get("theme").err(), Some(EXPIRED));
    server.state.lock().unwrap().deny_read = false;
    assert!(client.check().is_err());
    assert!(client.commit("theme", Some(json!(true)), 1).is_err());
    assert_eq!(server.state.lock().unwrap().posts.len(), 1);
}

#[test]
fn source_loss_during_preflight_or_read_retires_without_writing_or_publishing() {
    for route in ["/api/v1/capabilities", "/api/v1/plugin-data/get"] {
        let server = server();
        let mut client = Client::open(&server.profile, &server.source).unwrap();
        let approved = Arc::new(AtomicBool::new(true));
        server.state.lock().unwrap().revoke_local = Some((route, approved.clone()));
        let source = approved.clone();
        client.review_source(move || source.load(Ordering::Acquire));
        if route == "/api/v1/capabilities" {
            assert!(client.commit("theme", Some(json!(true)), 0).is_err());
            assert!(server.state.lock().unwrap().posts.is_empty());
        } else {
            assert!(!client.get("theme").unwrap_err().contains("PRIVATE_MARKER"));
            assert_eq!(server.state.lock().unwrap().posts.len(), 1);
        }
        assert!(!approved.load(Ordering::Acquire));
        approved.store(true, Ordering::Release);
        server.state.lock().unwrap().revoke_local = None;
        assert!(client.check().is_err());
    }
}

#[test]
fn bad_grants_and_source_mismatch_fail_before_network_and_replacement_retires() {
    let server = server();
    let grant = server.profile.with_file_name("grant.json");
    assert!(Client::open(&server.profile, "other").is_err());
    fs::set_permissions(&grant, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(Client::open(&server.profile, &server.source).is_err());
    assert!(server.state.lock().unwrap().operations.is_empty());
    fs::set_permissions(&grant, fs::Permissions::from_mode(0o600)).unwrap();
    let client = Client::open(&server.profile, &server.source).unwrap();
    let replacement = grant.with_extension("temp");
    fs::copy(&grant, &replacement).unwrap();
    fs::rename(replacement, grant).unwrap();
    assert!(client.get("private").is_err());
    assert_eq!(server.state.lock().unwrap().operations.len(), 1);
}

#[test]
fn expired_mixed_and_recycled_workspace_grants_cannot_read_or_write() {
    let server = server();
    let grant = server.profile.with_file_name("grant.json");
    let original: Value = serde_json::from_slice(&fs::read(&grant).unwrap()).unwrap();
    let open = || Client::open(&server.profile, &server.source);
    let mut expired = original.clone();
    expired["plugin_data"]["expires_at"] = json!(crate::model::now());
    fs::write(&grant, expired.to_string()).unwrap();
    assert_eq!(open().err(), Some(EXPIRED));
    let mut mixed = original.clone();
    mixed["operations"] = json!(["capabilities.read", "threads.list", "plugin-data.read"]);
    fs::write(&grant, mixed.to_string()).unwrap();
    assert_eq!(open().err(), Some(INVALID_PROFILE));
    assert!(server.state.lock().unwrap().operations.is_empty());

    fs::write(&grant, original.to_string()).unwrap();
    let client = open().unwrap();
    assert_eq!(client.review().workspace.as_deref(), Some("Release"));
    server.state.lock().unwrap().capabilities["plugin_data"]["workspace_id"] =
        json!(Uuid::new_v4());
    assert_eq!(client.get("theme").err(), Some(MISMATCH));
    assert!(client.commit("theme", Some(json!(true)), 0).is_err());
    assert!(server.state.lock().unwrap().posts.is_empty());
}

#[test]
fn no_payload_after_support_loss_or_local_cancellation() {
    let server = server();
    let mut closed = Client::open(&server.profile, &server.source).unwrap();
    let writing = Client::open(&server.profile, &server.source).unwrap();
    let live = Arc::new(AtomicBool::new(true));
    closed.guard(live.clone());
    live.store(false, Ordering::Release);
    assert!(closed.commit("marker", Some(json!(true)), 0).is_err());
    assert_eq!(server.state.lock().unwrap().operations.len(), 2);
    server.state.lock().unwrap().capabilities["plugin_operations"] = json!(["plugin-data.read"]);
    assert_eq!(
        writing.commit("marker", Some(json!(true)), 0).err(),
        Some(UNSUPPORTED)
    );
    assert!(server.state.lock().unwrap().posts.is_empty());
}

#[test]
fn read_only_review_cannot_upgrade_and_profile_rotation_invalidates_it() {
    let server = server();
    let grant = server.profile.with_file_name("grant.json");
    let mut json: Value = serde_json::from_slice(&fs::read(&grant).unwrap()).unwrap();
    json["operations"] = json!(["capabilities.read", "plugin-data.read"]);
    fs::write(&grant, json.to_string()).unwrap();
    let original = Client::open(&server.profile, &server.source).unwrap();
    assert!(!original.review().writable);
    assert!(original.commit("theme", None, 0).is_err());
    let replacement = server.profile.with_extension("temp");
    fs::copy(&server.profile, &replacement).unwrap();
    fs::rename(replacement, &server.profile).unwrap();
    let next = Client::open(&server.profile, &server.source).unwrap();
    assert!(original.review() != next.review());
    assert!(original.get("theme").is_err());
    assert!(server.state.lock().unwrap().posts.is_empty());
}
