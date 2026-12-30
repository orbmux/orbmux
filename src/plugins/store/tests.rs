use super::*;
use serde_json::json;
use std::os::unix::fs::symlink;

fn profile() -> Result<(tempfile::TempDir, Roots)> {
    let dir = tempfile::tempdir()?;
    let roots = Roots {
        config: dir.path().join("config"),
        state: dir.path().join("state"),
        data: dir.path().join("data"),
    };
    fs::create_dir_all(&roots.config)?;
    Ok((dir, roots))
}

fn entry() -> Entry {
    Entry {
        source: "https://github.com/alice/orbmux.git".into(),
        requested: "HEAD".into(),
        commit: "a".repeat(40),
    }
}

#[test]
fn separate_distribution_entries_leave_legacy_locks_unchanged() -> Result<()> {
    let (_dir, roots) = profile()?;
    let path = roots.config.join("plug-lock.json");
    let v1 = json!({"version":1,"plugins":{"kanban":entry()}});
    fs::write(&path, v1.to_string())?;
    let legacy = read(&roots)?;
    assert_eq!(serde_json::to_value(&legacy)?, v1);
    let mut v2 = v1.clone();
    v2["version"] = json!(2);
    v2["distributions"] = json!({ (entry().source): entry() });
    fs::write(&path, v2.to_string())?;
    let selected = read(&roots)?;
    assert_eq!(serde_json::to_value(&selected)?, v2);
    assert_eq!(selected.plugins, legacy.plugins);
    for version in [1, 3] {
        let mut bad = v2.clone();
        bad["version"] = json!(version);
        fs::write(&path, bad.to_string())?;
        assert!(read(&roots).is_err());
    }
    for (field, value) in [
        ("source", "https://example.org/other.git"),
        ("requested", "commit:bad"),
        ("commit", "invalid"),
        ("grant", "local"),
    ] {
        let mut bad = v2.clone();
        bad["distributions"][entry().source][field] = json!(value);
        fs::write(&path, bad.to_string())?;
        assert!(read(&roots).is_err(), "{field}");
    }
    Ok(())
}

fn locked() -> Lock {
    let mut lock = Lock::default();
    lock.set_distributions(BTreeMap::from([(entry().source, entry())]));
    lock
}

#[test]
fn portable_lock_names_match_declaration_names() -> Result<()> {
    let mut lock = locked();
    lock.plugins.insert(".board.lua".into(), entry());
    assert_eq!(parse_lock(&serde_json::to_vec(&lock)?)?, lock);
    for name in [
        "../board",
        "other/board",
        "two words",
        "a..b",
        &"x".repeat(129),
    ] {
        let mut bad = lock.clone();
        bad.plugins.insert(name.into(), entry());
        assert!(parse_lock(&serde_json::to_vec(&bad)?).is_err(), "{name}");
    }
    Ok(())
}

#[test]
fn rollback_review_pins_plugins_and_distributions_from_both_locks() -> Result<()> {
    let (_home, roots) = profile()?;
    let selection = |distribution: &str, plugin: &str| {
        let mut lock = locked();
        lock.distributions.get_mut(&entry().source).unwrap().commit = distribution.repeat(40);
        lock.plugins.insert(
            "board".into(),
            Entry {
                commit: plugin.repeat(40),
                ..entry()
            },
        );
        lock
    };
    let mut prior = selection("a", "b");
    prior.set_independent("board", true);
    let active = selection("c", "d");
    for pin in prior.snapshots().chain(active.snapshots()) {
        let dir = directory(&roots, pin);
        let tree = dir.join("tree");
        fs::create_dir_all(&tree)?;
        let receipt = Receipt {
            source: pin.source.clone(),
            commit: pin.commit.clone(),
            hash: tree_digest(&tree)?,
        };
        fs::write(dir.join("receipt.json"), serde_json::to_vec(&receipt)?)?;
    }
    publish(&roots, &Lock::default(), &prior)?;
    publish(&roots, &prior, &active)?;
    let (current, rollback, leases) = acquire_recovery(&roots)?;
    assert_eq!(current, active);
    assert_eq!(rollback, prior);

    // Both locks can fall out of history while this review is open.
    let _writer = writer(&roots)?;
    let candidates = unused(&roots, &[])?;
    assert_eq!(candidates.len(), 4);
    assert!(collect(&roots, &[], &candidates)?.is_empty());
    drop(leases);
    assert_eq!(collect(&roots, &[], &candidates)?.len(), 4);
    Ok(())
}

#[test]
fn rollback_rejects_a_changed_previous_mode_before_writing_grants() -> Result<()> {
    let (_home, roots) = profile()?;
    let mut target = locked();
    target.plugins.insert("board".into(), entry());
    let mut current = target.clone();
    current.set_independent("board", true);
    publish(&roots, &Lock::default(), &target)?;
    publish(&roots, &target, &current)?;
    let (_, reviewed, _leases) = acquire_recovery(&roots)?;
    fs::write(
        roots.state.join("previous.json"),
        serde_json::to_vec(&current)?,
    )?;
    let grant = super::super::trust::Identity::Git {
        source: entry().source,
        commit: entry().commit,
    };
    // This also covers a named rollback needing just an approval.
    for next in [&reviewed, &current] {
        let result = publish_checked(
            &roots,
            &current,
            next,
            std::slice::from_ref(&grant),
            None,
            None,
            Some(&reviewed),
        );
        assert!(result.unwrap_err().to_string().contains("stale plan"));
    }
    assert_eq!(read(&roots)?, current);
    assert_eq!(previous(&roots)?, Some(current));
    assert!(!roots.state.join("approvals.json").exists());
    Ok(())
}

#[test]
fn independent_tracking_survives_a_fixed_ref_and_removing_the_distribution() -> Result<()> {
    let mut fixed = entry();
    fixed.requested = format!("commit:{}", fixed.commit);
    let mut v3 = json!({
        "version":3,
        "plugins":{"board":fixed},
        "distributions":{(entry().source): entry()},
        "independent":["board"]
    });
    let mut lock = parse_lock(&serde_json::to_vec(&v3)?)?;
    assert_eq!(serde_json::to_value(&lock)?, v3);
    lock.set_distributions(BTreeMap::new());
    v3.as_object_mut().unwrap().remove("distributions");
    assert_eq!(serde_json::to_value(&lock)?, v3);
    assert_eq!(parse_lock(&serde_json::to_vec(&v3)?)?, lock);
    lock.set_independent("board", false);
    assert_eq!(
        serde_json::to_value(&lock)?,
        json!({"version":1,"plugins":{"board":fixed}})
    );
    Ok(())
}

#[test]
fn independent_names_must_be_unique_and_refer_to_locked_plugins_in_v3() {
    for (version, names) in [
        (1, json!(["board"])),
        (1, json!([])),
        (2, json!(["board"])),
        (2, json!([])),
        (3, json!([])),
        (3, json!(["board", "board"])),
        (3, json!(["missing"])),
        (3, json!([null])),
        (4, json!(["board"])),
    ] {
        let mut bad = json!({"version":version,"plugins":{"board":entry()},"independent":names});
        if version != 1 {
            bad["distributions"] = json!({ (entry().source): entry() });
        }
        assert!(parse_lock(bad.to_string().as_bytes()).is_err(), "{bad}");
    }
}

#[test]
fn invalid_candidates_leave_the_active_lock_and_history_untouched() -> Result<()> {
    let (_home, roots) = profile()?;
    let mut invalid = locked();
    invalid.set_independent("missing", true);
    assert!(publish(&roots, &Lock::default(), &invalid).is_err());
    assert!(!roots.config.join("plug-lock.json").exists());
    assert!(previous(&roots)?.is_none());
    Ok(())
}

#[test]
fn interrupted_mode_changes_keep_the_commit_and_corresponding_history() -> Result<()> {
    let mut follower = locked();
    follower.plugins.insert("board".into(), entry());
    let mut tracker = follower.clone();
    tracker.set_independent("board", true);
    assert_eq!(
        serde_json::to_value(&tracker)?["independent"],
        json!(["board"])
    );
    let mut followed = tracker.clone();
    followed.set_independent("board", false);
    assert_eq!(followed, follower);
    for (old, next) in [(&follower, &tracker), (&tracker, &follower)] {
        for step in [1, 2] {
            let (_home, roots) = profile()?;
            publish(&roots, &Lock::default(), old)?;
            publication::interrupt_after(step);
            assert!(std::panic::catch_unwind(|| publish(&roots, old, next).unwrap()).is_err());
            if step == 1 {
                assert_eq!(&read(&roots)?, old);
                assert_eq!(previous(&roots)?, Some(Lock::default()));
            } else {
                assert_eq!(&read(&roots)?, next);
                assert_eq!(previous(&roots)?.as_ref(), Some(old));
                assert!(publish(&roots, old, &Lock::default()).is_err());
            }
        }
    }
    Ok(())
}

#[test]
fn leased_distributions_survive_cleanup_and_require_distinct_approval() -> Result<()> {
    use crate::plugins::trust::{self, Identity};
    let (_dir, roots) = profile()?;
    let dir = directory(&roots, &entry());
    let tree = dir.join("tree");
    fs::create_dir_all(tree.join("lua/plugins"))?;
    fs::write(tree.join("init.lua"), "require('plug').setup('plugins')")?;
    fs::write(
        tree.join("lua/plugins/kanban.lua"),
        "return {'team/kanban'}",
    )?;
    fs::write(
        tree.join("plug-lock.json"),
        serde_json::to_vec(&Lock::default())?,
    )?;
    let (hash, files) = distribution_files(&tree)?;
    assert_eq!(files.len(), 3);
    let receipt = Receipt {
        source: entry().source,
        commit: entry().commit,
        hash: hash.clone(),
    };
    fs::write(dir.join("receipt.json"), serde_json::to_vec(&receipt)?)?;
    assert_eq!(snapshot(&roots, &entry())?, tree);
    let lock = locked();
    publish(&roots, &Lock::default(), &lock)?;
    assert!(unused(&roots, &[lock])?.is_empty());
    let (_, leases) = acquire(&roots)?;
    assert!(leases.contains(&roots, &entry()));
    assert!(collect(&roots, &[], &[entry()])?.is_empty());

    let id = |hash| Identity::Distribution {
        source: entry().source,
        commit: entry().commit,
        hash,
    };
    trust::record(&roots, &[id(hash)])?;
    assert!(!trust::approved(
        &roots,
        &Identity::Git {
            source: entry().source,
            commit: entry().commit
        }
    )?);
    fs::write(tree.join("init.lua"), "error('changed')")?;
    assert!(snapshot(&roots, &entry()).is_err());
    let (modified, _) = distribution_files(&tree)?;
    assert!(!trust::approved(&roots, &id(modified))?);
    symlink("init.lua", tree.join("other.lua"))?;
    assert!(distribution_files(&tree).is_err());
    Ok(())
}

#[test]
fn bootstrap_leaves_personal_paths_untouched() -> Result<()> {
    let (_dir, roots) = profile()?;
    let init = roots.config.join("init.lua");
    let state = roots.state.join("approvals.json");
    let before = Lock::default();
    let next = locked();
    let grants = [crate::plugins::trust::Identity::Local(
        roots.config.canonicalize()?,
    )];
    let install = || publish_review(&roots, &before, &next, &grants, Some("reviewed"));
    fs::write(&init, "personal")?;
    assert!(install().is_err());
    assert_eq!(fs::read_to_string(&init)?, "personal");
    fs::remove_file(&init)?;
    symlink("missing", &init)?;
    assert!(install().is_err());
    assert!(init.is_symlink() && !roots.config.join("missing").exists());
    fs::remove_file(&init)?;
    fs::create_dir_all(&roots.state)?;
    symlink(&roots.state, roots.config.join("lua"))?;
    assert!(install().is_err());
    assert!(!roots.state.join("plugins").exists());
    assert!(!state.exists());
    assert!(!roots.config.join("plug-lock.json").exists());
    fs::remove_file(roots.config.join("lua"))?;
    install()?;
    assert_eq!(fs::read_to_string(init)?, "reviewed");
    assert!(roots.config.join("lua/plugins").is_dir());
    assert_eq!(read(&roots)?, next);
    assert!(state.exists());
    Ok(())
}

#[test]
fn publishers_cannot_hide_a_conflicting_distribution_pin_in_duplicate_keys() -> Result<()> {
    let source = entry().source;
    let first = serde_json::to_string(&entry())?;
    let second = serde_json::to_string(&Entry {
        commit: "b".repeat(40),
        ..entry()
    })?;
    let lock = format!(
        r#"{{"version":2,"plugins":{{}},"distributions":{{"{source}":{first},"{source}":{second}}}}}"#
    );
    assert!(parse_lock(lock.as_bytes()).is_err());
    Ok(())
}

#[test]
fn interrupted_publication_preserves_the_previous_generation() -> Result<()> {
    for step in [1, 2, 3] {
        let (_home, roots) = profile()?;
        let (old, next) = (Lock::default(), locked());
        let grant = super::super::trust::Identity::Local(roots.config.canonicalize()?);
        fs::create_dir_all(&roots.state)?;
        let lock = roots.config.join("plug-lock.json");
        let approvals = roots.state.join("approvals.json");
        let history = roots.state.join("previous.json");
        let original = b"{ \"plugins\": {}, \"version\": 1 }";
        fs::write(&lock, original)?;
        fs::write(&history, original)?;
        fs::write(&approvals, b"[ ]")?;
        publication::interrupt_after(step);
        assert!(
            std::panic::catch_unwind(|| {
                publish_review(&roots, &old, &next, std::slice::from_ref(&grant), None).unwrap()
            })
            .is_err()
        );

        // The first reader after an interrupted write recovers without
        // requiring a daemon, an upstream fetch or an additional review.
        let (selection, _leases) = acquire(&roots)?;
        if step < 3 {
            assert_eq!(selection, old);
            assert_eq!(fs::read(&lock)?, original);
            assert_eq!(fs::read(&history)?, original);
            assert_eq!(fs::read(&approvals)?, b"[ ]");
        } else {
            assert_eq!(selection, next);
            assert_eq!(previous(&roots)?, Some(old));
            assert!(super::super::trust::approved(&roots, &grant)?);
        }
        assert!(!roots.state.join("review.pending").exists());
    }
    Ok(())
}

#[test]
fn recovery_never_undoes_a_later_revocation_or_user_edit() -> Result<()> {
    use crate::plugins::trust::{self, Identity};
    let (_home, roots) = profile()?;
    let old = Identity::Local(roots.config.canonicalize()?);
    trust::record(&roots, std::slice::from_ref(&old))?;
    let expected = trust::read(&roots)?;
    let new = Identity::Git {
        source: entry().source,
        commit: entry().commit,
    };
    publication::interrupt_after(2);
    assert!(
        std::panic::catch_unwind(|| {
            publish_checked(
                &roots,
                &Lock::default(),
                &locked(),
                &[new],
                None,
                Some(&expected),
                None,
            )
            .unwrap()
        })
        .is_err()
    );
    // Modify the same inode, not just a replacement by rename.
    fs::write(roots.state.join("approvals.json"), "[]")?;
    fs::write(
        roots.config.join("plug-lock.json"),
        serde_json::to_vec(&locked())?,
    )?;
    assert!(!trust::approved(&roots, &old)?);
    assert_eq!(read(&roots)?, locked());
    assert!(!roots.state.join("previous.json").exists());
    assert!(
        publish_checked(
            &roots,
            &locked(),
            &Lock::default(),
            &[],
            None,
            Some(&expected),
            None,
        )
        .is_err()
    );
    assert_eq!(read(&roots)?, locked());
    Ok(())
}

#[test]
fn interrupted_bootstrap_can_be_retried_without_replacing_personal_lua() -> Result<()> {
    for step in [3, 4] {
        let (_home, roots) = profile()?;
        let grant = crate::plugins::trust::Identity::Local(roots.config.canonicalize()?);
        let init = roots.config.join("init.lua");
        let run = || {
            publish_review(
                &roots,
                &Lock::default(),
                &locked(),
                std::slice::from_ref(&grant),
                Some("reviewed"),
            )
        };
        publication::interrupt_after(step);
        assert!(std::panic::catch_unwind(|| run().unwrap()).is_err());
        if step == 3 {
            assert_eq!(read(&roots)?, Lock::default());
            assert!(!roots.config.join("plug-lock.json").exists());
            assert!(!roots.state.join("approvals.json").exists());
            run()?;
        }
        assert_eq!(read(&roots)?, locked());
        assert_eq!(fs::read_to_string(&init)?, "reviewed");
        assert!(crate::plugins::trust::approved(&roots, &grant)?);
        assert!(!roots.state.join("review.pending").exists());
    }
    Ok(())
}
