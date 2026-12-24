use super::*;
use crate::plugins::git::MAX_TREE;
use std::os::unix::fs::{MetadataExt, symlink};
use tempfile::tempdir;

fn identity(path: &Path) -> Result<(u64, u64)> {
    let meta = path.metadata()?;
    Ok((meta.dev(), meta.ino()))
}

fn local_node(path: &Path) -> Node {
    Node::new(
        "local".into(),
        Source::Local(path.into()),
        path.join("init.lua"),
    )
}

#[test]
fn watch_snapshot_tracks_source_names_and_bytes_across_atomic_saves() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().canonicalize()?;
    let id = identity(&path)?;
    let root = SourceRoot::local(path.clone());
    let (_, empty) = root.watch_snapshot(id)?;
    fs::create_dir_all(path.join("plugin/nested"))?;
    fs::create_dir_all(path.join("lua/.cache"))?;
    fs::create_dir_all(path.join("lua/helper"))?;
    for ignored in [
        "plugin/nested/unused.lua",
        "plugin/.tmp.lua",
        "plugin/.#main.lua",
        "plugin/#main.lua",
        "plugin/~main.lua",
        "plugin/main.lua~",
        "lua/.cache/cache.lua",
        "lua/helper/.tmp.lua",
        "lua/helper/init.lua.tmp",
        "init.lua",
    ] {
        fs::write(path.join(ignored), "error('editor artifact')")?;
    }
    symlink("temporary", path.join("plugin/main.lua.swp"))?;
    symlink("temporary", path.join("lua/helper/main.lua~"))?;
    assert_eq!(root.watch_snapshot(id)?.1, empty);
    let script = path.join("plugin/main.lua");
    fs::write(&script, "return 1")?;
    let (first, original) = root.watch_snapshot(id)?;
    assert_ne!(original, empty);
    fs::write(&script, "return 2")?;
    let edited = first.watch_snapshot(id)?.1;
    assert_ne!(edited, original);
    let temp = path.join("lua/helper/.tmp.lua");
    let module = path.join("lua/helper/init.lua");
    fs::write(&temp, "return 3")?;
    assert_eq!(first.watch_snapshot(id)?.1, edited);
    fs::rename(&temp, &module)?;
    let created = first.watch_snapshot(id)?.1;
    assert_ne!(created, edited);
    fs::write(&temp, "return 3")?;
    fs::rename(&temp, &module)?;
    assert_eq!(first.watch_snapshot(id)?.1, created);
    fs::write(&temp, "return 4")?;
    fs::rename(&temp, &module)?;
    let replaced = first.watch_snapshot(id)?.1;
    assert_ne!(replaced, created);
    let renamed = path.join("lua/other.lua");
    fs::rename(module, &renamed)?;
    assert_ne!(first.watch_snapshot(id)?.1, replaced);
    fs::remove_file(renamed)?;
    assert_eq!(first.watch_snapshot(id)?.1, edited);
    fs::remove_file(script)?;
    assert_eq!(first.watch_snapshot(id)?.1, empty);
    Ok(())
}

#[test]
fn watched_scripts_and_lazy_modules_are_frozen_until_draft_recheck() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().canonicalize()?;
    let node = local_node(&path);
    fs::create_dir(path.join("plugin"))?;
    fs::create_dir(path.join("lua"))?;
    let script = path.join("plugin/start.lua");
    let module = path.join("lua/later.lua");
    fs::write(&script, "return 'live'")?;
    fs::write(&module, "return 1")?;
    let live = SourceRoot::local(path.clone());
    live.scripts(&lua::restricted()?, &node, false)?;
    let candidate = "result = function() return require('later') end";
    fs::write(&script, candidate)?;
    let (frozen, _) = live.watch_snapshot(identity(&path)?)?;
    fs::write(&script, "error('new edit')")?;
    let vm = lua::restricted()?;
    vm.globals()
        .set("require", require(&vm, vec![frozen.clone()])?)?;
    frozen.scripts(&vm, &node, false)?;
    let review = |root: &SourceRoot| root.draft_snapshot(&node, &mut { MAX_TREE });
    assert!(review(&frozen).is_err());
    fs::write(&script, candidate)?;
    review(&frozen)?;
    fs::write(&module, "return 2")?;
    assert!(review(&frozen).is_err());
    assert_eq!(vm.globals().get::<Function>("result")?.call::<i64>(())?, 1);
    fs::remove_file(&module)?;
    assert!(review(&frozen).is_err());
    fs::write(&module, "return 1")?;
    review(&frozen)?;
    fs::write(&script, "return 'live'")?;
    review(&live)?;
    Ok(())
}

#[test]
fn watched_deferred_error_identifies_the_relative_module_and_line() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().canonicalize()?;
    fs::create_dir_all(path.join("lua/board"))?;
    fs::write(path.join("lua/board/init.lua"), "-- module\nlocal =")?;
    let (frozen, _) = SourceRoot::local(path.clone()).watch_snapshot(identity(&path)?)?;
    let error = frozen
        .scripts(&lua::restricted()?, &local_node(&path), true)
        .unwrap_err()
        .to_string();
    assert!(error.contains("lua/board/init.lua:2"), "{error}");
    assert!(!error.contains("/lua/board/init.lua"), "{error}");
    Ok(())
}

#[test]
fn watch_snapshot_rejects_links_and_replaced_roots() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().canonicalize()?.join("checkout");
    let outside = dir.path().join("outside");
    fs::create_dir_all(path.join("lua"))?;
    fs::create_dir_all(outside.join("plugin"))?;
    fs::write(outside.join("plugin/start.lua"), "return 'outside'")?;
    let root = SourceRoot::local(path.clone());
    let id = identity(&path)?;
    for (name, target) in [
        ("plugin", "plugin"),
        ("lua/alias", "plugin"),
        ("lua/code.lua", "plugin/start.lua"),
        ("lua/missing.lua", "missing"),
    ] {
        let link = path.join(name);
        symlink(outside.join(target), &link)?;
        assert!(root.watch_snapshot(id).is_err(), "accepted {name}");
        fs::remove_file(link)?;
    }
    let hardlink = path.join("lua/shared.lua");
    fs::hard_link(outside.join("plugin/start.lua"), &hardlink)?;
    assert!(root.watch_snapshot(id).is_err());
    fs::remove_file(hardlink)?;
    let (frozen, _) = root.watch_snapshot(id)?;
    fs::rename(&path, dir.path().join("old"))?;
    fs::create_dir(&path)?;
    assert!(root.watch_snapshot(id).is_err());
    assert!(
        frozen
            .draft_snapshot(&local_node(&path), &mut { MAX_TREE })
            .is_err()
    );
    fs::remove_dir(&path)?;
    symlink(outside, &path)?;
    assert!(root.watch_snapshot(id).is_err());
    Ok(())
}

#[test]
fn watch_snapshot_limits_the_whole_tree() -> Result<()> {
    let dir = tempdir()?;
    let path = dir.path().canonicalize()?;
    let id = identity(&path)?;
    let root = SourceRoot::local(path.clone());
    fs::create_dir(path.join("plugin"))?;
    fs::create_dir(path.join("lua"))?;
    fs::write(path.join("plugin/start.lua"), "return 1")?;
    let big = path.join("lua/big.lua");
    fs::File::create(&big)?.set_len(MAX_TREE as u64)?;
    assert!(root.watch_snapshot(id).is_err());
    fs::remove_file(big)?;
    for i in 0..MAX_ENTRIES {
        fs::File::create(path.join(format!("lua/{i}.lua")))?;
    }
    assert!(root.watch_snapshot(id).is_err());
    Ok(())
}
