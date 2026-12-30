use super::super::{
    CallbackErrors, Identity, Job, Roots, Worker, reload, store, tests::git_fixture, trust,
};
use anyhow::{Context, Result};
use std::{fs, os::unix::fs::symlink, sync::mpsc};

fn fixture() -> Result<(tempfile::TempDir, Worker)> {
    let home = tempfile::tempdir()?;
    let base = home.path().canonicalize()?;
    let roots = Roots {
        config: base.join("my config"),
        state: base.join("state"),
        data: base.join("data"),
    };
    fs::create_dir_all(roots.config.join("plugin"))?;
    let (tx, _) = mpsc::sync_channel(4);
    let worker = Worker::new(roots, false, false, tx, CallbackErrors::default());
    Ok((home, worker))
}

#[test]
fn registrations_point_to_calls_not_callback_definitions() -> Result<()> {
    let (_home, mut worker) = fixture()?;
    let script = worker.roots.config.join("plugin/inspect.lua");
    fs::write(
        &script,
        "local function run() end\norb.command('Run', run)\norb.keymap.set('<prefix>r', '<cmd>Run<cr>')\norb.keymap.set('<prefix>s', run)\n",
    )?;
    worker.dispatch(Job::Reload);
    let regs = &worker.callbacks("inspect.lua")?.plugin.registrations;
    for (line, registration) in [
        (2, regs.commands["Run"].0.registration.as_deref()),
        (3, regs.keys["<prefix>r"].0.registration()),
        (4, regs.keys["<prefix>s"].0.registration()),
    ] {
        let location = worker
            .location("inspect.lua", registration)
            .context("missing location")?;
        assert_eq!(location.label, format!("plugin/inspect.lua:{line}"));
        assert_eq!(worker.verify_location(&location)?, (script.clone(), line));
    }
    let old = worker
        .location(
            "inspect.lua",
            regs.commands["Run"].0.registration.as_deref(),
        )
        .unwrap();
    worker.dispatch(Job::Reload);
    assert!(worker.verify_location(&old).is_err());
    Ok(())
}

#[test]
fn changed_or_linked_sources_and_bad_lines_never_reach_the_editor() -> Result<()> {
    let (home, mut worker) = fixture()?;
    let script = worker.roots.config.join("plugin/inspect.lua");
    let text = "orb.command('Run', function() end)\n";
    fs::write(&script, text)?;
    worker.dispatch(Job::Reload);
    let target = |input| worker.location("inspect.lua", Some(input));
    for input in [
        "plugin/inspect.lua:0",
        "plugin/inspect.lua:-1",
        "plugin/inspect.lua:+1",
        "plugin/inspect.lua:1:bad",
        "plugin/inspect.lua:2",
        "plugin/inspect.lua:999999999999999999999",
        "plugin/../init.lua:1",
        "plugin/unknown.lua:1",
        "/tmp/script.lua:1",
    ] {
        assert!(
            target(input).is_none_or(|loc| worker.verify_location(&loc).is_err()),
            "{input}"
        );
    }
    let current = target("plugin/inspect.lua:1").context("missing location")?;
    fs::write(&script, "-- edited\n")?;
    assert!(worker.verify_location(&current).is_err());
    let other = home.path().join("other.lua");
    fs::write(&other, text)?;
    fs::remove_file(&script)?;
    symlink(other, script)?;
    assert!(worker.verify_location(&current).is_err());
    Ok(())
}

#[test]
fn imported_registration_requires_the_original_approved_library() -> Result<()> {
    let (_home, mut worker) = fixture()?;
    let config = &worker.roots.config;
    let lib = config.join("library");
    let board = config.join("board");
    fs::create_dir_all(board.join("plugin"))?;
    fs::create_dir_all(lib.join("lua/nav"))?;
    fs::write(
        config.join("init.lua"),
        "require('plug').setup({{dir='board', dependencies={{dir='library'}}}})",
    )?;
    fs::write(board.join("plugin/main.lua"), "require('nav')")?;
    let module = lib.join("lua/nav/init.lua");
    let text = "orb.command('Run', function() end)";
    fs::write(&module, text)?;
    trust::record(
        &worker.roots,
        &[Identity::Local(board.clone()), Identity::Local(lib)],
    )?;
    worker.dispatch(Job::Reload);
    let command = &worker.callbacks("board")?.plugin.registrations.commands["Run"].0;
    let location = worker
        .location("board", command.registration.as_deref())
        .context("missing location")?;
    assert_eq!(worker.verify_location(&location)?, (module, 1));
    // Adding the same relative path to the owner cannot redirect an existing registration.
    fs::create_dir_all(board.join("lua/nav"))?;
    fs::write(board.join("lua/nav/init.lua"), text)?;
    assert_eq!(
        worker.verify_location(&location)?.0,
        worker.roots.config.join("library/lua/nav/init.lua")
    );
    fs::remove_file(worker.roots.state.join("approvals.json"))?;
    trust::record(&worker.roots, &[Identity::Local(board)])?;
    assert!(worker.verify_location(&location).is_err());
    Ok(())
}

#[test]
fn named_reload_invalidates_a_jump_even_for_unchanged_bytes() -> Result<()> {
    let (_home, mut worker) = fixture()?;
    let board = worker.roots.config.join("board");
    fs::create_dir_all(board.join("plugin"))?;
    fs::write(
        worker.roots.config.join("init.lua"),
        "require('plug').setup({{dir='board'}})",
    )?;
    fs::write(
        board.join("plugin/main.lua"),
        "orb.command('Run', function() end)",
    )?;
    trust::record(&worker.roots, &[Identity::Local(board)])?;
    worker.dispatch(Job::Reload);
    let generation = worker.info.generation;
    let old = worker.location("board", Some("plugin/main.lua:1")).unwrap();
    worker.verify_location(&old)?;
    worker.dispatch(Job::ReloadLocal(Box::new(reload::Request {
        name: "board".into(),
        ..Default::default()
    })));
    assert_eq!(worker.info.generation, generation);
    assert!(worker.verify_location(&old).is_err());
    let new = worker.location("board", Some("plugin/main.lua:1")).unwrap();
    worker.verify_location(&new)?;
    Ok(())
}

#[test]
fn a_personal_config_alias_cannot_redirect_an_inspected_source() -> Result<()> {
    let (home, mut worker) = fixture()?;
    let config = worker.roots.config.clone();
    let alias = home.path().join("config link");
    let other = home.path().join("other config");
    let script = "plugin/inspect.lua";
    let code = "orb.command('Run', function() end)";
    fs::create_dir_all(other.join("plugin"))?;
    fs::write(config.join(script), code)?;
    fs::write(other.join(script), code)?;
    symlink(&config, &alias)?;
    worker.roots.config = alias.clone();
    worker.dispatch(Job::Reload);
    let old = worker
        .location("inspect.lua", Some("plugin/inspect.lua:1"))
        .unwrap();
    assert_eq!(worker.verify_location(&old)?.0, config.join(script));
    fs::remove_file(&alias)?;
    symlink(other, alias)?;
    assert!(worker.verify_location(&old).is_err());
    Ok(())
}

#[test]
fn neither_linked_parents_nor_hard_links_can_supply_editor_targets() -> Result<()> {
    let (home, mut worker) = fixture()?;
    let board = worker.roots.config.join("board");
    let entry = board.join("plugin");
    fs::create_dir_all(&entry)?;
    fs::write(
        worker.roots.config.join("init.lua"),
        "require('plug').setup({{dir='board'}})",
    )?;
    let script = entry.join("main.lua");
    fs::write(&script, "orb.command('Run', function() end)")?;
    trust::record(&worker.roots, &[Identity::Local(board)])?;
    worker.dispatch(Job::Reload);
    let old = worker.location("board", Some("plugin/main.lua:1")).unwrap();
    let other = home.path().join("other");
    fs::rename(&entry, &other)?;
    symlink(&other, &entry)?;
    assert!(worker.verify_location(&old).is_err());
    fs::remove_file(&entry)?;
    fs::rename(&other, &entry)?;
    worker.verify_location(&old)?;
    fs::hard_link(&script, other)?;
    assert!(worker.verify_location(&old).is_err());
    Ok(())
}

#[test]
fn managed_snapshots_and_bundles_display_labels_without_an_editor_target() -> Result<()> {
    let (_home, mut worker) = fixture()?;
    let roots = &worker.roots;
    let repo = git_fixture::Repo::new();
    let source = repo.source().to_owned();
    let commit = repo.commit("plugin/main.lua", "orb.command('Run', function() end)");
    fs::write(
        roots.config.join("init.lua"),
        format!("require('plug').setup({{{{url='{source}'}}}})"),
    )?;
    {
        let _guard = store::writer(roots)?;
        crate::plugins::git::export(repo.path(), &commit, &repo.path().join("tree"))?;
        let entry = store::Entry {
            source: source.clone(),
            requested: "HEAD".into(),
            commit: commit.clone(),
        };
        store::materialize(roots, &entry, repo.path())?;
        let mut lock = store::Lock::default();
        lock.plugins.insert("waiting.orbmux".into(), entry);
        trust::record(roots, &[Identity::Git { source, commit }])?;
        store::publish(roots, &store::Lock::default(), &lock)?;
    }
    worker.dispatch(Job::Reload);
    for (owner, label) in [
        ("waiting.orbmux", "plugin/main.lua:1"),
        (
            crate::plugins::BUNDLED_DASHBOARD_ID,
            "plugin/dashboard.lua:1",
        ),
    ] {
        let location = worker
            .location(owner, Some(label))
            .context("missing location")?;
        assert_eq!(location.label, label);
        let error = worker.verify_location(&location).unwrap_err();
        assert!(error.to_string().contains("local checkout"), "{error:#}");
    }
    Ok(())
}

#[test]
fn a_lossy_lua_chunk_label_cannot_redirect_a_registration() -> Result<()> {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let (_home, mut worker) = fixture()?;
    let board = worker.roots.config.join("board");
    let entry = board.join("plugin");
    fs::create_dir_all(&entry)?;
    fs::write(
        worker.roots.config.join("init.lua"),
        "require('plug').setup({{dir='board'}})",
    )?;
    fs::write(
        entry.join(OsStr::from_bytes(b"\xff.lua")),
        "orb.command('Run', function() end)",
    )?;
    fs::write(entry.join("\u{fffd}.lua"), "-- other file")?;
    trust::record(&worker.roots, &[Identity::Local(board)])?;
    worker.dispatch(Job::Reload);
    let regs = &worker.callbacks("board")?.plugin.registrations;
    let location = worker
        .location("board", regs.commands["Run"].0.registration.as_deref())
        .context("missing label")?;
    assert!(worker.verify_location(&location).is_err());
    Ok(())
}

#[test]
fn modular_profile_reports_the_actual_keymap_file_and_independent_identity() -> Result<()> {
    let (_home, mut worker) = fixture()?;
    let config = worker.roots.config.join("lua/config");
    fs::create_dir_all(&config)?;
    let keys = config.join("keymaps.lua");
    fs::write(&keys, "orb.keymap.set('<prefix>r', function() end)")?;
    fs::write(
        worker.roots.config.join("plugin/keymaps.lua"),
        "orb.command('Other', function() end)",
    )?;
    worker.dispatch(Job::Reload);
    let owner = "config.keymaps";
    let plugin = worker.callbacks(owner)?.plugin;
    let location = worker
        .location(
            owner,
            plugin.registrations.keys["<prefix>r"].0.registration(),
        )
        .context("missing keymap location")?;
    assert_eq!(location.label, "lua/config/keymaps.lua:1");
    assert_eq!(worker.verify_location(&location)?, (keys.clone(), 1));
    let identity = crate::plugins::runtime::storage::identity::lookup;
    assert_ne!(
        identity(&worker.roots, owner)?,
        identity(&worker.roots, "keymaps.lua")?
    );
    let (sources, labels) = worker.instances.draft_sources(owner)?;
    assert!(labels[0].contains("lua/config/keymaps.lua"));
    let entry = &worker.instances.entries[owner];
    let frozen = super::super::api::Plugin::load(&entry.node, sources, 1)?;
    assert!(frozen.registrations.keys.contains_key("<prefix>r"));
    assert!(frozen.registrations.commands.is_empty());
    Ok(())
}
