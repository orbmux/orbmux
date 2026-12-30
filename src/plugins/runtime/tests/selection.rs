use super::*;

fn board() -> Result<(tempfile::TempDir, Roots)> {
    let (dir, roots) = fixture()?;
    let local = roots.config.join("working");
    fs::create_dir_all(local.join("plugin"))?;
    fs::write(
        local.join("plugin/board.lua"),
        "orb.command('Board',function() end)",
    )?;
    trust::record(&roots, &[Identity::Local(local.canonicalize()?)])?;
    let specs = roots.config.join("lua/plugins");
    fs::create_dir_all(&specs)?;
    fs::write(specs.join("z.lua"), "return {{dir='working',name='board'}}")?;
    fs::write(
        roots.config.join("plug-lock.json"),
        r#"{"version":1,"plugins":{}}"#,
    )?;
    Ok((dir, roots))
}

#[test]
fn conflict_keeps_the_live_source_until_revoked_and_cold_start_offers_recovery() -> Result<()> {
    let (_dir, roots) = board()?;
    let approvals = roots.state.join("approvals.json");
    let only_board = fs::read(&approvals)?;
    let library = roots.config.join("library");
    fs::create_dir_all(library.join("plugin"))?;
    fs::write(library.join("plugin/base.lua"), "")?;
    trust::record(&roots, &[Identity::Local(library.canonicalize()?)])?;
    fs::write(
        roots.config.join("lua/plugins/z.lua"),
        "return {{dir='working',name='board',dependencies={{dir='library'}}}}",
    )?;
    let lock = roots.config.join("plug-lock.json");
    let before = (fs::read(&approvals)?, fs::read(&lock)?);
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    assert_eq!(initial.commands["Board"].owner, "board");
    // Make the competing source sort first. The live VM must survive even
    // when the first declared source is different from the one it approved.
    fs::write(
        roots.config.join("lua/plugins/a.lua"),
        "return {'other/board'}",
    )?;
    fs::write(
        roots.config.join("working/plugin/board.lua"),
        "orb.command('Edited',function() end)",
    )?;
    rt.submit(Job::Reload)?;
    let held = registry(&rt);
    assert_eq!(initial.generation, held.generation);
    assert!(held.commands.contains_key("Board"));
    assert!(held.loaded.contains_key("library"));
    assert!(!held.commands.contains_key("Edited"));
    let reason = held.dashboard_reload_error.unwrap();
    for part in ["a.lua", "z.lua", "--clean"] {
        assert!(reason.contains(part), "{reason}");
    }

    let cold = Runtime::start(roots.clone(), false).initial()?;
    assert!(cold.commands.is_empty());
    let recovery = cold.dashboard.unwrap().unwrap_err();
    for part in ["a.lua", "z.lua", "--clean"] {
        assert!(recovery.contains(part), "{recovery}");
    }
    assert_eq!((fs::read(&approvals)?, fs::read(&lock)?), before);
    // Neither an omitted dependency nor a setting from the rejected source
    // can change the live dependency. A real grant revocation still can.
    fs::write(
        roots.config.join("lua/plugins/a.lua"),
        "return {{'other/board',dependencies={{dir='library',enabled=false}}}}",
    )?;
    rt.submit(Job::Reload)?;
    let held = registry(&rt);
    assert!(held.commands.contains_key("Board"));
    assert!(held.loaded.contains_key("library"));
    fs::write(approvals, only_board)?;
    rt.submit(Job::Reload)?;
    let revoked = registry(&rt);
    assert!(!revoked.commands.contains_key("Board"));
    assert!(!revoked.loaded.contains_key("board"));
    assert!(!revoked.loaded.contains_key("library"));
    Ok(())
}

#[test]
fn rejected_disable_cannot_evict_the_live_plugin_by_file_order() -> Result<()> {
    for file in ["zz.lua", "a.lua"] {
        let (_dir, roots) = board()?;
        let rt = Runtime::start(roots.clone(), false);
        assert!(rt.initial()?.commands.contains_key("Board"));
        fs::write(
            roots.config.join("lua/plugins").join(file),
            "return {{'other/board',enabled=false}}",
        )?;
        rt.submit(Job::Reload)?;
        let held = registry(&rt);
        assert!(held.dashboard_reload_error.unwrap().contains(file));
        assert!(held.commands.contains_key("Board"), "{file}");

        fs::write(roots.state.join("approvals.json"), "[]")?;
        rt.submit(Job::Reload)?;
        assert!(!registry(&rt).commands.contains_key("Board"), "{file}");
    }
    Ok(())
}

#[test]
fn named_reload_cannot_stage_a_disputed_identity_or_retire_its_authorized_owner() -> Result<()> {
    let (_dir, roots) = board()?;
    let rt = Runtime::start(roots.clone(), false);
    assert!(rt.initial()?.commands.contains_key("Board"));
    fs::write(
        roots.config.join("lua/plugins/a.lua"),
        "return {{'other/board',enabled=false}}",
    )?;
    rt.submit(Job::ReloadLocal(Box::new(reload::Request {
        name: "board".into(),
        ..Default::default()
    })))?;
    let Reply::LocalReload(update) = receive(&rt) else {
        panic!("missing local reload")
    };
    assert!(update.changed.is_empty());
    assert!(update.registry.commands.contains_key("Board"));
    let reason = update.error.unwrap();
    assert!(
        reason.contains("a.lua") && reason.contains("z.lua"),
        "{reason}"
    );
    Ok(())
}

#[test]
fn incompatible_api_blocks_validation_and_preserves_the_previous_vm() -> Result<()> {
    let (_dir, roots) = board()?;
    let consumer = roots.config.join("reader");
    fs::create_dir_all(consumer.join("plugin"))?;
    fs::write(consumer.join("plugin/reader.lua"), "")?;
    trust::record(&roots, &[Identity::Local(consumer.canonicalize()?)])?;
    fs::write(
        roots.config.join("lua/plugins/reader.lua"),
        "return {{dir='reader',cmd='Read',dependencies={{dir='working',name='board'}}}}",
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let old = rt.initial()?;
    assert_eq!(old.deferred, ["reader"]);
    fs::write(
        roots.config.join("lua/plugins/z.lua"),
        "return {{dir='working',name='board',api=99}}",
    )?;
    let graph = graph::resolve(&config::read(&roots)?);
    let paths = BTreeMap::from([("board".into(), roots.config.join("working"))]);
    let failure = validate(&roots, &old.lock, &graph, &paths, true).unwrap_err();
    assert!(failure.to_string().contains("99"), "{failure}");
    rt.submit(Job::Reload)?;
    let held = registry(&rt);
    assert_eq!(old.generation, held.generation);
    assert!(held.commands.contains_key("Board"));
    assert!(!held.commands.contains_key("Read"));
    assert!(held.dashboard_reload_error.unwrap().contains("99"));
    Ok(())
}

#[test]
fn rejected_api_does_not_leave_a_trigger_to_start_unchecked_code() -> Result<()> {
    let (_dir, roots) = board()?;
    let file = roots.config.join("lua/plugins/z.lua");
    let lazy = "return {{dir='working',name='board',cmd='Board'}}";
    fs::write(&file, lazy)?;
    let rt = Runtime::start(roots, false);
    assert_eq!(rt.initial()?.deferred, ["board"]);
    fs::write(&file, lazy.replace("cmd=", "api=99,cmd="))?;
    rt.submit(Job::Reload)?;
    let blocked = registry(&rt);
    assert!(blocked.deferred.is_empty());
    assert!(!blocked.commands.contains_key("Board"));

    fs::write(file, lazy)?;
    rt.submit(Job::Reload)?;
    let fixed = registry(&rt);
    assert_eq!(fixed.deferred, ["board"]);
    assert!(fixed.commands.contains_key("Board"));
    Ok(())
}
