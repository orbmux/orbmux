use super::*;
use attachment::{Context as Attach, Decision};

const ATTACH: &str = "require('plug').attach({script='attach.lua'})";

fn profile(script: &str) -> Result<(tempfile::TempDir, Roots)> {
    let (home, roots) = fixture()?;
    fs::write(roots.config.join("init.lua"), ATTACH)?;
    fs::write(roots.config.join("plugin/attach.lua"), script)?;
    Ok((home, roots))
}

#[test]
fn the_selected_personal_script_keeps_its_normal_registrations() -> Result<()> {
    let (_home, roots) = profile(
        r#"
        orb.on("OrbAttached",function() return "dashboard" end)
        orb.command("Ping",function() end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    let initial = rt.initial()?;
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    assert_eq!(initial.commands["Ping"].owner, "attach.lua");
    Ok(())
}

const FIRST: Attach = Attach {
    reason: "initial",
    can_resume: false,
    waiting: Some(0),
};
const BACK: Attach = Attach {
    reason: "tmux",
    can_resume: true,
    waiting: Some(1),
};

#[tokio::test]
async fn dashboard_handoff_uses_only_the_current_provider() -> Result<()> {
    let (_home, roots) = profile("orb.on('OrbAttached',function() return 'dashboard' end)")?;
    let init = roots.config.join("init.lua");
    let rt = Runtime::start(roots.clone(), false);
    let generation = rt.initial()?.generation;
    rt.submit(Job::Dashboard(ROUTE))?;
    assert!(matches!(receive(&rt), Reply::Dashboard(ROUTE, ..)));
    assert_eq!(rt.attached(generation, BACK).await?, Decision::Dashboard);
    let docs = rt.prepare_attachment(generation, None).await?;
    assert!(
        docs.is_empty(),
        "panels must still open at the document limit"
    );
    rt.submit(Job::Dashboard(ROUTE))?;
    assert!(matches!(receive(&rt), Reply::Dashboard(ROUTE, _, spec)
        if spec.source == Source::Bundled && spec.panels.is_some()));
    fs::write(
        roots.config.join("plugin/home.lua"),
        "orb.ui.dashboard('main', function() return orb.buf.get_or_create('home') end)",
    )?;
    fs::write(
        &init,
        format!("{ATTACH}\nrequire('plug').dashboard({{plugin='home.lua', view='main'}})"),
    )?;
    rt.submit(Job::Reload)?;
    let replaced = registry(&rt);
    assert!(replaced.generation > generation);
    assert!(rt.prepare_attachment(generation, None).await.is_err());
    let docs = rt.prepare_attachment(replaced.generation, None).await?;
    assert!(matches!(docs.as_slice(), [(owner, Source::Personal(_), _)] if owner=="home.lua"));
    fs::write(init, format!("{ATTACH}\nrequire('plug').dashboard(false)"))?;
    rt.submit(Job::Reload)?;
    let off = registry(&rt);
    assert!(rt.prepare_attachment(off.generation, None).await.is_err());
    Ok(())
}

#[tokio::test]
async fn attachment_reserves_documents_only_for_buffer_windows() -> Result<()> {
    let (_home, roots) = profile("orb.on('OrbAttached',function() return 'resume' end)")?;
    fs::write(
        roots.config.join("plugin/copy.lua"),
        crate::plugins::BUNDLED_DASHBOARD,
    )?;
    fs::write(
        roots.config.join("plugin/notes.lua"),
        "orb.ui.dashboard('main', function() return orb.buf.get_or_create('notes') end)",
    )?;
    fs::write(
        roots.config.join("init.lua"),
        r#"require('plug').attach({script='attach.lua',layouts={
          work={columns={
            {name='sessions',plugin='copy.lua',view='dashboard'},
            {name='note',plugin='notes.lua',view='main'},
          }},
        }})"#,
    )?;
    let rt = Runtime::start(roots, false);
    let generation = rt.initial()?.generation;
    for _ in 0..2 {
        let docs = rt
            .prepare_attachment(generation, Some("work".into()))
            .await?;
        assert!(
            matches!(docs.as_slice(), [(owner, Source::Personal(_), name)]
            if owner == "notes.lua" && name == "notes")
        );
    }
    rt.submit(Job::Window(ROUTE, "work/sessions".into()))?;
    assert!(matches!(receive(&rt), Reply::Dashboard(ROUTE, _, spec)
        if spec.owner == "copy.lua" && spec.panels.is_some()));
    Ok(())
}

#[tokio::test]
async fn one_owner_decides_in_the_same_vm_and_unavailable_counts_are_not_zero() -> Result<()> {
    let (_home, roots) = profile(
        r#"
        local n = 0
        orb.on("OrbAttached",function(e)
            n=n+1
            for key in pairs(e) do
                assert(key=="reason" or key=="can_resume" or key=="waiting")
            end
            if n==1 then
                assert(e.reason=="initial" and e.can_resume==false and e.waiting==0)
                return "resume"
            end
            assert(e.reason=="tmux" and e.can_resume)
            if n==2 then
                assert(e.waiting==nil)
                return "dashboard"
            end
            assert(n==3 and e.waiting==1)
            return "dashboard"
        end)
        orb.ui.statusline(function() return tostring(n) end)
    "#,
    )?;
    fs::write(
        roots.config.join("plugin/other.lua"),
        "orb.on('OrbAttached',function() error('other plugin ran') end)",
    )?;
    let rt = Runtime::start(roots, false);
    let g = rt.initial()?.generation;
    assert_eq!(rt.attached(g, FIRST).await?, Decision::Resume);
    assert_eq!(
        rt.attached(
            g,
            Attach {
                waiting: None,
                ..BACK
            }
        )
        .await?,
        Decision::Resume
    );
    assert_eq!(rt.attached(g, BACK).await?, Decision::Dashboard);
    rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), 60))?;
    assert!(matches!(receive(&rt),Reply::Statusline(_,Ok(text)) if text=="3"));
    assert!(rt.callback_errors().is_empty());
    Ok(())
}

#[tokio::test]
async fn absent_policy_clean_clients_and_explicit_readers_bypass_all_handlers() -> Result<()> {
    let (_home, roots) = profile("orb.on('OrbAttached',function() error('should not run') end)")?;
    for rt in [
        Runtime::start_reader(roots.clone(), false),
        Runtime::start(roots.clone(), true),
    ] {
        let info = rt.initial()?;
        assert!(info.attachment.is_none());
        assert_eq!(rt.attached(info.generation, BACK).await?, Decision::Resume);
    }
    fs::write(roots.config.join("init.lua"), "")?;
    let rt = Runtime::start(roots, false);
    let info = rt.initial()?;
    assert!(info.attachment.is_none());
    assert_eq!(rt.attached(info.generation, BACK).await?, Decision::Resume);
    Ok(())
}

#[tokio::test]
async fn layouts_are_selected_by_declared_name_only() -> Result<()> {
    let (_home, roots) = profile("orb.on('OrbAttached',function() return {layout='inbox'} end)")?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
        require("plug").attach({script="attach.lua",layouts={
            inbox={name="only",plugin="home.lua",view="home"},
        }})
    "#,
    )?;
    fs::write(
        roots.config.join("plugin/home.lua"),
        "orb.ui.dashboard('home', function() return orb.buf.get_or_create('home') end)",
    )?;
    let rt = Runtime::start(roots, false);
    let info = rt.initial()?;
    assert_eq!(
        rt.attached(info.generation, BACK).await?,
        Decision::Layout("inbox".into())
    );
    Ok(())
}

#[tokio::test]
async fn no_action_slot_choice_forgery_or_unredacted_failure() -> Result<()> {
    for body in [
        "return {layout='private-text'}",
        "return {layout='private-text',send=true}",
        "return 'resume','dashboard'",
        "return 1",
        "return {}",
        "return nil",
        "return 'private-text'",
        "error('private-text '..e.reason..e.waiting)",
        "orb.thread.compose()",
        "orb.call('home','show','private-text')",
        "orb.emit('attach.lua:Custom',{})",
    ] {
        let (_home, roots) = profile(&format!("orb.on('OrbAttached',function(e) {body} end)"))?;
        let mut rt = Runtime::start(roots, false);
        let info = rt.initial()?;
        let error = rt.attached(info.generation, BACK).await.unwrap_err();
        let log = format!("{error:#} {:?}", rt.callback_errors());
        assert!(
            log.contains("OrbAttached") && !log.contains("private-text") && !log.contains("tmux1"),
            "{body} -> {log}"
        );
        assert!(
            rt.poll().is_empty(),
            "{body} generated a foreground request"
        );
    }
    Ok(())
}

#[tokio::test]
async fn missing_or_ambiguous_decisions_are_not_selected_by_load_order() -> Result<()> {
    for script in [
        None,
        Some(""),
        Some("for i=1,2 do orb.on('OrbAttached',function() return 'dashboard' end) end"),
    ] {
        let (_home, roots) = profile(script.unwrap_or(""))?;
        if script.is_none() {
            fs::remove_file(roots.config.join("plugin/attach.lua"))?;
        }
        fs::write(
            roots.config.join("plugin/other.lua"),
            "orb.on('OrbAttached',function() return 'dashboard' end)",
        )?;
        let rt = Runtime::start(roots, false);
        let g = rt.initial()?.generation;
        let err = rt.attached(g, FIRST).await.unwrap_err();
        assert!(err.to_string().contains("OrbAttached"), "{err:#}");
    }
    Ok(())
}

#[tokio::test]
async fn a_local_plugin_alias_cannot_impersonate_the_personal_script() -> Result<()> {
    let (_home, roots) = fixture()?;
    let local = roots.config.join("local");
    fs::create_dir_all(local.join("plugin"))?;
    fs::write(
        local.join("plugin/main.lua"),
        "orb.on('OrbAttached',function() return 'dashboard' end)",
    )?;
    fs::write(
        roots.config.join("init.lua"),
        format!("require('plug').setup({{{{dir='local', name='attach.lua'}}}})\n{ATTACH}"),
    )?;
    trust::record(&roots, &[Identity::Local(local.canonicalize()?)])?;
    let rt = Runtime::start(roots, false);
    let info = rt.initial()?;
    assert!(info.loaded.contains_key("attach.lua"));
    let err = rt.attached(info.generation, BACK).await.unwrap_err();
    assert!(err.to_string().contains("personal script"), "{err:#}");
    Ok(())
}

#[tokio::test]
async fn old_generation_and_revoked_handlers_cannot_decide() -> Result<()> {
    let (_home, roots) = profile(
        r#"
        local first=true
        orb.on("OrbAttached",function()
            assert(first)
            first=false
            return "dashboard"
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    let stale = rt.initial()?.generation;
    rt.submit(Job::Reload)?;
    let current = registry(&rt);
    assert!(current.generation > stale);
    assert!(rt.attached(stale, BACK).await.is_err());
    assert_eq!(
        rt.attached(current.generation, BACK).await?,
        Decision::Dashboard
    );
    let grant = &current.previews["attach.lua"];
    assert!(grant.grant() && grant.revoke());
    assert!(rt.attached(current.generation, BACK).await.is_err());
    Ok(())
}

#[tokio::test]
async fn a_queued_request_that_times_out_never_enters_lua() -> Result<()> {
    let (_home, roots) = profile(
        r#"
        local n = 0
        orb.on("OrbAttached",function(e)
            n=n+1
            assert(n==1 and e.reason=="tmux")
            return "dashboard"
        end)
    "#,
    )?;
    let mut rt = Runtime::start(roots, false);
    let g = rt.initial()?.generation;
    // Hold the job until its caller has resumed, then let the same worker see it.
    let (held, queue) = mpsc::sync_channel(1);
    let worker = std::mem::replace(&mut rt.jobs, held);
    let err = rt.attached(g, FIRST).await.unwrap_err();
    assert!(err.to_string().contains("timed out"));
    rt.jobs = worker;
    rt.submit(queue.try_recv()?)?;
    assert_eq!(rt.attached(g, BACK).await?, Decision::Dashboard);
    assert!(rt.callback_errors().is_empty());
    Ok(())
}

#[tokio::test]
async fn an_expired_callback_cannot_decide_a_later_handoff() -> Result<()> {
    let (_home, roots) = profile(
        r#"
        orb.on("OrbAttached",function(e)
            if e.reason=="initial" then while true do end end
            return "dashboard"
        end)
    "#,
    )?;
    let mut rt = Runtime::start(roots, false);
    let g = rt.initial()?.generation;
    let err = tokio::time::timeout(Duration::from_secs(2), rt.attached(g, FIRST))
        .await?
        .unwrap_err();
    assert!(err.to_string().contains("OrbAttached"));
    assert_eq!(rt.attached(g, BACK).await?, Decision::Dashboard);
    assert!(rt.poll().is_empty());
    Ok(())
}

const PAGES: &str = r#"
    local plug=require("plug")
    plug.layout({name="one",plugin="home.lua",view="ordinary"})
    plug.attach({script="attach.lua",layouts={
        inbox={columns={
            {name="one", plugin="other.lua",view="good"},
            {name="two", plugin="other.lua",view="good"},
        }},
        broken={columns={
            {name="one", plugin="other.lua",view="good"},
            {name="two", plugin="other.lua",view="bad"},
        }},
    }})
"#;

#[tokio::test]
async fn named_mounts_activate_on_demand_and_cannot_inherit_another_owners_connections()
-> Result<()> {
    use connections::{Scope, Signal, Window};
    let (_home, roots) = pages()?;
    let local = roots.config.join("local");
    fs::create_dir_all(local.join("plugin"))?;
    trust::record(&roots, &[Identity::Local(local.canonicalize()?)])?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
        local plug=require("plug")
        plug.setup({{dir="local",cmd="Lazy"}})
        plug.layout({columns={
            {name="one",plugin="home.lua",view="ordinary"},
            {name="two",plugin="home.lua",view="ordinary"},
        }})
        plug.connect({script="attach.lua",allow={one={"two"}}})
        plug.attach({script="attach.lua",layouts={inbox={columns={
            {name="one",plugin="local",view="named"},
            {name="two",plugin="local",view="named"},
        }}}})
    "#,
    )?;
    fs::write(
        roots.config.join("plugin/attach.lua"),
        r#"
        orb.on("WindowFocused", function() orb.call("one","forward") end)
    "#,
    )?;
    fs::write(
        local.join("plugin/main.lua"),
        r#"
        orb.command("Lazy",function() end)
        orb.ui.dashboard("named",function()
            orb.export("receive",function() end)
            orb.export("forward",function() orb.call("two","receive") end)
            return orb.buf.get_or_create("lazy")
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    let first = rt.initial()?;
    assert!(
        first.deferred.iter().any(|name| name == "local"),
        "{first:?}"
    );
    rt.prepare_attachment(first.generation, Some("inbox".into()))
        .await?;
    assert!(registry(&rt).loaded.contains_key("local"));
    let mut windows = vec![];
    for (pane, name) in [(7, "one"), (8, "two")] {
        rt.submit(Job::Window(
            Route { pane, ..ROUTE },
            format!("inbox/{name}"),
        ))?;
        let Reply::Dashboard(_, panel, _) = receive(&rt) else {
            panic!("missing named window")
        };
        windows.push(Window {
            pane,
            name: name.into(),
            panel: Some(panel),
            pinned: false,
            visible: vec![],
        });
    }
    let scope = Arc::new(Scope::new(first.generation, "work".into(), 0, windows));
    rt.submit(Job::Connect(scope, vec![Signal::Focus]))?;
    let reply = receive(&rt);
    assert!(
        matches!(&reply,Reply::Connected(_,ids,Some(message)) if ids.len()==1 && message.contains("connection not allowed")),
        "{reply:?}"
    );
    rt.submit(Job::ClosePanes(vec![7, 8]))?;
    rt.submit(Job::Reload)?;
    let restored = registry(&rt);
    assert!(restored.deferred.iter().any(|name| name == "local"));
    Ok(())
}

fn pages() -> Result<(tempfile::TempDir, Roots)> {
    let (home, roots) = profile("orb.on('OrbAttached',function() return {layout='inbox'} end)")?;
    fs::write(roots.config.join("init.lua"), PAGES)?;
    fs::write(
        roots.config.join("plugin/home.lua"),
        "orb.ui.dashboard('ordinary',function() return orb.buf.get_or_create('home') end)",
    )?;
    fs::write(
        roots.config.join("plugin/other.lua"),
        r#"
        local n=0
        orb.ui.dashboard("good",function()
            n=n+1
            return orb.buf.get_or_create("view",{text=tostring(n)})
        end)
        orb.ui.dashboard("bad",function() error("private-text") end)
    "#,
    )?;
    Ok((home, roots))
}

#[tokio::test]
async fn preflight_is_atomic_private_and_separate_from_the_ordinary_home() -> Result<()> {
    let (_home, roots) = pages()?;
    let rt = Runtime::start(roots, false);
    let g = rt.initial()?.generation;
    assert!(
        rt.prepare_attachment(g + 1, Some("inbox".into()))
            .await
            .is_err()
    );
    let docs = rt.prepare_attachment(g, Some("inbox".into())).await?;
    assert_eq!(docs.len(), 2);
    assert!(docs.iter().all(|(owner, source, name)| owner == "other.lua"
        && matches!(source, Source::Personal(_))
        && name == "view"));
    assert_eq!(docs, rt.prepare_attachment(g, Some("inbox".into())).await?);
    let err = rt
        .prepare_attachment(g, Some("broken".into()))
        .await
        .unwrap_err();
    assert!(!format!("{err:#} {:?}", rt.callback_errors()).contains("private-text"));
    rt.submit(Job::Window(ROUTE, "broken/one".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    for (name, expected) in [("inbox/two", "2"), ("inbox/one", "1"), ("one", "")] {
        rt.submit(Job::Window(ROUTE, name.into()))?;
        let reply = receive(&rt);
        assert!(
            matches!(&reply,Reply::Dashboard(_,_,spec) if spec.text==expected),
            "{reply:?}"
        );
    }
    let ordinary = rt.prepare_attachment(g, None).await?;
    assert_eq!(ordinary.len(), 1);
    assert_eq!(ordinary[0].0, "home.lua");
    Ok(())
}

#[tokio::test]
async fn expired_preparation_and_late_revocation_do_not_create_mountable_windows() -> Result<()> {
    let (_home, roots) = pages()?;
    let mut rt = Runtime::start(roots, false);
    let info = rt.initial()?;
    let (held, queue) = mpsc::sync_channel(1);
    let worker = std::mem::replace(&mut rt.jobs, held);
    let result = rt
        .prepare_attachment(info.generation, Some("inbox".into()))
        .await;
    assert!(result.unwrap_err().to_string().contains("timed out"));
    rt.jobs = worker;
    rt.submit(queue.try_recv()?)?;
    rt.submit(Job::Window(ROUTE, "inbox/one".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    assert_eq!(
        rt.attached(info.generation, BACK).await?,
        Decision::Layout("inbox".into())
    );
    let policy = &info.previews["attach.lua"];
    assert!(policy.grant() && policy.revoke());
    assert!(
        rt.prepare_attachment(info.generation, Some("inbox".into()))
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn reload_rechecks_only_selected_pages_and_keeps_an_eligible_last_working_layout()
-> Result<()> {
    let (_home, roots) = pages()?;
    let rt = Runtime::start(roots.clone(), false);
    let g = rt.initial()?.generation;
    rt.prepare_attachment(g, Some("inbox".into())).await?;
    rt.submit(Job::Window(ROUTE, "inbox/one".into()))?;
    assert!(matches!(receive(&rt), Reply::Dashboard(..)));
    let init = roots.config.join("init.lua");
    fs::write(&init, PAGES.replacen("view=\"good\"", "view=\"bad\"", 1))?;
    rt.submit(Job::Reload)?;
    let failed = registry(&rt);
    assert_eq!(failed.generation, g);
    assert!(failed.dashboard_reload_error.is_some());
    assert!(!format!("{failed:?} {:?}", rt.callback_errors()).contains("private-text"));
    fs::write(init, PAGES)?;
    rt.submit(Job::Reload)?;
    let fresh = registry(&rt);
    assert!(fresh.generation > g && fresh.attachment_errors.is_empty());
    rt.submit(Job::Window(
        Route {
            generation: fresh.generation,
            ..ROUTE
        },
        "inbox/two".into(),
    ))?;
    assert!(matches!(receive(&rt), Reply::Dashboard(_,_,s) if s.text=="2"));
    Ok(())
}

#[tokio::test]
async fn a_draft_on_a_named_page_blocks_removal_and_revocation_unloads_only_that_page() -> Result<()>
{
    let (_home, roots) = pages()?;
    let rt = Runtime::start(roots.clone(), false);
    let first = rt.initial()?;
    rt.prepare_attachment(first.generation, Some("inbox".into()))
        .await?;
    for (config, slot) in [
        (PAGES.replace("inbox=", "renamed="), "inbox/one"),
        (
            PAGES.replace("name=\"one\", ", "name=\"renamed\", "),
            "inbox/one",
        ),
        (PAGES.replace("name=\"two\"", "name=\"renamed\""), "inbox/"),
    ] {
        fs::write(roots.config.join("init.lua"), config)?;
        rt.submit(Job::ReloadKeeping(
            vec![Some(slot.to_owned())],
            Default::default(),
        ))?;
        let old = registry(&rt);
        assert_eq!(old.generation, first.generation);
        assert!(old.dashboard_reload_error.unwrap().contains("draft"));
    }
    let access = &first.previews["other.lua"];
    assert!(access.grant() && access.revoke());
    rt.submit(Job::Window(ROUTE, "inbox/one".into()))?;
    let revoked = registry(&rt);
    assert!(revoked.attachment_errors.contains_key("inbox"));
    assert!(revoked.layout.is_some());
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    rt.submit(Job::Window(ROUTE, "one".into()))?;
    assert!(matches!(receive(&rt), Reply::Dashboard(..)));
    Ok(())
}
