use super::*;

const CHOICE: &str = "require('plug').composer({plugin='mine.lua',view='book'})";
const SOURCE: &str = r#"
    orb.ui.composer("book", function(view)
        return {rows={"editor","controls"},vim=false}
    end)
"#;

#[test]
fn composer_registration_checks_arguments_timing_and_shared_limit() -> Result<()> {
    let (_home, roots) = fixture()?;
    let script = roots.config.join("plugin/check.lua");
    let source = r#"
        local function unused() error("dormant role called") end
        orb.ui.reader("same", unused)
        orb.ui.dashboard("same", unused)
        orb.ui.composer("same", unused)
        orb.command("Late", function() orb.ui.composer("late", unused) end)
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
        ("orb.ui.composer(1, unused)", "string"),
        ("orb.ui.composer('../escape', unused)", "composer view name"),
        ("orb.ui.composer('late', false)", "function"),
        ("orb.ui.composer('late', unused, false)", "composer(name"),
        ("orb.ui.composer('same', unused)", "duplicate composer"),
        (
            "for i = 1, 253 do orb.ui.composer('c'..i, unused) end",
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
fn composer_declaration_activates_a_lazy_owner_on_direct_launch() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let local = roots.config.join("local");
    fs::create_dir_all(local.join("plugin"))?;
    fs::write(
        local.join("plugin/main.lua"),
        format!(
            "{SOURCE}\norb.command('Open', function() end) orb.command('WhileLoaded', function() end)"
        ),
    )?;
    trust::record(&roots, &[Identity::Local(local.canonicalize()?)])?;
    let setup = "require('plug').setup({{dir='local',cmd='Open'}})";
    fs::write(
        &init,
        format!("{setup}\nrequire('plug').composer({{plugin='local',view='book'}})"),
    )?;
    let rt = Runtime::start_reader(roots.clone(), false);
    let first = rt.initial()?;
    assert!(first.dashboard.is_none());
    assert!(
        first.commands.contains_key("WhileLoaded"),
        "{:?}",
        first.diagnostics
    );
    fs::write(init, setup)?;
    rt.submit(Job::Reload)?;
    let next = registry(&rt);
    assert!(next.deferred.iter().any(|name| name == "local"));
    assert!(!next.commands.contains_key("WhileLoaded"));
    Ok(())
}

#[test]
fn replacing_or_disabling_all_three_roles_retires_every_bundle() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let script = roots.config.join("plugin/mine.lua");
    let (tx, _replies) = mpsc::sync_channel(16);
    let mut worker = Worker::new(roots, false, false, tx, CallbackErrors::default());
    let bundled = |worker: &Worker| {
        worker
            .instances
            .entries
            .values()
            .filter(|e| e.node.source == Source::Bundled)
            .map(|e| e.node.name.clone())
            .collect::<Vec<_>>()
    };
    worker.dispatch(Job::Reload);
    assert_eq!(
        bundled(&worker),
        ["bundled/composer", "bundled/dashboard", "bundled/reader"]
    );
    fs::write(
        &init,
        format!(
            r#"
        {CHOICE}
        require('plug').dashboard({{plugin='mine.lua',view='book'}})
        require('plug').reader({{plugin='mine.lua',view='book'}})
    "#
        ),
    )?;
    fs::write(
        &script,
        format!(
            r#"
        {SOURCE}
        orb.ui.dashboard("book", function() return orb.buf.get_or_create("home") end)
        orb.ui.reader("book", function() return {{"transcript"}} end)
    "#
        ),
    )?;
    worker.dispatch(Job::Reload);
    assert!(
        worker.info.diagnostics.is_empty(),
        "{:?}",
        worker.info.diagnostics
    );
    assert_eq!(worker.instances.entries.len(), 1);
    assert!(bundled(&worker).is_empty());
    let generation = worker.info.generation;
    for invalid in [
        "require('plug').composer(true)",
        "require('plug').composer({plugin='mine.lua',view='missing'})",
        "require('plug').reader({plugin='mine.lua',view='missing'})",
    ] {
        fs::write(&init, invalid)?;
        worker.dispatch(Job::Reload);
        assert!(bundled(&worker).is_empty());
        assert_eq!(worker.info.generation, generation);
    }
    fs::write(
        &init,
        "local p=require('plug') p.composer(false) p.reader(false) p.dashboard(false)",
    )?;
    worker.dispatch(Job::Reload);
    assert!(worker.info.generation > generation);
    assert!(bundled(&worker).is_empty());
    let disabled = worker.info.generation;
    fs::write(
        &init,
        "require('plug').composer({plugin='mine.lua',view='missing'})",
    )?;
    worker.dispatch(Job::Reload);
    assert_eq!(worker.info.generation, disabled);
    assert!(bundled(&worker).is_empty());
    Ok(())
}

#[test]
fn direct_and_dashboard_clients_select_the_same_composer_except_in_clean_mode() -> Result<()> {
    let (_home, roots) = fixture()?;
    for start in [Runtime::start, Runtime::start_reader] {
        let clean = start(roots.clone(), true).initial()?;
        assert!(clean.composer.is_none() && clean.reader.is_none() && clean.dashboard.is_none());
        let rt = start(roots.clone(), false);
        let info = rt.initial()?;
        assert!(info.diagnostics.is_empty(), "{:?}", info.diagnostics);
        assert!(info.loaded.is_empty() && info.graph.nodes.is_empty());
        let choice = info.composer.unwrap().unwrap();
        assert_eq!(choice.plugin, "bundled/composer");
        assert_eq!(choice.view, "composer");
        let (reply, rx) = mpsc::channel();
        rt.submit(Job::Composer(
            ROUTE,
            composer::Job {
                view: composer::View {
                    kind: "prompt",
                    width: 65,
                    height: 13,
                },
                reply,
            },
        ))?;
        let layout = rx.recv_timeout(Duration::from_secs(3))?.unwrap();
        assert!(!layout.vim);
        assert!(matches!(
            layout.rows.as_slice(),
            [
                crate::ui::thread::ComposerRow::Editor,
                crate::ui::thread::ComposerRow::Controls
            ]
        ));
    }
    fs::write(
        roots.config.join("init.lua"),
        "require('plug').composer(false) error('bad profile')",
    )?;
    let failed = Runtime::start_reader(roots, false).initial()?;
    assert!(matches!(failed.composer, Some(Err(message)) if message.contains("bad profile")));
    Ok(())
}

#[test]
fn an_invalid_composer_keeps_the_active_composer_and_its_original_vm() -> Result<()> {
    use crate::ui::thread::ComposerRow;
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let script = roots.config.join("plugin/mine.lua");
    fs::write(&init, CHOICE)?;
    fs::write(
        &script,
        r#"
        orb.ui.composer("book", function(v)
            for k in pairs(v) do
                assert(k=="kind" or k=="width" or k=="height")
            end
            return {rows={{text="Book "..v.kind},"editor",{control="external"}},vim=true}
        end)
    "#,
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    assert_eq!(
        initial.composer.as_ref().unwrap().as_ref().unwrap().plugin,
        "mine.lua"
    );
    for broken in [
        "invalid syntax!",
        "orb.ui.composer('other', function() error('other') end)",
        "orb.ui.composer('book', function(v) if v.kind=='answer' then error('broken') end return {rows={'editor'}} end)",
        "orb.ui.composer('book', function() return {rows={'controls'}} end)",
        "orb.ui.composer('book', function() orb.draft.submit() return {rows={'editor'}} end)",
    ] {
        fs::write(&script, broken)?;
        rt.submit(Job::Reload)?;
        let held = registry(&rt);
        assert_eq!(held.generation, initial.generation, "{broken}");
        assert_eq!(held.composer, initial.composer);
        assert_eq!(held.reader, initial.reader);
        assert!(held.dashboard_reload_error.is_some());
        let (reply, rx) = mpsc::channel();
        rt.submit(Job::Composer(
            ROUTE,
            composer::Job {
                view: composer::View {
                    kind: "answer",
                    width: 39,
                    height: 11,
                },
                reply,
            },
        ))?;
        let layout = rx.recv_timeout(Duration::from_secs(3))?.unwrap();
        assert!(layout.vim);
        assert!(
            matches!(layout.rows.as_slice(), [ComposerRow::Text(label), ComposerRow::Editor, ComposerRow::Control("external")] if label == "Book answer")
        );
    }
    // A brand new client has no generation it could reuse.
    let fresh = Runtime::start(roots, false).initial()?;
    assert!(matches!(fresh.composer,Some(Err(msg)) if msg.contains("mine.lua")));
    assert_eq!(fresh.reader, initial.reader);
    assert_eq!(fresh.dashboard, initial.dashboard);
    Ok(())
}

#[test]
fn composer_preview_revocation_drops_the_old_closures_until_reload() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(roots.config.join("init.lua"), CHOICE)?;
    fs::write(roots.config.join("plugin/mine.lua"), SOURCE)?;
    let rt = Runtime::start(roots, false);
    let initial = rt.initial()?;
    let previews = &initial.previews["mine.lua"];
    assert!(previews.grant() && previews.revoke());
    rt.submit(Job::Reap)?;
    let revoked = registry(&rt);
    assert!(matches!(revoked.composer,Some(Err(msg)) if msg.contains("unloaded")));
    assert!(!revoked.loaded.contains_key("mine.lua"));
    assert_eq!(revoked.reader, initial.reader);
    assert_eq!(revoked.dashboard, initial.dashboard);
    rt.submit(Job::Reload)?;
    let restored = registry(&rt);
    assert_eq!(restored.composer, initial.composer);
    assert!(!restored.previews["mine.lua"].granted());
    Ok(())
}

#[test]
fn a_local_composer_can_never_roll_back_to_an_unapproved_checkout() -> Result<()> {
    let (_home, roots) = fixture()?;
    let local = roots.config.join("local");
    fs::create_dir_all(local.join("plugin"))?;
    fs::write(local.join("plugin/main.lua"), SOURCE)?;
    trust::record(&roots, &[Identity::Local(local.canonicalize()?)])?;
    fs::write(
        roots.config.join("init.lua"),
        "local p=require('plug') p.setup({{dir='local'}}) p.composer({plugin='local',view='book'})",
    )?;
    let rt = Runtime::start_reader(roots.clone(), false);
    let first = rt.initial()?;
    assert_eq!(first.composer.unwrap().unwrap().plugin, "local");
    fs::write(roots.state.join("approvals.json"), "[]")?;
    rt.submit(Job::Reload)?;
    let revoked = registry(&rt);
    assert!(revoked.generation > first.generation);
    assert!(matches!(revoked.composer, Some(Err(_))));
    assert_eq!(revoked.reader, first.reader);
    assert!(!revoked.loaded.contains_key("local"));
    assert_eq!(revoked.pending, [local.canonicalize()?]);
    Ok(())
}
