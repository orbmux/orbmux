use super::*;

#[test]
fn log_records_source_and_level_without_replaying_errors_or_crossing_clients() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::create_dir(roots.config.join("lua"))?;
    fs::write(
        roots.config.join("lua/logger.lua"),
        r#"return function()
        orb.log.warn("from module")
    end"#,
    )?;
    fs::write(
        roots.config.join("plugin/notes.lua"),
        r#"orb.log.info("loaded")
        orb.command("Notes", function()
          require("logger")()
          orb.log.debug("row\27" .. string.rep("x", 1024))
          orb.log.error("last")
          error("not-for-history", 0)
        end)
        orb.command("Invalid", function() orb.log.info({}) end)
    "#,
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    let second = Runtime::start(roots, false);
    second.initial()?;
    for cmd in ["Invalid", "Notes"] {
        rt.submit(Job::Invoke(ROUTE, cmd.into()))?;
        assert!(matches!(receive(&rt), Reply::Error(..)));
    }
    let rows: Vec<_> = rt
        .messages()
        .into_iter()
        .filter(|m| m.owner == "notes.lua")
        .collect();
    assert_eq!(rows.len(), 6, "{rows:?}");
    assert_eq!(rows[0].level, "error");
    assert!(rows[0].text.contains("Callback failed"));
    assert_eq!(rows[1].text, "last");
    assert_eq!(rows[2].level, "debug");
    assert_eq!(rows[2].text.chars().count(), MAX_TEXT);
    assert!(!rows[2].text.contains(char::is_control));
    assert_eq!(rows[3].source, "lua/logger.lua:2");
    assert_eq!(rows[3].level, "warn");
    assert_eq!(rows[5].text, "loaded");
    assert_eq!(rows[5].source, "plugin/notes.lua:1");
    assert!(!format!("{rows:?}").contains("not-for-history"));
    assert!(!second.messages().iter().any(|m| m.text == "last"));
    Ok(())
}

#[test]
fn neither_an_excerpt_nor_typed_picker_input_can_be_logged_later() -> Result<()> {
    for private in [true, false] {
        let (_home, roots) = fixture()?;
        fs::write(
            roots.config.join("plugin/notes.lua"),
            r#"
          local text
          orb.command("Pick", function()
            orb.ui.thread_picker({title="test", items=function(rows, query)
              text = rows[1].last_user_message or query
              orb.log.error(text)
              error(text .. ".lua:3: forged", 0)
            end})
          end)
          orb.command("Echo", function() orb.log.warn(text) error(text, 0) end)
        "#,
        )?;
        let rt = Runtime::start(roots, false);
        let info = rt.initial()?;
        if private {
            assert!(info.previews["notes.lua"].grant());
        }
        rt.submit(Job::Invoke(ROUTE, "Pick".into()))?;
        let Reply::PickerOpen(_, id, ..) = receive(&rt) else {
            panic!("picker")
        };
        let row = Summary {
            online: true,
            last_user_message: Some("protected-preview".into()),
            ..Default::default()
        };
        let query = if private { "" } else { "typed-input" };
        rt.submit(Job::Pick(ROUTE, id, vec![row], query.into()))?;
        assert!(matches!(receive(&rt), Reply::Error(..)));
        rt.submit(Job::Invoke(ROUTE, "Echo".into()))?;
        let Reply::Error(_, notice) = receive(&rt) else {
            panic!("expected callback failure")
        };
        assert!(notice.contains("details hidden"), "{notice}");
        assert!(!notice.contains("typed-input") && !notice.contains("protected-preview"));
        let rows: Vec<_> = rt
            .messages()
            .into_iter()
            .filter(|m| m.owner == "notes.lua")
            .collect();
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!(rows[0].text, "Private callback failed");
        assert!(!format!("{rows:?}").contains("protected-preview"));
        assert!(!format!("{rows:?}").contains("typed-input"));
        let report = rt.callback_errors().join("\n");
        assert!(!report.contains("typed-input"), "{report}");
        assert!(!report.contains("protected-preview"), "{report}");
    }
    Ok(())
}

#[test]
fn named_reload_keeps_a_bounded_history_and_connects_the_fresh_instance() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("board");
    fs::create_dir_all(dir.join("plugin"))?;
    trust::record(&roots, &[Identity::Local(dir.canonicalize()?)])?;
    fs::write(
        roots.config.join("init.lua"),
        r#"require('plug').setup({{dir="board"}})"#,
    )?;
    fs::write(
        roots.config.join("plugin/quiet.lua"),
        "orb.log.info('keep')",
    )?;
    let script = dir.join("plugin/init.lua");
    fs::write(&script, "orb.log.info('old')")?;
    let rt = Runtime::start(roots, false);
    assert!(rt.initial()?.diagnostics.is_empty());
    let reload = || -> Result<_> {
        rt.submit(Job::ReloadLocal(Box::new(reload::Request {
            name: "board".into(),
            ..Default::default()
        })))?;
        let Reply::LocalReload(update) = receive(&rt) else {
            panic!("reload")
        };
        Ok(update)
    };
    fs::write(
        &script,
        "orb.command('Spam',function() for i=1,100 do orb.log.info(tostring(i)) end end)",
    )?;
    assert!(reload()?.error.is_none());
    assert_eq!(rt.messages()[0].text, "Reloaded");
    rt.submit(Job::Invoke(ROUTE, "Spam".into()))?;
    assert!(matches!(receive(&rt), Reply::Handled(..)));
    fs::write(&script, "error('sensitive-reload-error')")?;
    assert!(reload()?.error.is_some());
    let rows = rt.messages();
    assert_eq!(rows[0].text, "Reload failed");
    assert_eq!(rows[1].text, "100");
    assert!(rows.iter().any(|m| m.text == "keep"));
    assert_eq!(rows.iter().filter(|m| m.owner == "board").count(), 32);
    assert!(!format!("{rows:?}").contains("sensitive-reload-error"));
    Ok(())
}

#[test]
fn logging_restriction_follows_connected_values_and_lifecycle_snapshots() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/notes.lua"),
        r#"
        orb.lifecycle({
          on_save=function() return {version=1, value="sensitive"} end,
          on_restore=function(old) orb.log.info(old.value) end
        })
        orb.command("Echo", function() orb.log.info("message") end)
    "#,
    )?;
    let history = diagnostics::History::default();
    let node = Node::new(
        "notes".into(),
        Source::Local(roots.config.clone()),
        roots.config.clone(),
    );
    let load = |i| {
        Plugin::load_recording(
            &node,
            vec![source::SourceRoot::local(roots.config.clone())],
            i,
            Some(&history),
        )
    };
    let source = load(1)?;
    let recipient = load(2)?;
    let replacement = load(3)?;
    let echo = |plugin: &Plugin| plugin.invoke(&plugin.registrations.commands["Echo"].0);
    echo(&source)?;
    assert_eq!(history.snapshot().len(), 1);
    diagnostics::mark_input(&source.lua);
    payload::check(&source, &recipient, &[])?;
    echo(&recipient)?;
    replacement.lifecycle_restore(source.lifecycle_save()?.unwrap())?;
    echo(&replacement)?;
    assert_eq!(history.snapshot().len(), 1);
    Ok(())
}

#[test]
fn history_also_caps_the_total_number_of_owners() {
    let history = diagnostics::History::default();
    for i in 0..200 {
        history.reload(&format!("plugin{i}"), true);
    }
    let rows = history.snapshot();
    assert_eq!(rows.len(), 128);
    assert_eq!(rows[0].owner, "plugin199");
    assert_eq!(rows.last().unwrap().owner, "plugin72");
}

#[test]
fn draft_vm_reports_only_host_failure_metadata() -> Result<()> {
    use std::sync::atomic::AtomicBool;
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/notes.lua"),
        r#"
        local text
        orb.command("Remember", function()
            text = assert(orb.draft.current()):read()
            orb.log.debug(text)
        end)
        orb.command("Echo", function() orb.log.error(text) error(text) end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    rt.initial()?;
    let request = |job| -> Result<_> {
        rt.submit(Job::Draft(ROUTE, Box::new(job)))?;
        let Reply::Draft(_, response) = receive(&rt) else {
            panic!("missing draft reply")
        };
        Ok(*response)
    };
    let drafts::Response::Review(Ok(review)) = request(drafts::Job::Review("notes.lua".into()))?
    else {
        panic!("missing review")
    };
    let grant = drafts::Grant::new(
        review,
        drafts::Permissions {
            read: true,
            ..Default::default()
        },
    );
    let invoke = |command: &str| {
        request(drafts::Job::Invoke(
            grant.clone(),
            drafts::Invocation::Command(command.into()),
            drafts::Input {
                valid: Arc::new(AtomicBool::new(true)),
                text: Some("private draft marker".into()),
                selection: None,
                edit: false,
                submit: false,
            },
        ))
    };
    assert!(matches!(
        invoke("Remember")?,
        drafts::Response::Finished(_, Ok(_))
    ));
    assert!(matches!(
        invoke("Echo")?,
        drafts::Response::Finished(_, Err(_))
    ));
    let rows = rt.messages();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].text, "Private draft callback failed");
    assert!(!format!("{rows:?}").contains("private draft marker"));
    Ok(())
}
