use super::*;

fn home() -> Result<(tempfile::TempDir, Runtime, u64)> {
    let (dir, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        r#"require("plug").dashboard({plugin="home.lua",view="home"})"#,
    )?;
    fs::write(
        roots.config.join("plugin/home.lua"),
        r#"
        local old
        orb.ui.dashboard("home", function()
          local b = orb.buf.get_or_create("scratch")
          orb.keymap.set("n", function()
            return orb.dashboard.request("session.create")
          end, {buffer=b})
          orb.keymap.set("x", function()
            orb.dashboard.request("session.create")
            return "edit"
          end, {buffer=b})
          return b
        end)
        orb.command("Fail",function()
          old = orb.dashboard.snapshot().threads[1]
          orb.dashboard.request("thread.open",old)
          error("cancel staged request")
        end)
        orb.command("Stale",function() orb.dashboard.request("thread.open",old) end)
        orb.command("Fresh",function()
          local row=orb.dashboard.snapshot().threads[1]
          orb.dashboard.request("thread.open",row)
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Dashboard(ROUTE))?;
    let Reply::Dashboard(ROUTE, id, _) = receive(&rt) else {
        panic!("missing dashboard")
    };
    Ok((dir, rt, id))
}

#[test]
fn dashboard_editable_buffers_choose_between_an_action_and_an_edit() -> Result<()> {
    let (_dir, rt, panel) = home()?;
    let input = |key| {
        DashboardInput::Buffer(
            panel,
            BufferKey {
                key,
                revision: 1,
                row: 1,
                column: 1,
                line: "".into(),
            },
        )
    };
    rt.submit(Job::Foreground(ROUTE, Arc::default(), input('x')))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    rt.submit(Job::Foreground(ROUTE, Arc::default(), input('n')))?;
    let reply = receive(&rt);
    assert!(
        matches!(&reply,Reply::DashboardAction(ROUTE,_,action) if **action == dashboard::Request::SessionCreate),
        "{reply:?}"
    );
    Ok(())
}

#[test]
fn dashboard_failed_invocation_drops_actions_and_row_bindings() -> Result<()> {
    let (_dir, rt, _panel) = home()?;
    let snapshot = Arc::new(dashboard::Snapshot {
        threads: vec![Summary {
            execution_host: "desktop".into(),
            thread_id: "review".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    let job = |name: &str| {
        Job::Foreground(
            ROUTE,
            snapshot.clone(),
            DashboardInput::Command(name.into()),
        )
    };
    rt.submit(job("Fail"))?;
    assert!(
        matches!(receive(&rt),Reply::Error(Some(ROUTE), error) if error.contains("cancel staged request"))
    );
    rt.submit(job("Stale"))?;
    assert!(
        matches!(receive(&rt),Reply::Error(Some(ROUTE),error) if error.contains("original row"))
    );
    rt.submit(Job::Invoke(ROUTE, "Fresh".into()))?;
    assert!(
        matches!(receive(&rt),Reply::Error(Some(ROUTE),error) if error.contains("requires a dashboard"))
    );
    rt.submit(job("Fresh"))?;
    let reply = receive(&rt);
    assert!(
        matches!(&reply,Reply::DashboardAction(ROUTE,s,action)
        if Arc::ptr_eq(&snapshot,s) && **action == dashboard::Request::ThreadOpen(snapshot.threads[0].clone())),
        "{reply:?}"
    );
    Ok(())
}
