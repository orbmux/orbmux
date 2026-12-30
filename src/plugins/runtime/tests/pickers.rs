use super::*;

fn picker_runtime(script: &str) -> Result<(tempfile::TempDir, Runtime)> {
    let (dir, roots) = fixture()?;
    fs::write(roots.config.join("plugin/pick.lua"), script)?;
    let rt = Runtime::start(roots, false);
    let registry = rt.initial()?;
    assert!(
        registry.diagnostics.is_empty(),
        "{:?}",
        registry.diagnostics
    );
    Ok((dir, rt))
}

#[test]
fn tab_fixtures_require_unique_named_records_and_one_active_tab_at_most() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("tabs.json");
    for invalid in [
        r#"[["a","A","","",false,1]]"#,
        r#"[{"id":"a","name":"A","windows":0}]"#,
        r#"[{"id":"a","name":"A","windows":1},{"id":"a","name":"B","windows":2}]"#,
        r#"[{"id":"a","name":"A","windows":1,"active":true},{"id":"b","name":"B","windows":1,"active":true}]"#,
    ] {
        fs::write(&path, format!(r#"{{"tabs":{invalid}}}"#))?;
        assert!(
            super::super::fixture::playground(Some(&path)).is_err(),
            "{invalid}"
        );
    }
    fs::write(&path, r#"{"tabs":[{"id":"a","name":"A","windows":2}]}"#)?;
    let tabs = super::super::fixture::playground(Some(&path))?.tabs;
    assert_eq!(tabs[0].windows, 2);
    Ok(())
}

fn open_custom(rt: &Runtime) -> Result<u64> {
    rt.submit(Job::Invoke(ROUTE, "Pick".into()))?;
    let reply = receive(rt);
    let Reply::PickerOpen(ROUTE, id, _, _, _, _, PickerKind::Custom) = reply else {
        panic!("{reply:?}")
    };
    Ok(id)
}

#[test]
fn custom_choices_are_independent_of_thread_count_and_select_once_in_their_pane() -> Result<()> {
    let (_dir, rt) = picker_runtime(
        r#"
        local selections = 0
        orb.command("Pick", function()
            orb.ui.picker({
                title="Projects", prompt="Find > ", query="東",
                items=function(threads, query)
                    assert(#threads == 0 and query == "東")
                    return {
                        {id="one", label="東京"},
                        {id="project two", label="東京", highlights={1}, preview={"Second"}},
                    }
                end,
                on_select=function(id)
                    selections = selections + 1
                    assert(id == "project two" and selections == 1)
                    orb.ui.threads({title="Second", filter=function() return true end})
                end,
            })
        end)
        "#,
    )?;
    let id = open_custom(&rt)?;
    rt.submit(Job::Pick(ROUTE, id, vec![], "東".into()))?;
    let reply = receive(&rt);
    let Reply::PickerRows(ROUTE, panel, rows) = reply else {
        panic!("{reply:?}")
    };
    assert_eq!((panel, rows.len()), (id, 2));
    assert_eq!(rows[1].address, "project two");
    assert_eq!(rows[1].highlights, [1]);
    assert_eq!(rows[1].preview, ["Second"]);

    let select = |route| rt.submit(Job::PickSelect(route, id, rows[1].address.clone()));
    let other = Route { pane: 99, ..ROUTE };
    select(other)?;
    assert!(matches!(receive(&rt), Reply::Error(Some(r), _) if r == other));
    let stale = Route {
        revision: ROUTE.revision + 1,
        ..ROUTE
    };
    select(stale)?;
    assert!(matches!(receive(&rt), Reply::Error(Some(r), _) if r == stale));
    rt.submit(Job::PickSelect(ROUTE, id, "not-shown".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    select(ROUTE)?;
    assert!(matches!(receive(&rt), Reply::Open(ROUTE, _, title, _) if title == "Second"));
    select(ROUTE)?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    Ok(())
}

#[test]
fn custom_picker_rejects_invalid_keys_and_callbacks_before_selection() -> Result<()> {
    let (_dir, rt) = picker_runtime(
        r#"
        orb.command("Bad", function()
            orb.ui.picker({title="Bad", items=function() return {} end, on_select=7})
        end)
        orb.command("Pick", function()
            orb.ui.picker({title="Choices", on_select=function() end, items=function(_, q)
                if q == "duplicate" then
                    return {{id="same", label="A"}, {id="same", label="B"}}
                end
                local ids = {
                    number=123, blank="   ", control="a\nb",
                    long=string.rep("é", 129), valid=string.rep("é", 128),
                }
                return {{id=ids[q], label="Choice"}}
            end})
        end)
        "#,
    )?;
    rt.submit(Job::Invoke(ROUTE, "Bad".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    let id = open_custom(&rt)?;
    for query in ["missing", "number", "blank", "control", "long", "duplicate"] {
        rt.submit(Job::Pick(ROUTE, id, vec![], query.into()))?;
        let reply = receive(&rt);
        assert!(
            matches!(reply, Reply::Error(Some(ROUTE), _)),
            "{query}: {reply:?}"
        );
    }
    rt.submit(Job::Pick(ROUTE, id, vec![], "valid".into()))?;
    assert!(
        matches!(receive(&rt), Reply::PickerRows(ROUTE, _, rows) if rows[0].address == "é".repeat(128))
    );
    // A failed refresh must invalidate the previous accepted result.
    rt.submit(Job::Pick(ROUTE, id, vec![], "missing".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    rt.submit(Job::PickSelect(ROUTE, id, "é".repeat(128)))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    Ok(())
}

#[test]
fn failed_selection_consumes_the_panel_and_keeps_private_input_out_of_diagnostics() -> Result<()> {
    let (_dir, rt) = picker_runtime(
        r#"
        orb.command("Pick", function()
            orb.ui.picker({title="Choices",
                items=function(_, query) return {{id=query, label="Choice"}} end,
                on_select=function(id) orb.log.warn(id) error(id, 0) end,
            })
        end)
        "#,
    )?;
    let id = open_custom(&rt)?;
    let typed = "PRIVATE_PICKER_INPUT";
    rt.submit(Job::Pick(ROUTE, id, vec![], typed.into()))?;
    assert!(matches!(receive(&rt), Reply::PickerRows(ROUTE, _, _)));
    rt.submit(Job::PickSelect(ROUTE, id, typed.into()))?;
    let Reply::Error(Some(ROUTE), notice) = receive(&rt) else {
        panic!("expected selection failure")
    };
    assert!(!notice.contains(typed));
    assert!(!rt.callback_errors().join("\n").contains(typed));
    assert!(!format!("{:?}", rt.messages()).contains(typed));
    rt.submit(Job::Pick(ROUTE, id, vec![], "retry".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    Ok(())
}

#[test]
fn tab_picker_uses_the_original_tab_id_even_if_lua_rewrites_the_snapshot() -> Result<()> {
    let (_dir, rt) = picker_runtime(
        r#"
        orb.command("Tabs", function()
            orb.ui.tab_picker({title="Tabs", items=function(tabs, query)
                assert(#tabs == 2 and tabs[1].active and tabs[2].windows == 2)
                local t = tabs[2]
                t.id = "forged"
                return {{index=2, id=t.id, label=t.workspace_name.."/"..t.session_name.."/"..t.name}}
            end})
        end)
        "#,
    )?;
    rt.submit(Job::Invoke(ROUTE, "Tabs".into()))?;
    let Reply::PickerOpen(ROUTE, id, ..) = receive(&rt) else {
        panic!("expected tab picker")
    };
    let tab = |id: &str, name: &str, active| PickerTab {
        id: id.into(),
        name: name.into(),
        workspace_name: "Studio".into(),
        session_name: "Launch".into(),
        active,
        windows: if active { 1 } else { 2 },
    };
    let tabs = vec![tab("1", "main", true), tab("7", "review", false)];
    rt.submit(Job::PickTabs(ROUTE, id, tabs, String::new()))?;
    let reply = receive(&rt);
    let Reply::PickerRows(ROUTE, panel, rows) = reply else {
        panic!("{reply:?}")
    };
    assert_eq!((panel, rows.len()), (id, 1));
    assert_eq!(rows[0].address, "7");
    assert_eq!(rows[0].label, "Studio/Launch/review");
    Ok(())
}
