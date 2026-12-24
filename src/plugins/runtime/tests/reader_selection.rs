use super::*;

#[test]
fn reader_registration_checks_the_name_callback_timing_and_shared_limit() -> Result<()> {
    let (_home, roots) = fixture()?;
    let script = roots.config.join("plugin/check.lua");
    let source = r#"
        local function unused() error("dormant reader called") end
        orb.ui.reader("same", unused)
        orb.ui.dashboard("same", unused)
        orb.command("Late", function() orb.ui.reader("late", unused) end)
    "#;
    fs::write(&script, source)?;
    let rt = Runtime::start(roots.clone(), false);
    let first = rt.initial()?;
    assert!(first.diagnostics.is_empty(), "{:?}", first.diagnostics);
    rt.submit(Job::Invoke(ROUTE, "Late".into()))?;
    assert!(
        matches!(receive(&rt), Reply::Error(Some(ROUTE), msg) if msg.contains("registrations are closed"))
    );
    for (body, expected) in [
        ("orb.ui.reader(1, unused)", "string"),
        ("orb.ui.reader('../escape', unused)", "reader view name"),
        ("orb.ui.reader('late', false)", "function"),
        ("orb.ui.reader('late', unused, false)", "reader(name"),
        ("orb.ui.reader('same', unused)", "duplicate reader"),
        (
            "for i = 1, 254 do orb.ui.reader('r'..i, unused) end",
            "too many plugin registrations",
        ),
    ] {
        fs::write(&script, format!("{source}\n{body}"))?;
        let broken = Runtime::start(roots.clone(), false).initial()?;
        assert!(
            broken
                .diagnostics
                .iter()
                .any(|message| message.contains(expected)),
            "{body}: {:?}",
            broken.diagnostics
        );
        assert!(!broken.loaded.contains_key("check.lua"));
    }
    Ok(())
}

#[test]
fn direct_and_dashboard_launches_share_a_reader_except_in_clean_mode() -> Result<()> {
    let (_home, roots) = fixture()?;
    for start in [Runtime::start, Runtime::start_reader] {
        let clean = start(roots.clone(), true).initial()?;
        assert!(clean.reader.is_none() && clean.dashboard.is_none());
        let initial = start(roots.clone(), false).initial()?;
        assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
        assert!(initial.graph.nodes.is_empty() && initial.loaded.is_empty());
        let choice = initial.reader.unwrap().unwrap();
        assert_eq!(choice.plugin, "bundled/reader");
        assert_eq!(choice.view, "reader");
    }
    Ok(())
}

#[test]
fn malformed_profile_cannot_enable_a_bundled_reader() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        "require('plug').reader(false) error('bad profile')",
    )?;
    let initial = Runtime::start_reader(roots, false).initial()?;
    assert!(matches!(initial.reader, Some(Err(message)) if message.contains("bad profile")));
    assert!(initial.dashboard.is_none());
    Ok(())
}

#[test]
fn failed_reader_replacements_keep_the_active_or_disabled_choice() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let script = roots.config.join("plugin/mine.lua");
    let config = "require('plug').reader({plugin='mine.lua',view='book'})";
    let source = r#"
        orb.ui.reader("book", function(view)
          return {{text="Book "..view.address}, "transcript"}
        end)
    "#;
    fs::write(&init, config)?;
    fs::write(&script, source)?;
    let rt = Runtime::start_reader(roots.clone(), false);
    let first = rt.initial()?;
    let choice = first.reader.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(choice.plugin, "mine.lua");
    assert_eq!(choice.view, "book");
    for (spec, body) in [
        ("require('plug').reader(true)", source),
        (
            config,
            "orb.ui.reader('other', function() error('other') end)",
        ),
        (
            config,
            "orb.ui.reader('book', function() error('broken') end)",
        ),
        (
            config,
            "orb.ui.reader('book', function() return {'header'} end)",
        ),
        (config, "invalid syntax!"),
    ] {
        fs::write(&init, spec)?;
        fs::write(&script, body)?;
        rt.submit(Job::Reload)?;
        let held = registry(&rt);
        assert_eq!(held.generation, first.generation);
        assert_eq!(held.reader, first.reader);
        assert!(held.dashboard_reload_error.is_some());
        assert!(held.dashboard.is_none());
        let view = reader::View {
            address: "host/thread".into(),
            revision: "revision".into(),
            width: 80,
            height: 24,
            following: true,
            anchor: None,
            line: 0,
            review: false,
            target: None,
            pending: None,
        };
        let (tx, rx) = mpsc::channel();
        rt.submit(Job::Reader(
            ROUTE,
            Box::new(reader::Job::Render(view, vec![], None, tx)),
        ))?;
        let layout = rx.recv_timeout(Duration::from_secs(3))?.unwrap();
        assert!(
            matches!(layout.above.as_slice(), [crate::ui::thread::Region::Text(label)] if label == "Book host/thread")
        );
    }
    fs::write(&script, source)?;
    fs::write(&init, "require('plug').reader(false)")?;
    rt.submit(Job::Reload)?;
    let off = registry(&rt);
    assert!(matches!(off.reader, Some(Err(ref msg)) if msg.contains("disabled")));
    assert!(off.generation > first.generation);
    fs::write(
        &init,
        "require('plug').reader({plugin='missing.lua',view='book'})",
    )?;
    rt.submit(Job::Reload)?;
    let held = registry(&rt);
    assert_eq!(held.generation, off.generation);
    assert_eq!(held.reader, off.reader);

    let fresh = Runtime::start(roots, false).initial()?;
    assert!(matches!(fresh.reader, Some(Err(ref msg)) if msg.contains("missing.lua")));
    assert_eq!(
        fresh.dashboard.unwrap().unwrap().plugin,
        "bundled/dashboard"
    );
    Ok(())
}

#[test]
fn losing_the_reader_instance_keeps_an_independent_dashboard() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let config = r#"
        local plug = require('plug')
        plug.dashboard({plugin='main.lua',view='dashboard'})
        plug.reader({plugin='mine.lua',view='reader'})
    "#;
    fs::write(&init, config)?;
    fs::write(
        roots.config.join("plugin/main.lua"),
        crate::plugins::BUNDLED_DASHBOARD,
    )?;
    fs::write(
        roots.config.join("plugin/mine.lua"),
        crate::plugins::BUNDLED_READER,
    )?;
    let rt = Runtime::start(roots, false);
    let first = rt.initial()?;
    assert_eq!(
        first.reader.as_ref().unwrap().as_ref().unwrap().plugin,
        "mine.lua"
    );
    assert_eq!(
        first.dashboard.as_ref().unwrap().as_ref().unwrap().plugin,
        "main.lua"
    );
    let previews = &first.previews["mine.lua"];
    assert!(previews.grant() && previews.revoke());
    rt.submit(Job::Dashboard(ROUTE))?;
    let revoked = registry(&rt);
    assert!(matches!(revoked.reader, Some(Err(_))));
    assert!(!revoked.loaded.contains_key("mine.lua"));
    assert_eq!(first.dashboard, revoked.dashboard);
    assert!(matches!(receive(&rt), Reply::Dashboard(ROUTE, _, spec) if spec.owner == "main.lua"));
    rt.submit(Job::Reload)?;
    let restored = registry(&rt);
    assert_eq!(first.reader, restored.reader);
    assert!(!restored.previews["mine.lua"].granted());
    Ok(())
}

#[test]
fn selected_reader_activates_a_lazy_owner_on_direct_launch() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let local = roots.config.join("local");
    fs::create_dir_all(local.join("plugin"))?;
    fs::write(
        local.join("plugin/main.lua"),
        r#"
        orb.command("Open", function() end)
        orb.command("WhileLoaded", function() end)
        "#,
    )?;
    trust::record(&roots, &[Identity::Local(local.canonicalize()?)])?;
    let setup = "require('plug').setup({{dir='local',cmd='Open'}})";
    fs::write(
        &init,
        format!("{setup}\nrequire('plug').reader({{plugin='local',view='book'}})"),
    )?;
    let rt = Runtime::start_reader(roots.clone(), false);
    let first = rt.initial()?;
    assert!(first.dashboard.is_none());
    assert!(
        first.commands.contains_key("WhileLoaded"),
        "{:?}",
        first.diagnostics
    );
    assert!(matches!(first.reader, Some(Err(ref msg)) if msg.contains("book")));
    fs::write(init, setup)?;
    rt.submit(Job::Reload)?;
    let next = registry(&rt);
    assert!(next.deferred.iter().any(|name| name == "local"));
    assert!(!next.commands.contains_key("WhileLoaded"));
    Ok(())
}

#[test]
fn a_revoked_local_checkout_cannot_survive_a_failed_reader_reload() -> Result<()> {
    let (_home, roots) = fixture()?;
    let local = roots.config.join("local");
    fs::create_dir_all(local.join("plugin"))?;
    fs::write(
        local.join("plugin/main.lua"),
        crate::plugins::BUNDLED_READER,
    )?;
    trust::record(&roots, &[Identity::Local(local.canonicalize()?)])?;
    fs::write(
        roots.config.join("init.lua"),
        "local p = require('plug') p.setup({{dir='local'}}) p.reader({plugin='local', view='reader'})",
    )?;
    let rt = Runtime::start_reader(roots.clone(), false);
    let first = rt.initial()?;
    assert_eq!(first.reader.unwrap().unwrap().plugin, "local");
    fs::write(roots.state.join("approvals.json"), "[]")?;
    rt.submit(Job::Reload)?;
    let revoked = registry(&rt);
    assert!(revoked.generation > first.generation);
    assert!(matches!(revoked.reader, Some(Err(_))));
    assert!(!revoked.loaded.contains_key("local"));
    assert_eq!(revoked.pending, [local.canonicalize()?]);
    Ok(())
}

#[test]
fn granted_reader_text_never_enters_events_diagnostics_or_another_scope() -> Result<()> {
    use crate::ui::thread::Region;
    let (home, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        "require('plug').reader({plugin='mine.lua',view='book'})",
    )?;
    let script = roots.config.join("plugin/mine.lua");
    fs::write(
        &script,
        r#"
        local remembered
        orb.ui.reader("book", function(v)
            local body = v.text("entry")
            if body then remembered = body orb.log.warn(body) end
            if v.width == 42 then error(body) end
            return {{text=remembered or "sealed"}, "transcript"}
        end)
        orb.on("DashboardEnter",function()
            if remembered then error(remembered) end
        end)
    "#,
    )?;
    let rt = Runtime::start_reader(roots, false);
    rt.initial()?;
    let authorize = || -> Result<_> {
        let (tx, rx) = mpsc::channel();
        rt.submit(Job::Reader(ROUTE, Box::new(reader::Job::Review(tx))))?;
        let source = rx.recv_timeout(Duration::from_secs(3))?;
        Ok(reader::Grant::new(
            source,
            reader::Scope {
                directory: home.path().to_owned(),
                session: "host/session".into(),
                address: "host/thread".into(),
                workspace: String::new(),
            },
        ))
    };
    let render = |grant, address: &str, width| -> Result<_> {
        let view = reader::View {
            address: address.into(),
            revision: "one".into(),
            width,
            height: 24,
            following: true,
            anchor: None,
            line: 0,
            pending: None,
            target: None,
            review: false,
        };
        let entries = vec![reader::Entry {
            id: "entry".into(),
            kind: "user",
            text: Some("sensitive prompt".into()),
        }];
        let (tx, rx) = mpsc::channel();
        rt.submit(Job::Reader(
            ROUTE,
            Box::new(reader::Job::Render(view, entries, grant, tx)),
        ))?;
        Ok(rx
            .recv_timeout(Duration::from_secs(3))?
            .map(|layout| match &layout.above[0] {
                Region::Text(label) => label.clone(),
                _ => panic!(),
            }))
    };
    let addr = "host/thread";
    let grant = authorize()?;
    assert_eq!(
        render(Some(grant.clone()), addr, 80)?.unwrap(),
        "sensitive prompt"
    );
    assert_eq!(
        render(Some(grant.clone()), addr, 42)?.unwrap_err(),
        "Reader callback failed"
    );
    rt.submit(Job::Event(Event::DashboardEnter))?;
    assert_eq!(render(None, addr, 80)?.unwrap(), "sealed");
    assert!(rt.callback_errors().is_empty());
    let rows = rt.messages();
    assert!(rows.iter().any(|m| m.text == "Reader callback failed"));
    assert!(!format!("{rows:?}").contains("sensitive prompt"));
    assert!(render(Some(grant.clone()), "different/thread", 80)?.is_err());
    assert!(!grant.active());
    assert!(render(Some(grant), addr, 80)?.is_err());
    let grant = authorize()?;
    grant.revoke();
    assert!(render(Some(grant), addr, 80)?.is_err());
    let grant = authorize()?;
    fs::write(script, "error('changed')")?;
    assert!(render(Some(grant.clone()), addr, 80)?.is_err());
    assert!(!grant.active());
    Ok(())
}
