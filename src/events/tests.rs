use super::*;
use crate::{config::Config, mesh::Node, store::Store};
use serde_json::json;

fn fixture() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let mut config: Config = serde_json::from_value(json!({
        "thread":"dev/main","listen":"127.0.0.1:8800","control_token":"unused",
        "workspace":dir.path()
    }))
    .unwrap();
    config.directory = dir.path().into();
    let store = Store::open(&config).unwrap();
    (dir, store)
}

#[test]
fn a_private_draft_and_a_failed_checkpoint_leave_no_trace() {
    let (dir, mut store) = fixture();
    let original = store.events.snapshot().unwrap();
    let wakeup = store.events.watch();
    store
        .edit_thread("dev/main", |state| {
            state.draft = Some("PRIVATE".into());
            Ok(())
        })
        .unwrap();
    std::fs::create_dir(dir.path().join("state.json.tmp")).unwrap();
    assert!(store.edit(|c| c.rename_thread("dev/main", "Lost")).is_err());
    assert!(
        store
            .edit_thread("dev/main", |state| {
                state.archived = true;
                Ok(())
            })
            .is_err()
    );
    assert!(!wakeup.has_changed().unwrap());
    assert_eq!(store.events.start(None).unwrap(), original.cursor);
    assert_eq!(
        store.events.snapshot().unwrap().rows["dev/main"]
            .row
            .thread_name,
        "main"
    );
}

#[test]
fn oldest_replay_position_survives_exactly_the_retention_window() {
    let (_dir, store) = fixture();
    let mut catalog = store.data.clone();
    let events = &store.events;
    let mut start = events.start(None).unwrap();
    let rename = |catalog: &mut Catalog, i| {
        catalog
            .rename_thread("dev/main", &format!("name-{i}"))
            .unwrap();
        events.catalog(catalog);
    };
    rename(&mut catalog, 0);
    let mut first = events.start(None).unwrap();
    let mut resume = start;
    for i in 1..RETAINED {
        rename(&mut catalog, i);
    }
    let head = events.start(None).unwrap();
    assert_eq!(events.start(Some(start)), Ok(start));
    assert_eq!(
        events
            .next(&mut resume, head, |_, _, _| true)
            .unwrap()
            .unwrap()
            .cursor,
        first
    );
    rename(&mut catalog, RETAINED);
    assert_eq!(events.start(Some(start)), Err(Gap::Expired));
    assert!(matches!(
        events.next(&mut start, head, |_, _, _| true),
        Err(Gap::Expired)
    ));
    // A grant check with an earlier cutoff must never consume the later write.
    assert!(
        events
            .next(&mut first, head, |_, _, _| false)
            .unwrap()
            .is_none()
    );
    assert_eq!(first, head);
    let latest = events.start(None).unwrap();
    let last = events
        .next(&mut first, latest, |_, _, _| true)
        .unwrap()
        .unwrap();
    assert_eq!(last.row.thread_name, format!("name-{RETAINED}"));
    assert_eq!(last.cursor, latest);
}

#[test]
fn ambiguous_ownership_interrupts_live_delivery_and_invalidates_replay() {
    let (_dir, store) = fixture();
    let events = &store.events;
    let panel: HostPanel = serde_json::from_value(json!({
        "host":"remote","parent":"dev","online":true,"last_contact":null,"threads":[]
    }))
    .unwrap();
    let before = events.start(None).unwrap();
    events.descendants([&panel, &panel].into_iter());
    assert!(matches!(events.snapshot(), Err(Gap::Ambiguous)));
    assert_eq!(events.start(Some(before)), Err(Gap::Ambiguous));
    events.descendants([&panel].into_iter());
    assert!(events.snapshot().is_ok());
    assert_eq!(events.start(Some(before)), Err(Gap::Expired));
}

fn remote_row() -> Thread {
    serde_json::from_value(json!({
        "thread":"remote/task","session":"dev/main","thread_name":"Review",
        "status":"working","provider":null,"pending_request":null,"online":true
    }))
    .unwrap()
}

#[test]
fn snapshots_keep_their_own_routes_and_only_public_changes_advance_the_cursor() {
    let (_dir, store) = fixture();
    let events = &store.events;
    let initial = events.snapshot().unwrap();
    let mut row = remote_row();
    let id = Uuid::new_v4();
    let table = |row: &Thread| Table::fixture("remote", id, vec![row.clone()]);
    events.mesh(Some(table(&row)));
    let first = events.snapshot().unwrap();
    assert!(initial.row("remote/task").is_none());
    assert!(initial.routes.hosts().next().is_none());
    assert!(first.row("dev/main").is_some());
    assert!(
        first
            .row("remote/task")
            .unwrap()
            .visible(&|_, session, host| { session == "dev/main" && host == "remote" })
    );
    let mut cursor = initial.cursor;
    let next = |cursor: &mut Uuid| {
        events
            .next(cursor, events.start(None).unwrap(), |_, _, _| true)
            .unwrap()
            .unwrap()
            .kind
    };
    assert_eq!(next(&mut cursor), "thread.created");
    assert_eq!(cursor, first.cursor);

    let wakeup = events.watch();
    events.mesh(Some(table(&row)));
    let mut rerouted = table(&row);
    let path = &mut rerouted.routes.get_mut("remote").unwrap()[0]
        .destination
        .path;
    path.insert(1, Node::new("relay", Uuid::new_v4()));
    events.mesh(Some(rerouted));
    assert!(!wakeup.has_changed().unwrap());
    let second = events.snapshot().unwrap();
    assert_eq!(cursor, second.cursor);
    assert!(first.routes != second.routes);

    row.status = "waiting_for_you".into();
    row.pending_request = Some("approval".into());
    events.mesh(Some(table(&row)));
    assert_eq!(next(&mut cursor), "request.pending");
    assert_eq!(first.row("remote/task").unwrap().status, "working");
    assert_eq!(first.routes.rows().next().unwrap().status, "working");
    let latest = events.snapshot().unwrap();
    assert_eq!(latest.row("remote/task").unwrap().status, "waiting_for_you");
    row.status = "ready_for_review".into();
    row.pending_request = None;
    events.mesh(Some(table(&row)));
    assert_eq!(next(&mut cursor), "result.submitted");
    assert_eq!(next(&mut cursor), "turn.finished");
    events.mesh(Some(Table::default()));
    assert_eq!(next(&mut cursor), "thread.removed");
    assert_eq!(events.start(None), Ok(cursor));
}

#[test]
fn archived_local_session_hides_its_mesh_members_in_lists_and_lookups() {
    let (_dir, store) = fixture();
    let events = &store.events;
    events.mesh(Some(Table::fixture(
        "remote",
        Uuid::new_v4(),
        vec![remote_row()],
    )));
    let mut catalog = store.data.clone();
    catalog.set_archived("dev/main", true).unwrap();
    events.catalog(&catalog);
    let snapshot = events.snapshot().unwrap();
    assert!(snapshot.row("remote/task").is_none());
    assert!(snapshot.visible(|_, _, _| true).is_empty());
    catalog.set_archived("dev/main", false).unwrap();
    events.catalog(&catalog);
    assert!(events.snapshot().unwrap().row("remote/task").is_some());
}

#[test]
fn ambiguity_in_mesh_or_between_mesh_and_empty_descendants_invalidates_replay() {
    let (_dir, store) = fixture();
    let events = &store.events;
    let panel: HostPanel = serde_json::from_value(json!({
        "host":"remote","parent":"dev","online":false,"last_contact":null,"threads":[]
    }))
    .unwrap();
    let replay = events.start(None).unwrap();
    events.mesh(Some(Table::fixture(
        "remote",
        Uuid::new_v4(),
        vec![remote_row()],
    )));
    let before = events.start(None).unwrap();
    assert_ne!(before, replay);
    assert_eq!(events.start(Some(replay)), Ok(replay));
    events.mesh(None);
    assert!(matches!(events.snapshot(), Err(Gap::Ambiguous)));
    assert_eq!(events.start(Some(before)), Err(Gap::Ambiguous));
    events.mesh(Some(Table::default()));
    assert_eq!(events.start(Some(before)), Err(Gap::Expired));
    assert_eq!(events.start(Some(replay)), Err(Gap::Expired));

    let before = events.start(None).unwrap();
    events.descendants([&panel].into_iter());
    events.mesh(Some(Table::fixture("remote", Uuid::new_v4(), vec![])));
    assert!(matches!(events.snapshot(), Err(Gap::Ambiguous)));
    assert_eq!(events.start(None), Err(Gap::Ambiguous));
    events.descendants(std::iter::empty());
    assert_eq!(events.start(Some(before)), Err(Gap::Expired));
    let before = events.start(None).unwrap();
    events.descendants([&panel].into_iter());
    assert_eq!(events.start(None), Err(Gap::Ambiguous));
    events.mesh(Some(Table::default()));
    assert_eq!(events.start(Some(before)), Err(Gap::Expired));
    assert!(events.snapshot().unwrap().row("dev/main").is_some());
}

#[test]
fn transit_hosts_hidden_as_destinations_still_participate_in_identity_checks() {
    let (_dir, store) = fixture();
    let panel: HostPanel = serde_json::from_value(json!({
        "host":"relay","parent":"dev","online":true,"last_contact":null,"threads":[]
    }))
    .unwrap();
    let events = &store.events;
    events.descendants([&panel].into_iter());
    let mut table = Table::fixture("remote", Uuid::new_v4(), vec![remote_row()]);
    let paths = table.routes.get_mut("remote").unwrap();
    let path = &mut paths[0].destination.path;
    path.insert(
        path.len() - 1,
        crate::mesh::Node::new("relay", Uuid::new_v4()),
    );
    events.mesh(Some(table));
    assert!(matches!(events.snapshot(), Err(Gap::Ambiguous)));
}
