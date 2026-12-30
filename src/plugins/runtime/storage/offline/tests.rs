use super::*;
use serde_json::json;

fn open(root: &Path) -> Journal {
    Journal {
        disk: Disk::new(&Roots {
            state: root.to_owned(),
            data: root.to_owned(),
            config: root.to_owned(),
        }),
        stamp: "a".repeat(64),
        operator_key: None,
        profile: "b".repeat(64),
        binding: Binding {
            daemon_id: Uuid::new_v4(),
            workspace_id: None,
            source: format!("personal:{}", Uuid::new_v4()),
            scope: "daemon".into(),
            namespace: "cards".into(),
            epoch: Uuid::new_v4(),
            expires_at: now() + 86400,
        },
    }
}

fn base(n: u64) -> Option<Record> {
    Some(Record {
        revision: n,
        value: Some(json!(n)),
    })
}

fn setup(j: &Journal) -> Result<()> {
    j.authorize(true)?;
    j.remember(&[("card".into(), base(3)), ("other".into(), None)])?;
    Ok(())
}

#[test]
fn crash_at_each_delivery_boundary_keeps_the_same_receipt_and_order() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let j = open(dir.path());
    assert!(j.cached().is_err());
    setup(&j)?;
    let first = j.enqueue("card", 3, None, Some(json!(4)))?;
    let last = j.enqueue("card", 3, Some(first), None)?;
    let other = j.enqueue("other", 0, None, Some(json!("ok")))?;
    let pending = j.cached()?;
    assert_eq!(pending.rows["card"].base, base(3));
    assert_eq!(pending.rows["card"].edits.len(), 2);
    assert_eq!(pending.rows["card"].edits[0].issued_at, None);
    let flight = j.begin("card")?.unwrap();
    assert_eq!(flight.edit.id, first);
    assert!(flight.edit.issued_at.is_some());
    // Losing the response after commit must replay the exact attempt.
    let retry = j.begin("card")?.unwrap();
    assert_eq!(retry, flight);
    j.finish(&retry, &Change::Committed(base(4).unwrap()), false)?;
    assert_eq!(j.cached()?.rows["card"].base, base(4));
    let deletion = j.begin("card")?.unwrap();
    assert_eq!(deletion.edit.id, last);
    assert_eq!(deletion.expected, 4);
    assert!(deletion.edit.value.is_none());
    j.finish(
        &deletion,
        &Change::Committed(Record {
            revision: 5,
            value: None,
        }),
        false,
    )?;
    assert!(j.begin("card")?.is_none());
    assert_eq!(j.begin("other")?.unwrap().edit.id, other);
    Ok(())
}

#[test]
fn unobserved_keys_downgrade_and_changed_identity_never_admit_edits() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut j = open(dir.path());
    assert!(j.enqueue("other", 0, None, None).is_err());
    setup(&j)?;
    assert!(j.enqueue("unseen", 0, None, None).is_err());
    assert!(j.enqueue("card", 2, None, None).is_err());
    let id = j.enqueue("card", 3, None, None)?;
    j.authorize(false)?;
    assert!(j.enqueue("other", 0, None, None).is_err());
    j.authorize(true)?;
    assert!(j.begin("card")?.is_none());
    j.stamp = "c".repeat(64);
    assert!(j.cached().is_err());
    j.binding.epoch = Uuid::new_v4();
    j.authorize(true)?;
    let old = j.disk.load()?;
    assert_eq!(old.grants[&"a".repeat(64)].rows["card"].edits[0].id, id);
    assert!(old.grants[&"a".repeat(64)].denied);
    Ok(())
}

#[test]
fn conflict_or_uncertainty_freezes_all_successors_and_leaves_other_keys_eligible() -> Result<()> {
    for outcome in [Change::Conflict(7), Change::Uncertain] {
        let dir = tempfile::tempdir().unwrap();
        let j = open(dir.path());
        setup(&j)?;
        let id = j.enqueue("card", 3, None, Some(json!("first")))?;
        j.enqueue("card", 3, Some(id), Some(json!("last")))?;
        j.enqueue("other", 0, None, None)?;
        let edit = j.begin("card")?.unwrap();
        j.finish(&edit, &outcome, false)?;
        j.remember(&[("card".into(), base(8))])?;
        let row = &j.cached()?.rows["card"];
        assert_eq!(row.edits.len(), 2);
        assert_eq!(row.base, base(3));
        assert!(row.blocked.is_some());
        assert!(j.begin("card")?.is_none());
        assert!(j.begin("other")?.is_some());
        assert!(j.enqueue("card", 3, None, None).is_err());
    }
    Ok(())
}

#[test]
fn quota_and_concurrent_writers_preserve_every_acknowledged_edit() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let j = open(dir.path());
    setup(&j)?;
    let mut ids = Vec::new();
    for n in 0..MAX_PENDING {
        ids.push(j.enqueue("card", 3, ids.last().copied(), Some(json!(n)))?);
        if n == 0 {
            // A second view saw the same confirmed revision but never saw
            // this pending sequence. It cannot append blindly.
            assert_eq!(j.enqueue("card", 3, None, None), Err(STALE));
        }
    }
    assert_eq!(j.enqueue("other", 0, None, None), Err(QUOTA));
    let saved = j.cached()?;
    assert_eq!(saved.pending(), MAX_PENDING);
    assert_eq!(
        saved.rows["card"]
            .edits
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(j.begin("card")?.unwrap().edit.id, ids[0]);
    Ok(())
}

#[test]
fn expired_receipt_blocks_the_original_operation_and_all_its_successors() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let j = open(dir.path());
    setup(&j)?;
    let id = j.enqueue("card", 3, None, None)?;
    j.enqueue("card", 3, Some(id), Some(json!(4)))?;
    j.disk.edit(|ledger| {
        let row = j.grant(ledger)?.rows.get_mut("card").unwrap();
        row.edits[0].issued_at = Some(now() - WINDOW);
        Ok(())
    })?;
    assert!(j.begin("card")?.is_none());
    let saved = j.cached()?;
    assert_eq!(saved.rows["card"].blocked, Some(Block::Uncertain));
    assert_eq!(saved.pending(), 2);
    assert_eq!(saved.rows["card"].edits[0].id, id);
    Ok(())
}

#[test]
fn grant_expiry_hides_cache_but_retains_work_for_review() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let mut j = open(dir.path());
    setup(&j)?;
    let id = j.enqueue("card", 3, None, None)?;
    j.binding.expires_at = now();
    j.disk.edit(|ledger| {
        ledger.grants.get_mut(&j.stamp).unwrap().binding = j.binding.clone();
        Ok(())
    })?;
    assert!(j.cached().is_err());
    assert!(j.enqueue("card", 3, Some(id), None).is_err());
    j.disk.edit(|ledger| {
        let saved = &ledger.grants[&j.stamp];
        assert!(!saved.rows.contains_key("other"));
        assert_eq!(saved.rows["card"].id(), Some(id));
        assert_eq!(saved.rows["card"].blocked, Some(Block::Access));
        Ok(())
    })
}

#[test]
fn a_damaged_queue_or_insecure_mode_cannot_replace_the_original_log() -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let j = open(dir.path());
    setup(&j)?;
    j.enqueue("card", 3, None, Some(json!("private-1")))?;
    let path = dir
        .path()
        .join("plugin-offline")
        .join(disk::digest(dir.path()))
        .join("queue.json");
    let bytes = fs::read_to_string(&path).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(j.cached().is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let bad = bytes.replace("private-1", "private-2");
    assert_ne!(bad, bytes);
    fs::write(&path, &bad).unwrap();
    assert!(j.cached().is_err());
    assert!(j.authorize(true).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), bad);
    Ok(())
}

mod conflicts {
    use super::super::{super::resolver::Decision, conflict::Review};
    use super::*;

    fn frozen(j: &Journal, acknowledged: bool) -> Result<Review> {
        setup(j)?;
        let b = j.enqueue("card", 3, None, Some(json!(4)))?;
        j.enqueue("card", 3, Some(b), None)?;
        if acknowledged {
            let flight = j.begin("card")?.unwrap();
            j.finish(&flight, &Change::Committed(base(4).unwrap()), false)?;
        }
        let flight = j.begin("card")?.unwrap();
        j.finish(&flight, &Change::Conflict(6), false)?;
        let saved = j.cached()?;
        j.claim("card", &saved.rows["card"], base(6), false)
    }

    #[test]
    fn confirmed_head_advances_the_review_base_and_remote_retires_only_the_remainder() -> Result<()>
    {
        for acknowledged in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let j = open(dir.path());
            let review = frozen(&j, acknowledged)?;
            let info = review.json();
            assert_eq!(info["base"]["revision"], if acknowledged { 4 } else { 3 });
            let edits = info["edits"].as_array().unwrap();
            assert_eq!(edits.len(), if acknowledged { 1 } else { 2 });
            assert_eq!(edits.last().unwrap()["deleted"], true);
            assert_eq!(info["remote"]["value"], 6);
            j.stage(&review, Decision::Remote, || Ok(()))?;
            assert!(j.begin("card")?.is_none());
            assert_eq!(j.cached()?.rows["card"].base, base(6));
            assert_eq!(j.stage(&review, Decision::Remote, || Ok(())), Err(STALE));
        }
        Ok(())
    }

    #[test]
    fn replacement_is_one_durable_receipt_even_across_a_lost_reply() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let j = open(dir.path());
        let review = frozen(&j, false)?;
        j.stage(&review, Decision::Replace(Some(json!(7))), || Ok(()))?;
        let candidate = j.begin("card")?.unwrap();
        assert_eq!(candidate.expected, 6);
        assert!(
            review
                .row
                .edits
                .iter()
                .all(|edit| candidate.edit.id != edit.id)
        );
        assert_eq!(j.cached()?.pending(), 1);
        assert_eq!(
            j.enqueue("card", 6, Some(candidate.edit.id), None),
            Err(BLOCKED)
        );
        let restarted = Journal {
            disk: open(dir.path()).disk,
            ..j
        };
        assert_eq!(restarted.begin("card")?.unwrap(), candidate);
        let reply = Change::Committed(base(7).unwrap());
        restarted.finish(&candidate, &reply, false)?;
        assert_eq!(restarted.finish(&candidate, &reply, false), Err(STALE));
        assert!(restarted.begin("card")?.is_none());
        assert_eq!(restarted.cached()?.rows["card"].base, base(7));
        Ok(())
    }

    #[test]
    fn losing_the_daemon_race_restores_the_original_sequence_for_fresh_manual_review() -> Result<()>
    {
        for reply in [Change::Conflict(7), Change::Rejected] {
            let dir = tempfile::tempdir().unwrap();
            let j = open(dir.path());
            let review = frozen(&j, false)?;
            j.stage(&review, Decision::Replace(None), || Ok(()))?;
            let deletion = j.begin("card")?.unwrap();
            assert!(deletion.edit.value.is_none());
            j.finish(&deletion, &reply, false)?;
            let saved = j.cached()?;
            let row = &saved.rows["card"];
            assert_eq!(row.edits, review.row.edits);
            assert_eq!(row.base, review.row.base);
            assert_eq!(row.blocked, Some(Block::Conflict));
            assert!(j.begin("card")?.is_none());
            assert_eq!(j.stage(&review, Decision::Remote, || Ok(())), Err(STALE));
        }
        Ok(())
    }

    #[test]
    fn crash_before_sending_a_replacement_keeps_the_original_available_without_lua() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let j = open(dir.path());
        let review = frozen(&j, false)?;
        j.stage(&review, Decision::Replace(Some(json!(7))), || Ok(()))?;
        let row = &j.cached()?.rows["card"];
        assert!(row.edits[0].issued_at.is_none());
        let fresh = j.claim("card", row, base(8), false)?;
        assert_eq!(fresh.row.edits, review.row.edits);
        assert_eq!(fresh.row.base, review.row.base);
        assert_eq!(fresh.json()["remote"]["revision"], 8);
        assert_ne!(fresh.token, review.token);
        assert!(j.begin("card")?.is_none());
        Ok(())
    }

    #[test]
    fn a_new_tail_or_permission_change_invalidates_review_before_publication() -> Result<()> {
        let dir = tempfile::tempdir().unwrap();
        let j = open(dir.path());
        setup(&j)?;
        let first = j.enqueue("card", 3, None, Some(json!(4)))?;
        let prior = j.cached()?;
        j.enqueue("card", 3, Some(first), None)?;
        assert!(matches!(
            j.claim("card", &prior.rows["card"], base(6), false),
            Err(STALE)
        ));
        let review = j.claim("card", &j.cached()?.rows["card"], base(6), false)?;
        let staged = dir
            .path()
            .join("plugin-offline")
            .join(disk::digest(dir.path()))
            .join(".queue.tmp");
        assert_eq!(
            j.stage(&review, Decision::Remote, || {
                assert!(staged.is_file());
                Err(DENIED)
            }),
            Err(DENIED)
        );
        assert!(!staged.exists());
        j.authorize(false)?;
        j.authorize(true)?;
        assert_eq!(
            j.stage(&review, Decision::Replace(None), || Ok(())),
            Err(STALE)
        );
        assert_eq!(j.cached()?.pending(), 2);
        Ok(())
    }
}
