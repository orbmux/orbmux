use super::*;

const SETUP: &str = r#"
    local plug=require("plug")
    plug.setup({{dir="board", dependencies={{dir="lib"}}}})
"#;

const BOARD: &str = r#"
    local state, views = "setup", {}
    orb.lifecycle({
      on_load=function() assert(state=="setup") state="cold" end,
      on_save=function() return {version=1, state=state, views=views} end,
      on_restore=function(old)
        assert(state=="cold" and old.version==1)
        state=old.state.."+" views=old.views
      end,
      on_unload=function() error("board cleanup") end,
    })
    orb.view.define("main",function()
      local id=orb.view.id()
      views[id]=views[id] or "new"
      local b=orb.buf.get_or_create("cards",{text=id})
      orb.keymap.set("x",function() views[id]="changed" end, {buffer=b,desc=state..views[id]})
      return b
    end)
    orb.command("Open",function() orb.view.show("main") end)
"#;

fn project() -> Result<(tempfile::TempDir, Roots)> {
    let (dir, roots) = fixture()?;
    fs::write(roots.config.join("init.lua"), SETUP)?;
    for (name, script) in [
        ("board", BOARD),
        (
            "lib",
            r#"
        orb.lifecycle({on_unload=function() error("library cleanup") end})
    "#,
        ),
    ] {
        let path = roots.config.join(name);
        fs::create_dir_all(path.join("plugin"))?;
        fs::write(path.join("plugin/init.lua"), script)?;
        trust::record(&roots, &[Identity::Local(path.canonicalize()?)])?;
    }
    Ok((dir, roots))
}

fn reload(rt: &Runtime, name: &str) -> Result<Box<reload::Update>> {
    rt.submit(Job::ReloadLocal(Box::new(reload::Request {
        name: name.into(),
        ..Default::default()
    })))?;
    let Reply::LocalReload(update) = receive(rt) else {
        panic!("missing local reload")
    };
    Ok(update)
}

#[test]
fn lifecycle_transfers_once_before_factory_and_retires_dependents_first() -> Result<()> {
    let (_dir, roots) = project()?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    let mut windows = vec![];
    for pane in [7, 9] {
        let route = Route { pane, ..ROUTE };
        rt.submit(Job::Invoke(route, "Open".into()))?;
        let Reply::BufferOpen(_, id, spec) = receive(&rt) else {
            panic!("missing view")
        };
        assert_eq!(spec.mappings[&'x'], "coldnew");
        windows.push((id, spec.text.clone()));
    }
    assert_ne!(windows[0].1, windows[1].1);
    rt.submit(Job::BufferKey(
        Route { pane: 7, ..ROUTE },
        windows[0].0,
        BufferKey {
            key: 'x',
            revision: 0,
            row: 1,
            column: 1,
            line: String::new(),
        },
    ))?;
    assert!(matches!(receive(&rt), Reply::BufferEdit(..)));
    let result = reload(&rt, "lib")?;
    assert_eq!(result.error, None);
    for ((id, key), expected) in windows.iter().zip(["cold+changed", "cold+new"]) {
        let panel = &result.panels[id];
        assert_eq!(&panel.spec.text, key);
        assert_eq!(panel.spec.mappings[&'x'], expected);
    }
    let cleanup: Vec<_> = result
        .registry
        .diagnostics
        .iter()
        .filter(|s| s.contains("on_unload"))
        .collect();
    assert_eq!(cleanup.len(), 2, "{:?}", result.registry.diagnostics);
    assert!(cleanup[0].contains("board") && cleanup[1].contains("lib"));
    // A profile reload starts with clean state. Disabling both sources
    // must tear them down in the former dependency order.
    rt.submit(Job::Reload)?;
    let fresh = registry(&rt);
    assert!(fresh.commands.contains_key("Open"));
    rt.submit(Job::Invoke(ROUTE2, "Open".into()))?;
    let Reply::BufferOpen(_, _, spec) = receive(&rt) else {
        panic!("missing fresh view")
    };
    assert_eq!(spec.mappings[&'x'], "coldnew");
    fs::write(roots.config.join("init.lua"), "require('plug').setup({})")?;
    rt.submit(Job::Reload)?;
    let disabled = registry(&rt);
    assert!(!disabled.commands.contains_key("Open"));
    assert_eq!(
        disabled
            .diagnostics
            .iter()
            .filter(|s| s.contains("on_unload"))
            .count(),
        2
    );
    rt.submit(Job::Reload)?;
    assert!(
        !registry(&rt)
            .diagnostics
            .iter()
            .any(|s| s.contains("on_unload"))
    );
    Ok(())
}

const ROUTE2: Route = Route {
    generation: 2,
    ..ROUTE
};

#[test]
fn lifecycle_failed_stages_keep_old_callbacks_and_retry_the_same_state() -> Result<()> {
    let (_dir, roots) = project()?;
    let script = roots.config.join("board/plugin/init.lua");
    let rt = Runtime::start(roots, false);
    let initial = rt.initial()?;
    assert!(
        initial.commands.contains_key("Open"),
        "{:?}",
        initial.diagnostics
    );
    for bad in [
        "error('bad restore')",
        "while true do end",
        "orb.thread.compose()",
    ] {
        fs::write(&script, BOARD.replace("views=old.views", bad))?;
        let failed = reload(&rt, "board")?;
        assert!(
            failed
                .error
                .as_deref()
                .is_some_and(|s| s.contains("on_restore")),
            "{:?}",
            failed.error
        );
        assert!(failed.changed.is_empty());
        assert!(
            !failed
                .registry
                .diagnostics
                .iter()
                .any(|s| s.contains("on_unload"))
        );
        assert!(failed.registry.commands.contains_key("Open"));
    }
    fs::write(&script, BOARD)?;
    let update = reload(&rt, "board")?;
    assert!(update.error.is_none());
    rt.submit(Job::Invoke(ROUTE, "Open".into()))?;
    let Reply::BufferOpen(_, _, spec) = receive(&rt) else {
        panic!("missing view after repair")
    };
    assert_eq!(spec.mappings[&'x'], "cold+new");
    Ok(())
}

#[test]
fn lifecycle_revocation_between_restore_and_commit_retires_the_group() -> Result<()> {
    for revoke_source in [false, true] {
        let (_home, roots) = project()?;
        let (tx, _rx) = mpsc::sync_channel(4);
        let mut worker = Worker::new(roots.clone(), false, false, tx, CallbackErrors::default());
        worker.reload(&[]);
        let access = &worker.info.previews["lib"];
        assert!(access.grant());
        let instances = &mut worker.instances;
        let staged = instances.stage_reload(&roots, &worker.info, &worker.leases, "lib", None)?;
        if revoke_source {
            fs::write(roots.state.join("approvals.json"), "[]")?;
        } else {
            assert!(access.revoke());
        }
        assert!(
            instances
                .commit_reload(&roots, &worker.info, &worker.leases, staged)
                .is_err()
        );
        let revoked = instances.revoke_invalid(&roots, &worker.info, &worker.leases);
        assert!(revoked.contains("lib") && revoked.contains("board"));
        assert!(!instances.entries.contains_key("board"));
    }
    Ok(())
}
