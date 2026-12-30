use super::*;

const LAYOUT: &str = r#"
    require("plug").layout({columns={
        {name="file", plugin="file.lua", view="home"},
        {rows={
            {name="main", plugin="body.lua", view="home"},
            {name="log", plugin="body.lua", view="home", size=10},
        }},
    }})
"#;

const SOURCE: &str = r#"
    local count = 0
    orb.ui.dashboard("home", function()
        count = count + 1
        local n = count
        local b = orb.buf.get_or_create("view", {text=tostring(n)})
        return b, {render=function(c)
            c:text(1,1,tostring(n))
            c:buffer(2,1,c.width,c.height-1)
        end}
    end)
"#;

fn layout_fixture() -> Result<(tempfile::TempDir, Roots)> {
    let (home, roots) = fixture()?;
    fs::write(roots.config.join("init.lua"), LAYOUT)?;
    for owner in ["file.lua", "body.lua"] {
        fs::write(roots.config.join("plugin").join(owner), SOURCE)?;
    }
    Ok((home, roots))
}

fn mount(rt: &Runtime, route: Route, name: &str) -> Result<(u64, Box<BufferSpec>)> {
    rt.submit(Job::Window(route, name.into()))?;
    let reply = receive(rt);
    let Reply::Dashboard(r, panel, spec) = reply else {
        panic!("{reply:?}")
    };
    assert_eq!(r, route);
    Ok((panel, spec))
}

#[test]
fn named_mounts_use_prepared_factories_once_and_isolate_panel_callbacks() -> Result<()> {
    let (_home, roots) = layout_fixture()?;
    let rt = Runtime::start(roots, false);
    let initial = rt.initial()?;
    assert!(
        initial.dashboard.is_none() && initial.layout.is_some(),
        "{initial:?}"
    );
    let sibling = Route { pane: 8, ..ROUTE };
    // Mount in reverse order. Factory calls followed declaration order at preflight.
    let (log, second) = mount(&rt, sibling, "log")?;
    let (main, first) = mount(&rt, ROUTE, "main")?;
    assert_eq!((first.text.as_str(), second.text.as_str()), ("1", "2"));
    let (_, files) = mount(&rt, Route { pane: 9, ..ROUTE }, "file")?;
    assert_eq!(files.owner, "file.lua");
    assert_eq!(files.text, "1");
    let (_, clone) = mount(&rt, Route { pane: 10, ..ROUTE }, "log")?;
    assert_eq!(clone.text, "3");
    rt.submit(Job::Window(ROUTE, "missing".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    rt.submit(Job::Close(log))?;
    for (route, panel) in [(sibling, log), (sibling, main), (ROUTE, main)] {
        rt.submit(Job::Canvas(
            route,
            panel,
            canvas::Input::new(40, 4, StatusCounts::default()),
        ))?;
        let reply = receive(&rt);
        assert_eq!(
            matches!(&reply, Reply::Canvas(_, _, Ok(_))),
            route == ROUTE,
            "{reply:?}"
        );
    }
    Ok(())
}

#[test]
fn closing_a_tab_retires_all_its_callbacks_without_touching_a_sibling() -> Result<()> {
    let (_home, roots) = layout_fixture()?;
    let rt = Runtime::start(roots, false);
    rt.initial()?;
    let sibling = Route { pane: 8, ..ROUTE };
    let other = Route { pane: 9, ..ROUTE };
    let (main, _) = mount(&rt, ROUTE, "main")?;
    let (log, _) = mount(&rt, sibling, "log")?;
    let (survivor, _) = mount(&rt, other, "main")?;
    rt.submit(Job::ClosePanes(vec![ROUTE.pane, sibling.pane]))?;
    for (route, panel) in [(ROUTE, main), (sibling, log), (other, survivor)] {
        rt.submit(Job::Canvas(
            route,
            panel,
            canvas::Input::new(40, 4, StatusCounts::default()),
        ))?;
        assert_eq!(
            matches!(receive(&rt), Reply::Canvas(_, _, Ok(_))),
            route == other
        );
    }
    Ok(())
}

#[test]
fn layout_preflight_and_reload_are_atomic() -> Result<()> {
    let (_home, roots) = layout_fixture()?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    let init = roots.config.join("init.lua");
    let body = roots.config.join("plugin/body.lua");
    let (main, _) = mount(&rt, ROUTE, "main")?;
    for (config, source, expected) in [
        (LAYOUT.replace("log", "main"), SOURCE, "duplicate window"),
        (
            LAYOUT.replace("body.lua", "missing.lua"),
            SOURCE,
            "missing.lua",
        ),
        (LAYOUT.replace("home", "missing"), SOURCE, "missing"),
        (
            LAYOUT.to_owned(),
            "orb.ui.dashboard('home', function() error('broken') end)",
            "broken",
        ),
    ] {
        fs::write(&init, config)?;
        fs::write(&body, source)?;
        rt.submit(Job::Reload)?;
        let retained = registry(&rt);
        assert_eq!(retained.generation, initial.generation);
        assert_eq!(retained.layout, initial.layout);
        let error = retained.dashboard_reload_error.unwrap();
        assert!(error.contains(expected), "{error}");
        if expected == "duplicate window" {
            assert!(
                error
                    .chars()
                    .take(70)
                    .collect::<String>()
                    .contains(expected),
                "{error}"
            );
        }
        rt.submit(Job::Canvas(
            ROUTE,
            main,
            canvas::Input::new(40, 4, StatusCounts::default()),
        ))?;
        assert!(matches!(receive(&rt), Reply::Canvas(ROUTE, _, Ok(_))));
    }
    // A prepared but unmounted view also belongs to the retained generation.
    let (_, log) = mount(&rt, Route { pane: 8, ..ROUTE }, "log")?;
    assert_eq!(log.text, "2");
    fs::write(&body, SOURCE)?;
    rt.submit(Job::Reload)?;
    let fresh = registry(&rt);
    assert!(fresh.generation > initial.generation && fresh.dashboard_reload_error.is_none());
    rt.submit(Job::Window(ROUTE, "main".into()))?;
    let route = Route {
        generation: fresh.generation,
        ..ROUTE
    };
    assert_eq!(mount(&rt, route, "main")?.1.text, "1");
    Ok(())
}

#[test]
fn guarded_reload_keeps_windows_holding_input() -> Result<()> {
    let (_home, roots) = layout_fixture()?;
    let init = roots.config.join("init.lua");
    let rt = Runtime::start(roots, false);
    let old = rt.initial()?;
    let (main, _) = mount(&rt, ROUTE, "main")?;
    fs::write(&init, LAYOUT.replace("log", "activity"))?;
    for keep in [vec![Some("log".into())], vec![None]] {
        rt.submit(Job::ReloadKeeping(keep, Default::default()))?;
        let held = registry(&rt);
        assert_eq!(held.layout, old.layout);
        assert_eq!(held.generation, old.generation);
        assert!(held.dashboard_reload_error.unwrap().contains("draft"));
        rt.submit(Job::Canvas(
            ROUTE,
            main,
            canvas::Input::new(40, 4, StatusCounts::default()),
        ))?;
        assert!(matches!(receive(&rt), Reply::Canvas(ROUTE, _, Ok(_))));
    }
    rt.submit(Job::ReloadKeeping(
        vec![Some("main".into())],
        Default::default(),
    ))?;
    let changed = registry(&rt);
    assert!(changed.generation > old.generation && changed.dashboard_reload_error.is_none());
    // User-created siblings survive a reload without a layout edit.
    rt.submit(Job::ReloadKeeping(vec![None], Default::default()))?;
    let same = registry(&rt);
    assert!(same.generation > changed.generation && same.dashboard_reload_error.is_none());
    fs::write(&init, "")?;
    rt.submit(Job::ReloadKeeping(
        vec![Some("main".into())],
        Default::default(),
    ))?;
    assert_eq!(registry(&rt).generation, same.generation);
    rt.submit(Job::ReloadKeeping(vec![], Default::default()))?;
    let native = registry(&rt);
    assert!(native.layout.is_none() && native.generation > same.generation);
    fs::write(init, LAYOUT)?;
    rt.submit(Job::ReloadKeeping(vec![None, None], Default::default()))?;
    assert_eq!(registry(&rt).generation, native.generation);
    rt.submit(Job::ReloadKeeping(vec![None], Default::default()))?;
    let installed = registry(&rt);
    assert!(installed.layout.is_some() && installed.generation > native.generation);
    Ok(())
}

#[test]
fn failed_first_layout_does_not_mount_partial_windows() -> Result<()> {
    let (_home, roots) = layout_fixture()?;
    for spec in [
        "require('plug').layout({})".to_owned(),
        LAYOUT.replace("body.lua", "missing.lua"),
        LAYOUT.replace("view=\"home\", size=10", "view=\"unknown\", size=10"),
        format!("{LAYOUT} error('later failure')"),
    ] {
        fs::write(roots.config.join("init.lua"), &spec)?;
        let rt = Runtime::start(roots.clone(), false);
        let info = rt.initial()?;
        assert!(
            info.layout.is_none() && matches!(info.dashboard, Some(Err(_))),
            "{spec}"
        );
        rt.submit(Job::Window(ROUTE, "file".into()))?;
        assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    }
    Ok(())
}

#[test]
fn selected_lazy_owners_need_consent_and_do_not_activate_for_direct_launches() -> Result<()> {
    let (_home, roots) = layout_fixture()?;
    let local = roots.config.join("local");
    fs::create_dir_all(local.join("plugin"))?;
    fs::write(
        local.join("plugin/main.lua"),
        format!("orb.command('Open', function() end)\n{SOURCE}"),
    )?;
    let setup = "require('plug').setup({{dir='local',cmd='Open'}})";
    let init = roots.config.join("init.lua");
    fs::write(
        &init,
        format!("{setup}\n{}", LAYOUT.replace("body.lua", "local")),
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let blocked = rt.initial()?;
    assert!(matches!(blocked.dashboard, Some(Err(_))) && blocked.layout.is_none());
    assert_eq!(blocked.pending, [local.canonicalize()?]);
    trust::record(&roots, &[Identity::Local(local.canonicalize()?)])?;
    let clean = Runtime::start(roots.clone(), true).initial()?;
    assert!(clean.layout.is_none() && clean.dashboard.is_none() && clean.loaded.is_empty());
    let reader = Runtime::start_reader(roots.clone(), false).initial()?;
    assert!(reader.layout.is_none() && reader.dashboard.is_none());
    assert!(reader.deferred.iter().any(|name| name == "local"));
    rt.submit(Job::Reload)?;
    let enabled = registry(&rt);
    assert!(enabled.layout.is_some() && enabled.dashboard.is_none());
    assert!(enabled.loaded.contains_key("local"));
    fs::write(roots.state.join("approvals.json"), "[]")?;
    rt.submit(Job::Reload)?;
    let disabled = registry(&rt);
    assert!(disabled.generation > enabled.generation);
    assert!(disabled.layout.is_none() && matches!(disabled.dashboard, Some(Err(_))));
    assert!(!disabled.loaded.contains_key("local"));
    Ok(())
}

#[test]
fn revoking_one_owner_discards_the_whole_layout() -> Result<()> {
    let (_home, roots) = layout_fixture()?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    let (main, _) = mount(&rt, ROUTE, "main")?;
    let access = &initial.previews["file.lua"];
    assert!(access.grant() && access.revoke());
    rt.submit(Job::Window(ROUTE, "file".into()))?;
    let revoked = registry(&rt);
    assert!(revoked.layout.is_none() && matches!(revoked.dashboard, Some(Err(_))));
    assert!(revoked.recovering_layout);
    assert!(!revoked.loaded.contains_key("file.lua"));
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    rt.submit(Job::Canvas(
        ROUTE,
        main,
        canvas::Input::new(40, 4, StatusCounts::default()),
    ))?;
    assert!(matches!(receive(&rt), Reply::Canvas(ROUTE, _, Err(_))));
    // The disabled layout is still on screen. Neither a manual split nor
    // a named window may be silently dropped on the next reload.
    rt.submit(Job::ReloadKeeping(vec![None], Default::default()))?;
    assert!(
        registry(&rt)
            .dashboard_reload_error
            .unwrap()
            .contains("draft")
    );
    fs::write(roots.config.join("init.lua"), "")?;
    rt.submit(Job::ReloadKeeping(
        vec![Some("main".into())],
        Default::default(),
    ))?;
    assert!(
        registry(&rt)
            .dashboard_reload_error
            .unwrap()
            .contains("draft")
    );
    rt.submit(Job::Reload)?;
    let restored = registry(&rt);
    assert!(!restored.recovering_layout && restored.layout.is_none());
    assert_eq!(
        restored.dashboard.unwrap().unwrap().plugin,
        "bundled/dashboard"
    );
    Ok(())
}

#[test]
fn connections_mount_exports_per_window_and_require_a_personal_script() -> Result<()> {
    let (_home, roots) = layout_fixture()?;
    let init = roots.config.join("init.lua");
    let config = format!(
        "{LAYOUT}\nrequire('plug').connect({{script='links.lua',reader='main',allow={{main={{'log'}}}}}})"
    );
    fs::write(&init, &config)?;
    fs::write(
        roots.config.join("plugin/links.lua"),
        "orb.on('ThreadSelected', function(e) orb.call('main','show',e.thread) end)",
    )?;
    fs::write(
        roots.config.join("plugin/body.lua"),
        SOURCE.replace(
            "count = count + 1",
            "orb.export('show',function(value) return value end)",
        ),
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    assert!(
        initial.layout.is_some() && initial.diagnostics.is_empty(),
        "{:?}",
        initial.diagnostics
    );
    mount(&rt, ROUTE, "main")?;
    mount(&rt, Route { pane: 8, ..ROUTE }, "log")?;
    for invalid in [
        config.replace("links.lua", "../links.lua"),
        config.replace("reader='main'", "reader='unknown'"),
        config.replace("'log'", "'unknown'"),
    ] {
        fs::write(&init, invalid)?;
        rt.submit(Job::Reload)?;
        let failed = registry(&rt);
        assert!(failed.dashboard_reload_error.is_some() && failed.generation == initial.generation);
    }
    Ok(())
}

#[test]
fn export_results_use_the_callers_vm_and_recheck_scope_and_reload() -> Result<()> {
    use connections::{Scope, Signal, Window};
    use std::sync::Arc;
    let (_home, roots) = layout_fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        format!("{LAYOUT}\nrequire('plug').connect({{script='links.lua'}})"),
    )?;
    fs::write(
        roots.config.join("plugin/links.lua"),
        r#"
        orb.on("ThreadSelected", function(e)
          local expected = e.thread.execution_host
          orb.call("main","echo",e.thread,function(result,context)
            assert(result == expected and context.tab == "test")
            orb.call("log","receive",result)
          end)
        end)
        orb.on("WindowFocused", function() orb.call("main","chain") end)
    "#,
    )?;
    fs::write(
        roots.config.join("plugin/body.lua"),
        r#"
        orb.ui.dashboard("home", function()
          orb.export("echo",function(row) return row.execution_host end)
          orb.export("receive",function(value) assert(value == "two") end)
          orb.export("chain",function() orb.call("log","receive", "two") end)
          return orb.buf.get_or_create("test")
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    rt.initial()?;
    let (main, _) = mount(&rt, ROUTE, "main")?;
    let (log, _) = mount(&rt, Route { pane: 6, ..ROUTE }, "log")?;
    let row = Summary {
        execution_host: "two".into(),
        thread_id: "same".into(),
        session_id: "s".into(),
        session_host: "one".into(),
        online: true,
        ..Default::default()
    };
    let scope = |target: Summary| {
        Arc::new(Scope::new(
            1,
            "test".into(),
            0,
            vec![
                Window {
                    name: "file".into(),
                    pane: 9,
                    panel: None,
                    pinned: false,
                    visible: vec![row.clone()],
                },
                Window {
                    name: "main".into(),
                    pane: 5,
                    panel: Some(main),
                    pinned: false,
                    visible: vec![target],
                },
                Window {
                    name: "log".into(),
                    pane: 6,
                    panel: Some(log),
                    pinned: false,
                    visible: vec![row.clone()],
                },
            ],
        ))
    };
    let run = |scope, signal| -> Result<_> {
        rt.submit(Job::Connect(scope, vec![signal]))?;
        let reply = receive(&rt);
        let Reply::Connected(_, ids, error) = reply else {
            panic!("{reply:?}")
        };
        Ok((ids, error))
    };
    assert_eq!(
        run(scope(row.clone()), Signal::Selected(0))?,
        (vec![main, log], None)
    );
    for other in [
        Summary {
            execution_host: "one".into(),
            ..row.clone()
        },
        Summary {
            session_id: "other".into(),
            ..row.clone()
        },
        Summary {
            online: false,
            ..row.clone()
        },
    ] {
        let (ids, error) = run(scope(other), Signal::Selected(0))?;
        assert!(ids.is_empty() && error.unwrap().contains("scope"));
    }
    let (ids, error) = run(scope(row.clone()), Signal::Focus)?;
    assert_eq!(ids, [main]);
    assert!(error.unwrap().contains("not allowed"));
    let old = scope(row.clone());
    old.cancel();
    assert!(run(old, Signal::Selected(0))?.0.is_empty());
    rt.submit(Job::Reload)?;
    assert_eq!(registry(&rt).generation, 2);
    mount(
        &rt,
        Route {
            generation: 2,
            ..ROUTE
        },
        "main",
    )?;
    assert!(run(scope(row.clone()), Signal::Selected(0))?.0.is_empty());
    Ok(())
}
