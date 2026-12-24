use super::*;
use serde_json::json;

fn update(revision: u64) -> WatchUpdate {
    WatchUpdate::Snapshot(Some(Record {
        revision,
        value: Some(json!(revision)),
    }))
}

#[test]
fn loading_missing_present_and_deleted_are_distinct_and_monotonic() -> mlua::Result<()> {
    let lua = Lua::new();
    let mut slot = Slot::default();
    let (value, info) = slot.copy(&lua)?;
    assert!(value.is_nil());
    assert_eq!(info.get::<String>("status")?, "loading");
    assert!(!info.get::<bool>("fresh")?);
    slot.apply(None, WatchUpdate::Snapshot(None));
    let (_, info) = slot.copy(&lua)?;
    assert_eq!(info.get::<String>("status")?, "missing");
    assert!(info.get::<bool>("fresh")?);
    assert_eq!(slot.cursor(), Some(0));
    slot.apply(Some(0), update(1));
    assert_eq!(slot.cursor(), Some(1));
    slot.apply(Some(1), WatchUpdate::Gap);
    let (value, info) = slot.copy(&lua)?;
    assert_eq!(value.as_integer(), Some(1));
    assert!(!info.get::<bool>("fresh")?);
    assert!(info.get::<bool>("stale")?);
    assert_eq!(slot.cursor(), None);
    // Late replies to the old request cannot make a gap fresh.
    slot.apply(Some(1), WatchUpdate::Unchanged);
    slot.apply(Some(1), update(2));
    assert_eq!(slot.cursor(), None);
    slot.apply(
        None,
        WatchUpdate::Snapshot(Some(Record {
            revision: 8,
            value: None,
        })),
    );
    let (value, info) = slot.copy(&lua)?;
    assert!(value.is_nil());
    assert_eq!(info.get::<String>("status")?, "deleted");
    assert_eq!(slot.cursor(), Some(8));
    slot.apply(None, update(4));
    slot.apply(Some(8), update(7));
    assert_eq!(slot.revision(), 8);
    assert!(slot.record.is_some_and(|r| r.value.is_none()));
    Ok(())
}

#[test]
fn duplicate_responses_do_not_replay_and_a_skipped_revision_forces_a_snapshot() {
    let mut slot = Slot::default();
    slot.apply(None, update(11));
    assert!(slot.version().is_some());
    assert!(slot.version() == Some((11, Default::default())));
    slot.apply(Some(11), WatchUpdate::Unchanged);
    slot.apply(Some(11), update(11));
    assert!(slot.version() == Some((11, Default::default())));
    slot.apply(Some(11), update(14));
    assert_eq!(slot.cursor(), None);
    assert!(slot.version().is_none());
    slot.apply(None, update(18));
    assert!(slot.version() != Some((11, Default::default())));
    slot.apply(Some(11), WatchUpdate::Gap);
    assert_eq!(slot.cursor(), Some(18));
}
