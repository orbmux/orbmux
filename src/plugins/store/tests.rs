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
