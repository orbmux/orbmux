use super::*;
use std::time::Instant;

#[test]
fn dev_reloads_once_per_stable_version_and_skips_stale_queued_notifications() -> Result<()> {
    let (_tmp, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        r#"require("plug").setup({{dir="board",dev=true}})"#,
    )?;
    let dir = roots.config.join("board");
    fs::create_dir_all(dir.join("plugin"))?;
    trust::record(&roots, &[Identity::Local(dir.canonicalize()?)])?;
    let script = dir.join("plugin/board.lua");
    let write = |version: &str| {
        fs::write(
            &script,
            format!("orb.command('Open', function() end, {{desc='{version}'}})"),
        )
    };
    write("first")?;
    let (tx, rx) = mpsc::sync_channel(8);
    let mut worker = Worker::new(roots, false, false, tx, CallbackErrors::default());
    worker.dispatch(Job::Reload);
    let Reply::Registry(initial) = rx.try_recv()? else {
        panic!("missing profile")
    };
    assert!(initial.watching.contains("board"));
    let start = Instant::now();
    let poll = |worker: &mut Worker, ms| {
        worker.poll_dev(start + Duration::from_millis(ms));
        let Reply::Dev(ready, None) = rx.try_recv().unwrap() else {
            panic!("missing watch reply")
        };
        ready.map(|(name, version)| {
            Job::ReloadLocal(Box::new(reload::Request {
                name,
                watch: Some(version),
                ..Default::default()
            }))
        })
    };
    write("second")?;
    assert!(poll(&mut worker, 1).is_none());
    let outdated = poll(&mut worker, 301).unwrap();
    write("third")?;
    worker.dispatch(outdated);
    let Reply::LocalReload(noop) = rx.try_recv()? else {
        panic!("missing stale response")
    };
    assert_eq!(noop.error, None);
    assert!(noop.changed.is_empty());
    assert_eq!(noop.registry.commands["Open"].desc, "first");
    assert!(poll(&mut worker, 310).is_none());
    let latest = poll(&mut worker, 610).unwrap();
    worker.dispatch(latest);
    let Reply::LocalReload(updated) = rx.try_recv()? else {
        panic!("missing reload")
    };
    assert_eq!(updated.registry.commands["Open"].desc, "third");
    assert!(poll(&mut worker, 1000).is_none());

    fs::write(&script, "invalid syntax !")?;
    assert!(poll(&mut worker, 1100).is_none());
    let broken = poll(&mut worker, 1400).unwrap();
    worker.dispatch(broken);
    let Reply::LocalReload(failed) = rx.try_recv()? else {
        panic!("missing failure")
    };
    assert!(
        failed
            .error
            .as_deref()
            .is_some_and(|s| s.contains("board.lua:1")),
        "{:?}",
        failed.error
    );
    assert!(poll(&mut worker, 1700).is_none());
    write("fixed")?;
    assert!(poll(&mut worker, 1800).is_none());
    let queued = poll(&mut worker, 2100).unwrap();
    worker.dispatch(Job::Dev("board".into(), false));
    assert!(matches!(rx.try_recv()?, Reply::Registry(_)));
    assert!(matches!(rx.try_recv()?, Reply::Dev(None, Some(_))));
    worker.dispatch(queued);
    let Reply::LocalReload(noop) = rx.try_recv()? else {
        panic!("missing stale response")
    };
    assert_eq!(noop.registry.commands["Open"].desc, "third");
    assert!(noop.registry.watching.is_empty());
    assert!(rx.try_recv().is_err());
    Ok(())
}

#[test]
fn dev_groups_overlapping_saves_once_in_dependency_order() -> Result<()> {
    let (_tmp, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
       require("plug").setup({{dir="board",dev=true,dependencies={{dir="lib",dev=true}}}})
    "#,
    )?;
    for name in ["board", "lib"] {
        let path = roots.config.join(name);
        fs::create_dir_all(path.join("plugin"))?;
        trust::record(&roots, &[Identity::Local(path)])?;
    }
    let (tx, rx) = mpsc::sync_channel(8);
    let mut worker = Worker::new(roots.clone(), false, false, tx, CallbackErrors::default());
    worker.dispatch(Job::Reload);
    let Reply::Registry(initial) = rx.try_recv()? else {
        panic!("missing profile")
    };
    assert_eq!(initial.watching.len(), 2, "{:?}", initial.diagnostics);
    let start = Instant::now();
    let poll = |worker: &mut Worker, ms| {
        worker.poll_dev(start + Duration::from_millis(ms));
        let Reply::Dev(ready, None) = rx.try_recv().unwrap() else {
            panic!("missing watch reply")
        };
        ready
    };
    fs::write(roots.config.join("lib/plugin/lib.lua"), "-- lib")?;
    assert!(poll(&mut worker, 0).is_none());
    fs::write(roots.config.join("board/plugin/board.lua"), "-- board")?;
    assert!(poll(&mut worker, 300).is_none());
    let (name, version) = poll(&mut worker, 600).unwrap();
    assert_eq!(name, "lib");
    worker.dispatch(Job::ReloadLocal(Box::new(reload::Request {
        name,
        watch: Some(version),
        ..Default::default()
    })));
    let Reply::LocalReload(update) = rx.try_recv()? else {
        panic!("missing update")
    };
    assert_eq!(update.changed, initial.watching);
    assert!(poll(&mut worker, 900).is_none());
    Ok(())
}
