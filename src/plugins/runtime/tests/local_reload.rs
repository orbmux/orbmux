use super::*;

#[test]
fn reload_protects_lua_region_ids_after_an_excerpt_but_keeps_host_thread_ids() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/board.lua"),
        r#"
        orb.command("Open",function()
            local b = orb.buf.get_or_create("cards", {editable=false})
            orb.view.open(b, {threads=true, regions=function(c, rows)
                c:region(rows[1].last_user_message or "public",1,1,1,1)
                c:thread(1,2,1,1,1)
            end})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    let registry = rt.initial()?;
    rt.submit(Job::Invoke(ROUTE, "Open".into()))?;
    let Reply::BufferOpen(_, panel, _) = receive(&rt) else {
        panic!("missing board")
    };
    let draw = |selected: Option<&str>| -> Result<_> {
        rt.submit(Job::Regions(
            ROUTE,
            panel,
            regions::Input {
                dashboard: None,
                width: 80,
                height: 10,
                initial: selected.is_none(),
                selected: selected.map(str::to_owned),
                movement: None,
                threads: vec![Summary {
                    execution_host: "host".into(),
                    thread_id: "thread".into(),
                    online: true,
                    last_user_message: Some("private-marker".into()),
                    ..Default::default()
                }],
                query: None,
            },
        ))?;
        let Reply::Regions(_, _, result) = receive(&rt) else {
            panic!("missing layout")
        };
        result.map_err(anyhow::Error::msg)
    };
    let public = draw(None)?;
    assert_eq!(public.selected.as_deref(), Some("public"));
    assert!(!public.private_selection);
    assert!(registry.previews["board.lua"].grant());
    let private = draw(None)?;
    assert_eq!(private.selected.as_deref(), Some("private-marker"));
    assert!(private.private_selection);
    let bound = draw(Some("host/thread"))?;
    assert_eq!(bound.selected.as_deref(), Some("host/thread"));
    assert!(!bound.private_selection);
    Ok(())
}

#[test]
fn local_reload_only_reuses_region_state_for_the_same_document_and_mode() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("board");
    fs::create_dir_all(dir.join("plugin"))?;
    trust::record(&roots, &[Identity::Local(dir.canonicalize()?)])?;
    fs::write(
        roots.config.join("init.lua"),
        r#"require('plug').setup({{dir="board"}})"#,
    )?;
    let script = dir.join("plugin/board.lua");
    let board = r#"
        orb.view.define("main",function()
            local b = orb.buf.get_or_create("cards", {editable=false})
            return b, {threads=true, filter=true, regions=function(c, rows, query)
                c:text(1,1,"query=" .. (query or "off"))
                c:thread(1,2,1,1,1)
                c:region("card",3,1,1,1)
            end}
        end)
        orb.command("Open",function() orb.view.show("main") end)
    "#;
    fs::write(&script, board)?;
    let rt = Runtime::start(roots, false);
    assert!(rt.initial()?.diagnostics.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Open".into()))?;
    let Reply::BufferOpen(_, mut panel, _) = receive(&rt) else {
        panic!("missing board")
    };
    for (name, filter, expected_query, expected_selection) in [
        ("cards", true, "query=old", Some("card")),
        ("notes", true, "query=", None),
        ("notes", false, "query=off", None),
    ] {
        fs::write(
            &script,
            board
                .replace("cards", name)
                .replace("filter=true", &format!("filter={filter}")),
        )?;
        let frame = reload::Frame {
            width: 80,
            height: 10,
            query: Some("old".into()),
            selected: Some("card".into()),
            threads: vec![Summary {
                execution_host: "host".into(),
                thread_id: "thread".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        rt.submit(Job::ReloadLocal(Box::new(reload::Request {
            name: "board".into(),
            frames: BTreeMap::from([(panel, frame)]),
            ..Default::default()
        })))?;
        let Reply::LocalReload(update) = receive(&rt) else {
            panic!("missing reload")
        };
        assert_eq!(update.error, None);
        let replacement = &update.panels[&panel];
        let layout = replacement.regions.as_ref().unwrap();
        assert_eq!(layout.drawings[0].text, expected_query);
        assert_eq!(layout.selected.as_deref(), expected_selection);
        panel = replacement.id;
    }
    Ok(())
}

#[test]
fn local_reload_checks_public_entries_composer_and_new_status_before_commit() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("roles");
    fs::create_dir_all(dir.join("plugin"))?;
    trust::record(&roots, &[Identity::Local(dir.canonicalize()?)])?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
        local plug = require('plug')
        plug.setup({{dir="roles"}})
        plug.reader({plugin="roles", view="main"})
        plug.composer({plugin="roles", view="main"})
    "#,
    )?;
    let script = dir.join("plugin/roles.lua");
    let source = r#"
        orb.ui.reader("main", function(v)
            if #v.entries > 0 then READER end
            return {"transcript"}
        end)
        orb.ui.composer("main", function(v)
            if v.width == 43 then COMPOSER end
            return {rows={"editor"}}
        end)
    "#;
    let good = source.replace("READER", "").replace("COMPOSER", "");
    fs::write(&script, &good)?;
    let rt = Runtime::start(roots, false);
    let initial = rt.initial()?;
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    let reload = |code: &str| -> Result<_> {
        fs::write(&script, code)?;
        let view = reader::View {
            address: "one/thread".into(),
            revision: "1".into(),
            width: 43,
            height: 10,
            following: true,
            anchor: None,
            line: 0,
            pending: None,
            target: None,
            review: false,
        };
        let entry = reader::Entry {
            id: "one".into(),
            kind: "message",
            text: None,
        };
        rt.submit(Job::ReloadLocal(Box::new(reload::Request {
            name: "roles".into(),
            readers: BTreeMap::from([(5, (view, vec![entry]))]),
            composers: BTreeMap::from([(
                5,
                composer::View {
                    kind: "prompt",
                    width: 43,
                    height: 10,
                },
            )]),
            statuslines: BTreeMap::from([(5, (StatusCounts::default(), 43))]),
            ..Default::default()
        })))?;
        let Reply::LocalReload(result) = receive(&rt) else {
            panic!("missing result")
        };
        Ok(result)
    };
    for bad in [
        source
            .replace("READER", "error('entry')")
            .replace("COMPOSER", ""),
        source
            .replace("READER", "")
            .replace("COMPOSER", "error('narrow')"),
        format!("{good}\norb.ui.statusline(function() error('draw') end)"),
    ] {
        let update = reload(&bad)?;
        assert!(update.error.is_some());
        assert!(update.changed.is_empty() && update.roles.is_empty());
        assert!(update.registry.statusline.is_none());
    }
    let update = reload(&format!(
        "{good}\norb.ui.statusline(function() return 'ready' end)"
    ))?;
    assert_eq!(update.error, None);
    let output = &update.roles[&5];
    assert!(output.reader.is_some() && output.composer.is_some());
    assert_eq!(output.statusline.as_deref(), Some("ready"));
    Ok(())
}

#[test]
fn local_reload_validates_every_mount_and_retires_only_replaced_panel_ids() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("board");
    fs::create_dir_all(dir.join("plugin"))?;
    trust::record(&roots, &[Identity::Local(dir.canonicalize()?)])?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
        local plug = require('plug')
        plug.setup({{dir="board"}})
        plug.dashboard({plugin="board", view="home"})
    "#,
    )?;
    let script = dir.join("plugin/board.lua");
    let source = r#"
        orb.ui.dashboard("home", function()
          return orb.buf.get_or_create("home"), {render=function(c)
            if c.width == 31 then error("narrow draw") end
            c:buffer(1,1,c.width,c.height)
          end}
        end)
    "#;
    let good = source.replace("31", "99");
    fs::write(&script, &good)?;
    fs::write(
        roots.config.join("plugin/other.lua"),
        r#"
        local count = 0
        orb.command("Other", function()
          orb.view.open(orb.buf.get_or_create("other"), {render=function(c)
            count = count + 1
            c:text(1,1,tostring(count))
            c:buffer(2,1,c.width,c.height-1)
          end})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    let initial = rt.initial()?;
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    assert!(initial.previews["board"].grant());
    assert!(initial.previews["other.lua"].grant());
    let other = Route { pane: 7, ..ROUTE };
    rt.submit(Job::Invoke(other, "Other".into()))?;
    let Reply::BufferOpen(_, unrelated, _) = receive(&rt) else {
        panic!("missing other")
    };
    let mut frames = BTreeMap::new();
    let mut mounts = Vec::new();
    for (pane, width) in [(5, 80), (6, 31)] {
        let route = Route { pane, ..ROUTE };
        rt.submit(Job::Dashboard(route))?;
        let Reply::Dashboard(_, id, _) = receive(&rt) else {
            panic!("missing mount")
        };
        frames.insert(
            id,
            reload::Frame {
                width,
                height: 12,
                ..Default::default()
            },
        );
        mounts.push((route, id));
    }
    let reload = |count: usize| -> Result<_> {
        rt.submit(Job::ReloadLocal(Box::new(reload::Request {
            name: "board".into(),
            frames: frames.clone(),
            ..Default::default()
        })))?;
        // This draw is already queued with the old generation and panel ID
        // when the client receives the new registrations.
        rt.submit(Job::Canvas(
            other,
            unrelated,
            canvas::Input::new(60, 12, Default::default()),
        ))?;
        let Reply::LocalReload(result) = receive(&rt) else {
            panic!("missing result")
        };
        let Reply::Canvas(route, id, Ok(canvas)) = receive(&rt) else {
            panic!("unrelated draw lost")
        };
        assert_eq!((route, id), (other, unrelated));
        assert_eq!(canvas.drawings[0].text, count.to_string());
        assert!(initial.previews["other.lua"].granted());
        Ok(result)
    };
    fs::write(
        &script,
        "orb.ui.dashboard('home',function() error('failed factory') end)",
    )?;
    let failed = reload(1)?;
    assert!(failed.error.unwrap().contains("failed factory"));
    assert!(failed.changed.is_empty() && failed.panels.is_empty());
    fs::write(&script, source)?;
    let failed = reload(2)?;
    assert!(failed.error.unwrap().contains("narrow draw"));
    assert!(failed.panels.is_empty());
    assert!(initial.previews["board"].granted());
    for (route, id) in &mounts {
        rt.submit(Job::Canvas(
            *route,
            *id,
            canvas::Input::new(31, 12, Default::default()),
        ))?;
        assert!(matches!(receive(&rt), Reply::Canvas(_, _, Ok(_))));
    }
    fs::write(&script, good)?;
    let update = reload(3)?;
    assert_eq!(update.error, None);
    assert_eq!(update.registry.generation, initial.generation);
    assert!(initial.previews["board"].retired());
    assert_eq!(update.panels.len(), 2);
    for (route, id) in mounts {
        let fresh = &update.panels[&id];
        assert_ne!(fresh.id, id);
        assert!(fresh.canvas.is_some());
        rt.submit(Job::Canvas(
            route,
            id,
            canvas::Input::new(31, 12, Default::default()),
        ))?;
        assert!(matches!(receive(&rt), Reply::Canvas(_, _, Err(_))));
    }
    Ok(())
}
