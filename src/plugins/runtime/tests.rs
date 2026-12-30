use super::*;
use std::fs;

#[path = "tests/attachment.rs"]
mod attachment_tests;
mod composer_selection;
mod dashboard_actions;
mod dev;
pub(super) mod distributions;
mod layout;
mod lifecycle_worker;
mod local_reload;
mod messages;
mod pickers;
mod reader_selection;
mod selection;
#[path = "tests/connections.rs"]
mod wiring;

const WAITING: &str = include_str!("../../../examples/waiting.orbmux/plugin/waiting.lua");
const ROUTE: Route = Route {
    pane: 5,
    generation: 1,
    revision: 3,
};

fn fixture() -> Result<(tempfile::TempDir, Roots)> {
    let dir = tempfile::tempdir()?;
    let roots = Roots {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        state: dir.path().join("state"),
    };
    fs::create_dir_all(roots.config.join("plugin"))?;
    Ok((dir, roots))
}

fn receive(runtime: &Runtime) -> Reply {
    runtime
        .replies
        .recv_timeout(Duration::from_secs(3))
        .unwrap()
}

fn registry(runtime: &Runtime) -> Registry {
    let reply = receive(runtime);
    let Reply::Registry(registry) = reply else {
        panic!("{reply:?}")
    };
    *registry
}

#[test]
fn dashboard_factory_uses_only_the_selected_plugin_and_preserves_a_working_root() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let script = roots.config.join("plugin/check.lua");
    let config = r#"require('plug').dashboard({plugin="check.lua",view="home"})"#;
    let source = r#"
        local count = 0
        orb.ui.dashboard("home", function()
          count = count + 1
          local b = orb.buf.get_or_create("home", {editable=false, text=tostring(count)})
          return b, {threads=true,filter=true,regions=function(c,rows)
            c:thread(1,1,1,4,1)
          end}
        end)
        orb.command("Show", function()
          orb.ui.threads({title="Overlay", filter=function() return true end})
        end)
    "#;
    fs::write(&init, config)?;
    fs::write(&script, source)?;
    fs::write(
        roots.config.join("plugin/other.lua"),
        r#"orb.ui.dashboard("home", function() error("wrong owner") end)"#,
    )?;
    let rt = Runtime::start(roots, false);
    let initial = registry(&rt);
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    assert_eq!(initial.dashboard.unwrap().unwrap().plugin, "check.lua");
    let mount = |route| -> Result<_> {
        rt.submit(Job::Dashboard(route))?;
        let reply = receive(&rt);
        let Reply::Dashboard(r, id, d) = reply else {
            panic!("{reply:?}")
        };
        assert_eq!(r, route);
        assert!(d.threads && d.filter && d.regions && !d.editable);
        Ok((id, d.text))
    };
    let (id, text) = mount(ROUTE)?;
    assert_eq!(text, "1");
    assert_eq!(mount(Route { pane: 8, ..ROUTE })?.1, "2");
    rt.submit(Job::Invoke(ROUTE, "Show".into()))?;
    assert!(matches!(receive(&rt), Reply::Open(ROUTE, ..)));
    let draw = || -> Result<_> {
        rt.submit(Job::Regions(
            ROUTE,
            id,
            regions::Input {
                dashboard: None,
                width: 40,
                height: 8,
                initial: true,
                selected: None,
                movement: None,
                threads: vec![Summary {
                    execution_host: "laptop".into(),
                    thread_id: "one".into(),
                    ..Default::default()
                }],
                query: Some(String::new()),
            },
        ))?;
        Ok(receive(&rt))
    };
    for (setup, body) in [
        (config, "invalid syntax!"),
        (
            config,
            r#"orb.ui.dashboard("home", function() error("BROKEN") end)"#,
        ),
        (
            config,
            r#"orb.ui.dashboard("home", function() return {} end)"#,
        ),
        (config, r#"orb.ui.dashboard("other", function() end)"#),
        (
            r#"require('plug').dashboard({plugin="check.lua",view=2})"#,
            source,
        ),
    ] {
        fs::write(&init, setup)?;
        fs::write(&script, body)?;
        rt.submit(Job::Reload)?;
        let retained = registry(&rt);
        assert_eq!(retained.generation, initial.generation);
        let notice = retained.dashboard_reload_error.unwrap();
        if body.contains("BROKEN") {
            assert!(notice.len() <= 100 && notice.contains("BROKEN"), "{notice}");
        }
        let result = draw()?;
        assert!(
            matches!(&result, Reply::Regions(ROUTE, _, Ok(layout)) if layout.regions[0].id=="laptop/one"),
            "{result:?}"
        );
    }
    // A replacement in the same pane releases the previous root even
    // before Close catches up, so late draws cannot run an old callback.
    assert_eq!(mount(ROUTE)?.1, "3");
    assert!(matches!(draw()?, Reply::Regions(ROUTE, _, Err(_))));
    fs::write(&init, config)?;
    fs::write(script, source)?;
    rt.submit(Job::Reload)?;
    let fresh = registry(&rt);
    assert!(fresh.dashboard_reload_error.is_none());
    assert!(fresh.generation > initial.generation);
    assert_eq!(
        mount(Route {
            generation: fresh.generation,
            ..ROUTE
        })?
        .1,
        "1"
    );
    Ok(())
}

#[test]
fn dashboard_discovery_errors_offer_recovery_after_a_valid_selection() -> Result<()> {
    let (_home, roots) = fixture()?;
    let scripts = roots.config.join("plugin");
    fs::rename(&scripts, roots.config.join("moved"))?;
    fs::write(scripts, "not a directory")?;
    fs::write(
        roots.config.join("init.lua"),
        "require('plug').dashboard({plugin='home.lua',view='x'})",
    )?;
    let registry = Runtime::start(roots, false).initial()?;
    assert!(matches!(registry.dashboard, Some(Err(message)) if message.contains("plugin")));
    Ok(())
}

#[test]
fn dashboard_failed_reload_keeps_its_callbacks_but_retires_ineligible_owners() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let script = roots.config.join("plugin/check.lua");
    let removed = roots.config.join("plugin/other.lua");
    let setup = r#"
        local plug = require('plug')
        plug.setup({{dir="before",name="alias"}})
        plug.dashboard({plugin="check.lua",view="home"})
    "#;
    fs::write(&init, setup)?;
    for folder in ["before", "after"] {
        let dir = roots.config.join(folder);
        fs::create_dir_all(dir.join("plugin"))?;
        fs::write(
            dir.join("plugin/test.lua"),
            "orb.command('Alias', function() end)",
        )?;
        trust::record(&roots, &[Identity::Local(dir.canonicalize()?)])?;
    }
    fs::write(
        &script,
        r#"orb.ui.dashboard("home", function()
          return orb.buf.get_or_create("home"), {render=function(c) c:buffer(1,1,c.width,c.height) end}
        end)"#,
    )?;
    fs::write(
        &removed,
        r#"orb.command("Other", function()
          orb.ui.threads({title="Other", filter=function() return true end})
        end)"#,
    )?;
    fs::write(
        roots.config.join("plugin/private.lua"),
        "orb.command('Private', function() end)",
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let old = rt.initial()?;
    assert!(old.previews["private.lua"].grant());
    assert!(old.commands.contains_key("Alias"));
    rt.submit(Job::Dashboard(ROUTE))?;
    let Reply::Dashboard(_, root, _) = receive(&rt) else {
        panic!("dashboard not mounted")
    };
    rt.submit(Job::Invoke(ROUTE, "Other".into()))?;
    let Reply::Open(_, overlay, _, owner) = receive(&rt) else {
        panic!("overlay not mounted")
    };
    assert_eq!(owner, "other.lua");
    fs::write(
        &script,
        "orb.ui.dashboard('home', function() error('broken') end)",
    )?;
    fs::write(&init, setup.replace("before", "after"))?;
    fs::rename(removed, roots.config.join("other.lua"))?;
    rt.submit(Job::Reload)?;
    let retained = registry(&rt);
    assert_eq!(retained.generation, old.generation);
    assert_eq!(retained.dashboard, old.dashboard);
    assert!(retained.dashboard_reload_error.is_some());
    assert!(old.previews["private.lua"].retired());
    for name in ["other.lua", "private.lua", "alias"] {
        assert!(!retained.loaded.contains_key(name), "{name}");
        assert!(!retained.previews.contains_key(name), "{name}");
        assert!(
            !retained
                .commands
                .values()
                .any(|binding| binding.owner == name)
        );
    }
    rt.submit(Job::Canvas(
        ROUTE,
        root,
        canvas::Input::new(40, 4, StatusCounts::default()),
    ))?;
    assert!(matches!(receive(&rt), Reply::Canvas(_, _, Ok(_))));
    rt.submit(Job::Filter(ROUTE, overlay, vec![]))?;
    assert!(matches!(receive(&rt), Reply::Error(_, msg) if msg.contains("panel closed")));
    Ok(())
}

#[test]
fn dashboard_failed_first_selection_keeps_the_bundled_provider_available() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let rt = Runtime::start(roots, false);
    let first = rt.initial()?;
    assert_eq!(
        first.dashboard.as_ref().unwrap().as_ref().unwrap().plugin,
        "bundled/dashboard"
    );
    for spec in [
        "require('plug').dashboard('invalid')",
        "require('plug').dashboard({plugin='missing.lua',view='x'})",
    ] {
        fs::write(&init, spec)?;
        rt.submit(Job::Reload)?;
        let next = registry(&rt);
        assert_eq!(next.generation, first.generation);
        assert_eq!(next.dashboard, first.dashboard);
        assert!(next.dashboard_reload_error.is_some());
        rt.submit(Job::Dashboard(ROUTE))?;
        assert!(matches!(receive(&rt), Reply::Dashboard(ROUTE, ..)));
    }
    Ok(())
}

#[test]
fn dashboard_bundled_provider_is_local_and_retires_when_disabled() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    fs::remove_dir(roots.config.join("plugin"))?;
    fs::remove_dir(&roots.config)?;
    for rt in [
        Runtime::start_reader(roots.clone(), false),
        Runtime::start(roots.clone(), true),
    ] {
        assert!(rt.initial()?.dashboard.is_none());
        rt.submit(Job::Dashboard(ROUTE))?;
        assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    }
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    assert!(initial.graph.nodes.is_empty() && initial.loaded.is_empty());
    rt.submit(Job::Dashboard(ROUTE))?;
    let Reply::Dashboard(ROUTE, id, spec) = receive(&rt) else {
        panic!("no dashboard with an empty profile");
    };
    assert!(!spec.editable);
    assert_eq!(spec.source, Source::Bundled);
    assert_eq!(spec.owner, "bundled/dashboard");
    assert!(!roots.config.exists() && !roots.data.exists() && !roots.state.exists());

    fs::create_dir_all(roots.config.join("plugin"))?;
    fs::write(
        roots.config.join("plugin/other.lua"),
        "orb.command('Other', function() end)",
    )?;
    fs::write(&init, "require('plug').dashboard(false)")?;
    rt.submit(Job::Reload)?;
    let off = registry(&rt);
    assert!(off.generation > initial.generation);
    assert!(matches!(off.dashboard, Some(Err(ref msg)) if msg.contains("disabled")));
    assert!(off.commands.contains_key("Other"));
    let route = Route {
        generation: off.generation,
        ..ROUTE
    };
    rt.submit(Job::Dashboard(ROUTE))?;
    rt.submit(Job::Dashboard(route))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(r), _) if r == route));
    rt.submit(Job::Canvas(
        route,
        id,
        canvas::Input::new(40, 4, StatusCounts::default()),
    ))?;
    assert!(
        matches!(receive(&rt), Reply::Canvas(_, _, Err(message)) if message.contains("closed"))
    );
    let fresh = Runtime::start(roots, false).initial()?;
    assert_eq!(fresh.dashboard, off.dashboard);
    fs::write(
        &init,
        "require('plug').dashboard({plugin='missing',view='x'})",
    )?;
    rt.submit(Job::Reload)?;
    let rejected = registry(&rt);
    assert_eq!(rejected.generation, off.generation);
    assert_eq!(rejected.dashboard, off.dashboard);
    assert!(rejected.dashboard_reload_error.is_some());

    fs::write(init, "")?;
    rt.submit(Job::Reload)?;
    let restored = registry(&rt);
    assert_eq!(restored.dashboard, initial.dashboard);
    rt.submit(Job::Dashboard(Route {
        generation: restored.generation,
        ..ROUTE
    }))?;
    assert!(matches!(receive(&rt), Reply::Dashboard(_, new, _) if new != id));
    Ok(())
}

#[test]
fn dashboard_replacement_returns_a_lazy_provider_to_its_original_triggers() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let local = roots.config.join("local");
    fs::create_dir_all(local.join("plugin"))?;
    fs::write(
        local.join("plugin/main.lua"),
        r#"
        orb.ui.dashboard("home", function() return orb.buf.get_or_create("home") end)
        orb.command("Open", function()
            orb.ui.threads({title="Extra", filter=function() return true end})
        end)
        orb.command("WhileLoaded", function() end)
    "#,
    )?;
    trust::record(&roots, &[Identity::Local(local.canonicalize()?)])?;
    let setup = "require('plug').setup({{dir='local',cmd='Open'}})";
    fs::write(
        &init,
        format!("{setup}\nrequire('plug').dashboard({{plugin='local',view='home'}})"),
    )?;
    let rt = Runtime::start(roots, false);
    let first = rt.initial()?;
    assert!(first.commands.contains_key("WhileLoaded"));
    fs::write(init, setup)?;
    rt.submit(Job::Reload)?;
    let next = registry(&rt);
    assert!(next.deferred.iter().any(|name| name == "local"));
    assert!(!next.commands.contains_key("WhileLoaded"));
    let route = Route {
        generation: next.generation,
        ..ROUTE
    };
    rt.submit(Job::Invoke(route, "Open".into()))?;
    assert!(registry(&rt).commands.contains_key("WhileLoaded"));
    assert!(matches!(receive(&rt), Reply::Open(_, _, title, _) if title=="Extra"));
    Ok(())
}

#[test]
fn dashboard_rejects_malformed_configuration_and_unsafe_factories() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let script = roots.config.join("plugin/check.lua");
    for spec in [
        "root({plugin='before-parse-error.lua'",
        "root()",
        "root({})",
        "root('check.lua')",
        "root(nil)",
        "root(true)",
        "root(false, false)",
        "root(false) root(false)",
        "root(false) require('plug').layout({name='extra',plugin='p',view='x'})",
        "root({plugin='bundled/dashboard',view='dashboard'})",
        "root({plugin='check.lua',view=123})",
        "root({plugin='check.lua',view='x'}) error('later failure')",
        "root({plugin='../bad.lua',view='x'})",
        "root({plugin='check.lua',view='x/y'})",
        "root({plugin='check.lua',view='x',place='split'})",
        "root({plugin='check.lua',view='x'}, {})",
        "root({plugin='check.lua',view='x'}) root({plugin='check.lua',view='x'})",
    ] {
        fs::write(
            &init,
            format!("local root = require('plug').dashboard\n{spec}"),
        )?;
        assert!(config::read(&roots).is_err(), "{spec}");
        let rt = Runtime::start(roots.clone(), false);
        assert!(matches!(rt.initial()?.dashboard, Some(Err(_))), "{spec}");
    }
    fs::write(
        &init,
        r#"require('plug').dashboard({plugin="check.lua",view="home"})"#,
    )?;
    for body in [
        "return b, false",
        r#"return b, {place="popup"}"#,
        "return b, {threads=true}",
        "return b, {regions=function() end}",
        "orb.view.open(b)",
        "orb.thread.compose()",
        "orb.ui.dashboard('x', function() end)",
        "error('factory error')",
    ] {
        fs::write(
            &script,
            format!(
                "orb.ui.dashboard('home', function() local b=orb.buf.get_or_create('x') {body} end)"
            ),
        )?;
        let rt = Runtime::start(roots.clone(), false);
        let info = rt.initial()?;
        assert!(matches!(info.dashboard, Some(Err(_))), "{body}");
        rt.submit(Job::Dashboard(ROUTE))?;
        assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    }
    Ok(())
}

#[test]
fn dashboard_requires_approved_dependencies_and_skips_direct_or_clean_launches() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    let board = roots.config.join("board");
    let dep = roots.config.join("library");
    fs::create_dir_all(board.join("plugin"))?;
    fs::create_dir_all(dep.join("lua"))?;
    fs::write(dep.join("lua/greeting.lua"), "return 'hello'")?;
    let setup = r#"
        local plug = require('plug')
        plug.setup({{dir="board",name="mine",cmd="Open",dependencies={{dir="library"}}}})
        plug.dashboard({plugin="mine",view="home"})
    "#;
    fs::write(&init, setup)?;
    fs::write(
        board.join("plugin/view.lua"),
        r#"
        orb.command("Open", function() end)
        orb.ui.dashboard("home", function()
          return orb.buf.get_or_create("home", {text=require('greeting')})
        end)
    "#,
    )?;
    trust::record(&roots, &[Identity::Local(board.canonicalize()?)])?;
    let rt = Runtime::start(roots.clone(), false);
    let blocked = rt.initial()?;
    assert!(matches!(blocked.dashboard, Some(Err(_))));
    assert_eq!(blocked.pending, [dep.canonicalize()?]);
    trust::record(&roots, &[Identity::Local(dep.canonicalize()?)])?;
    let clean = Runtime::start(roots.clone(), true).initial()?;
    assert!(clean.dashboard.is_none() && clean.loaded.is_empty());
    let reader = Runtime::start_reader(roots.clone(), false).initial()?;
    assert!(reader.dashboard.is_none());
    assert!(reader.deferred.iter().any(|name| name == "mine"));
    rt.submit(Job::Reload)?;
    let enabled = registry(&rt);
    assert_eq!(enabled.dashboard.unwrap().unwrap().plugin, "mine");
    assert!(enabled.loaded.contains_key("library"));
    let route = Route {
        generation: enabled.generation,
        ..ROUTE
    };
    rt.submit(Job::Dashboard(route))?;
    assert!(matches!(receive(&rt), Reply::Dashboard(_,_,spec) if spec.text == "hello"));

    // Both plugins are reloaded as one group because they depend on the
    // same library. A new board cannot retain handles from the rejected VM.
    let sibling = roots.config.join("sibling");
    fs::create_dir_all(sibling.join("plugin"))?;
    trust::record(&roots, &[Identity::Local(sibling.canonicalize()?)])?;
    fs::write(sibling.join("plugin/fail.lua"), "error('sibling failed')")?;
    fs::write(
        &init,
        setup.replace(
            "plug.setup({",
            "plug.setup({{dir='sibling',dependencies={{dir='library'}}},",
        ),
    )?;
    rt.submit(Job::Reload)?;
    let rejected = registry(&rt);
    assert_eq!(rejected.generation, enabled.generation);
    assert!(
        rejected
            .dashboard_reload_error
            .unwrap()
            .contains("sibling failed")
    );

    fs::write(
        &init,
        setup.replace("dir=\"board\"", "dir=\"board\",enabled=false"),
    )?;
    rt.submit(Job::Reload)?;
    let disabled = registry(&rt);
    assert!(matches!(disabled.dashboard, Some(Err(_))));
    assert!(!disabled.loaded.contains_key("mine"));
    assert!(disabled.generation > enabled.generation);
    Ok(())
}

#[test]
fn dashboard_preview_revocation_drops_the_prepared_factory_and_callbacks() -> Result<()> {
    let (_home, roots) = fixture()?;
    let script = roots.config.join("plugin/check.lua");
    fs::write(
        roots.config.join("init.lua"),
        r#"require("plug").dashboard({plugin="check.lua",view="x"})"#,
    )?;
    fs::write(
        &script,
        r#"orb.ui.dashboard("x", function() return orb.buf.get_or_create("hi") end)"#,
    )?;
    let rt = Runtime::start(roots, false);
    let info = rt.initial()?;
    let grant = &info.previews["check.lua"];
    assert!(grant.grant() && grant.revoke());
    rt.submit(Job::Dashboard(ROUTE))?;
    assert!(matches!(registry(&rt).dashboard, Some(Err(_))));
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    fs::write(&script, "invalid syntax!")?;
    rt.submit(Job::Reload)?;
    assert!(matches!(registry(&rt).dashboard, Some(Err(_))));
    Ok(())
}

#[test]
fn buffer_handles_are_opaque_and_expire_when_the_invocation_ends() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"
        local previous
        orb.command("Open", function()
          previous = orb.buf.get_or_create("notes", {text="seed", editable=true})
          assert(type(previous) == "userdata")
          orb.view.open(previous)
        end)
        orb.command("Old", function() orb.view.open(previous) end)
        orb.command("Fake", function() orb.view.open({name="notes"}) end)
        orb.command("Bad", function() orb.buf.get_or_create("notes", {text=123}) end)
        orb.command("Many", function()
          for n=1,1000 do orb.buf.get_or_create("n" .. n) end
        end)
        orb.command("Reserved", function()
          local b = orb.buf.get_or_create("notes")
          orb.keymap.set("q", function() end, {buffer=b})
        end)
        orb.on("DashboardEnter", function() orb.buf.get_or_create("late") end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Open".into()))?;
    let reply = receive(&rt);
    assert!(!matches!(reply, Reply::Error(..)), "{reply:?}");
    for name in ["Old", "Fake", "Bad", "Many", "Reserved"] {
        rt.submit(Job::Invoke(ROUTE, name.into()))?;
        assert!(
            matches!(receive(&rt), Reply::Error(Some(ROUTE), _)),
            "{name}"
        );
    }
    rt.submit(Job::Event(Event::DashboardEnter))?;
    assert!(matches!(receive(&rt), Reply::Error(None, _)));
    Ok(())
}

#[test]
fn buffer_source_is_the_approved_checkout_even_when_loaded_through_an_alias() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("original");
    fs::create_dir_all(dir.join("plugin"))?;
    fs::write(
        dir.join("plugin/scratch.lua"),
        include_str!("../../../examples/scratch.orbmux/plugin/scratch.lua"),
    )?;
    std::os::unix::fs::symlink(&dir, roots.config.join("local"))?;
    fs::write(
        roots.config.join("init.lua"),
        r#"require("plug").setup({{dir="local"}})"#,
    )?;
    let approved = dir.canonicalize()?;
    trust::record(&roots, &[Identity::Local(approved.clone())])?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Scratch".into()))?;
    let Reply::BufferOpen(ROUTE, _, spec) = receive(&rt) else {
        panic!("missing buffer")
    };
    assert_eq!(spec.source, Source::Local(approved));
    Ok(())
}

#[test]
fn placed_buffer_moves_only_its_own_callbacks_into_the_new_pane() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"
        orb.command("Open", function()
          local b = orb.buf.get_or_create("notes")
          orb.view.open(b, {render=function(c)
            c:text(1,1,"Here")
            c:buffer(2,1,c.width,c.height)
          end})
        end)
    "#,
    )?;
    fs::write(
        roots.config.join("init.lua"),
        r#"require('plug').place({['check.lua']='split'})"#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    let open = || -> Result<_> {
        rt.submit(Job::Invoke(ROUTE, "Open".into()))?;
        let Reply::BufferOpen(ROUTE, id, _) = receive(&rt) else {
            panic!("expected buffer")
        };
        Ok(id)
    };
    let first = open()?;
    let second = open()?;
    let target = Route {
        pane: ROUTE.pane + 1,
        ..ROUTE
    };
    let check = |route, id| -> Result<_> {
        rt.submit(Job::Canvas(
            route,
            id,
            canvas::Input::new(40, 4, StatusCounts::default()),
        ))?;
        let Reply::Canvas(_, _, result) = receive(&rt) else {
            panic!("expected canvas reply")
        };
        Ok(result.is_ok())
    };
    rt.submit(Job::MoveBuffer(ROUTE, second, target.pane))?;
    assert!(check(ROUTE, first)?);
    assert!(!check(target, first)?);
    assert!(check(target, second)?);
    assert!(!check(ROUTE, second)?);
    rt.submit(Job::Close(second))?;
    assert!(!check(target, second)?);
    assert!(check(ROUTE, first)?);
    Ok(())
}

#[test]
fn canvas_render_is_scoped_to_one_callback_panel_and_generation() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"
        local previous
        orb.command("Open", function()
          local b = orb.buf.get_or_create("notes")
          orb.view.open(b, {render=function(c, counts)
            assert(type(c) == "userdata" and c.line == nil and c.draft == nil)
            if previous then previous:text(1,1,"stale") end
            previous = c
            c:text(1,1,counts.working .. " running", "Accent")
            c:buffer(2,1,c.width,c.height-1)
          end})
        end)
        orb.command("Wrong", function()
          orb.view.open(orb.buf.get_or_create("n"), {render="not a function"})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Wrong".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    rt.submit(Job::Invoke(ROUTE, "Open".into()))?;
    let Reply::BufferOpen(ROUTE, id, spec) = receive(&rt) else {
        panic!("missing editor")
    };
    assert!(spec.render);
    let input = canvas::Input::new(
        40,
        4,
        StatusCounts {
            working: 2,
            ..StatusCounts::default()
        },
    );
    rt.submit(Job::Canvas(Route { pane: 7, ..ROUTE }, id, input))?;
    assert!(matches!(receive(&rt), Reply::Canvas(_, _, Err(_))));
    rt.submit(Job::Canvas(ROUTE, id, input))?;
    let Reply::Canvas(ROUTE, panel, Ok(canvas)) = receive(&rt) else {
        panic!("expected drawing")
    };
    assert_eq!(panel, id);
    assert_eq!(canvas.drawings[0].text, "2 running");
    assert_eq!(canvas.buffer.height, 2);
    rt.submit(Job::Canvas(ROUTE, id, input))?;
    assert!(matches!(receive(&rt), Reply::Canvas(ROUTE, _, Err(_))));
    assert!(
        rt.callback_errors()
            .join("\n")
            .contains("check.lua · render")
    );
    rt.submit(Job::Close(id))?;
    rt.submit(Job::Canvas(ROUTE, id, input))?;
    assert!(
        matches!(receive(&rt), Reply::Canvas(ROUTE, _, Err(error)) if error.contains("closed"))
    );
    rt.submit(Job::Reload)?;
    let generation = registry(&rt).generation;
    rt.submit(Job::Canvas(ROUTE, id, input))?;
    rt.submit(Job::Canvas(
        Route {
            generation,
            ..ROUTE
        },
        id,
        input,
    ))?;
    assert!(
        matches!(receive(&rt), Reply::Canvas(route, _, Err(_)) if route.generation == generation)
    );
    Ok(())
}

#[test]
fn region_views_require_a_read_only_buffer_and_exclusive_renderer() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"
        local function draw(c) end
        local function board()
          return orb.buf.get_or_create("board", {editable=false})
        end
        orb.command("Editable", function()
          orb.view.open(orb.buf.get_or_create("notes"), {regions=draw})
        end)
        orb.command("Both", function() orb.view.open(board(), {regions=draw, render=draw}) end)
        orb.command("Invalid", function() orb.view.open(board(), {regions=true}) end)
        orb.command("NoRegions", function() orb.view.open(board(), {threads=true}) end)
        orb.command("Disabled", function() orb.view.open(board(), {threads=false}) end)
        orb.command("Render", function() orb.view.open(board(), {render=draw, threads=true}) end)
        orb.command("Wrong", function() orb.view.open(board(), {regions=draw, threads=1}) end)
        orb.command("String", function() orb.view.open(board(), {regions=draw, threads="false"}) end)
        orb.command("FilterPlain", function() orb.view.open(board(), {filter=true}) end)
        orb.command("FilterStatic", function() orb.view.open(board(), {regions=draw, filter=true}) end)
        orb.command("FilterInvalid", function()
          orb.view.open(board(), {regions=draw, threads=true, filter=1})
        end)
        orb.command("FilterSlash", function()
          local b = board()
          orb.keymap.set("/", draw, {buffer=b})
          orb.view.open(b, {regions=draw, threads=true, filter=true})
        end)
        orb.command("Plain", function()
          local b = board()
          orb.keymap.set("j", draw, {buffer=b})
          orb.view.open(b)
        end)
        orb.command("Canvas", function()
          local b = board()
          orb.keymap.set("j", draw, {buffer=b})
          orb.view.open(b, {render=draw})
        end)
        orb.command("Reserved", function()
          local b = board()
          orb.keymap.set(":", draw, {buffer=b})
          orb.view.open(b, {regions=draw})
        end)
        orb.command("Late", function()
          local b = board()
          orb.view.open(b, {regions=draw})
          orb.keymap.set("l", draw, {buffer=b})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    for command in [
        "Editable",
        "Both",
        "Invalid",
        "NoRegions",
        "Disabled",
        "Render",
        "Wrong",
        "String",
        "FilterPlain",
        "FilterStatic",
        "FilterInvalid",
        "FilterSlash",
        "Plain",
        "Canvas",
        "Reserved",
        "Late",
    ] {
        rt.submit(Job::Invoke(ROUTE, command.into()))?;
        assert!(
            matches!(receive(&rt), Reply::Error(Some(ROUTE), _)),
            "{command}"
        );
    }
    Ok(())
}

#[test]
fn region_movement_uses_a_fresh_copy_and_keeps_only_surviving_ids() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/board.lua"),
        r#"
        orb.command("Board", function()
          local b = orb.buf.get_or_create("board", {editable=false, text="fallback"})
          local old
          orb.keymap.set("l", function(ctx)
            assert(ctx.width == 80 and ctx.height == 3 and #ctx.regions == 2)
            assert(ctx.line == nil and ctx.draft == nil and ctx.drawings == nil)
            assert(ctx.threads == nil and ctx.regions[1].thread == nil and ctx.query == nil)
            assert(ctx.selected == "one" or ctx.selected == nil)
            local second = ctx.regions[2]
            assert(second.id == "two" and second.row == 1 and second.column == 5)
            assert(second.width == 4 and second.height == 2 and second.highlight == "Accent")
            old = ctx
            ctx.regions[1].id = "changed"
            return second.id
          end, {buffer=b,desc="Right"})
          orb.keymap.set("j", function(ctx)
            assert(ctx ~= old and ctx.regions ~= old.regions and ctx.regions[1].id == "one")
            assert(ctx.selected == "two")
            ctx.selected = "one"
          end, {buffer=b})
          orb.view.open(b, {threads=false, regions=function(c, ...)
            assert(select('#', ...) == 0 and c.thread == nil)
            local function item(id, col)
              if c:region(id,1,col,4,2,"Accent") then c:text(1,col,id) end
            end
            if c.width == 80 then item("one",1) item("two",5)
            elseif c.width == 40 then item("two",1) item("one",5)
            else item("one",1) end
          end})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).keys.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Board".into()))?;
    let Reply::BufferOpen(ROUTE, id, spec) = receive(&rt) else {
        panic!("missing board")
    };
    assert!(spec.regions && !spec.render && !spec.editable && !spec.threads);
    assert_eq!(spec.mappings[&'l'], "Right");
    let draw = |width, previous: Option<&regions::Layout>, key: Option<char>| -> Result<_> {
        rt.submit(Job::Regions(
            ROUTE,
            id,
            regions::Input {
                dashboard: None,
                width,
                height: 3,
                initial: previous.is_none(),
                selected: previous.and_then(|layout| layout.selected.clone()),
                movement: key.map(|key| (key, previous.unwrap().regions.clone())),
                threads: vec![Summary::default()],
                query: None,
            },
        ))?;
        let reply = receive(&rt);
        let Reply::Regions(ROUTE, panel, Ok(layout)) = reply else {
            panic!("{reply:?}")
        };
        assert_eq!(panel, id);
        assert_eq!(
            layout.drawings.first().map(|d| d.text.as_str()),
            layout.selected.as_deref()
        );
        Ok(layout)
    };
    let initial = draw(80, None, None)?;
    assert_eq!(initial.selected.as_deref(), Some("one"));
    let moved = draw(80, Some(&initial), Some('l'))?;
    assert_eq!(moved.selected.as_deref(), Some("two"));
    let stayed = draw(80, Some(&moved), Some('j'))?;
    assert_eq!(stayed.selected, moved.selected);
    let resized = draw(40, Some(&stayed), None)?;
    assert_eq!(resized.selected, moved.selected);
    assert_eq!(resized.drawings[0].column, 1);
    let disappeared = draw(10, Some(&resized), None)?;
    assert!(disappeared.selected.is_none());
    let restored = draw(80, Some(&disappeared), None)?;
    assert!(restored.selected.is_none());
    let chosen = draw(80, Some(&restored), Some('l'))?;
    assert_eq!(chosen.selected.as_deref(), Some("two"));
    Ok(())
}

#[test]
fn live_region_moves_resolve_original_addresses_across_snapshot_changes() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/board.lua"),
        r#"
        orb.command("Board", function()
          local b = orb.buf.get_or_create("board", {editable=false})
          local previous, old
          orb.keymap.set("j", function(ctx)
            assert(ctx.selected == "laptop/review" and ctx.regions[2].id == "devbox/review")
            assert(ctx.query == nil)
            assert(ctx.regions[2].thread == 2 and ctx.regions[3].thread == nil)
            assert(ctx.threads ~= old and ctx.threads[2] ~= old[2])
            assert(ctx.threads[2].workspace_name == "Work" and ctx.threads[2].provider == nil)
            assert(ctx.threads[2].execution_host == "devbox" and ctx.threads[2].thread_id == "review")
            ctx.threads[2].thread_id = "forged"
            ctx.regions[2].thread = 1
            old = ctx.threads
            return ctx.regions[2].id
          end, {buffer=b})
          orb.keymap.set("x", function() previous:thread(1,9,1,1,1) end, {buffer=b})
          orb.keymap.set("c", function() orb.thread.compose() end, {buffer=b})
          orb.keymap.set("/", function() end, {buffer=b})
          orb.view.open(b, {threads=true, filter=false, regions=function(c, threads, ...)
            assert(select('#', ...) == 0)
            assert(threads ~= old)
            previous, old = c, threads
            for i, t in ipairs(threads) do
              assert(t.thread_id == "review" and t.workspace_name == "Work" and t.provider == nil)
              local host = t.execution_host
              t.execution_host = "fake"
              if c:thread(i,i,1,10,1) then c:text(i,1,host) end
            end
            c:region("other",4,1,10,1)
          end})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Board".into()))?;
    let Reply::BufferOpen(ROUTE, id, spec) = receive(&rt) else {
        panic!("missing board")
    };
    assert!(spec.threads && spec.regions && !spec.editable && !spec.filter);
    assert!(spec.mappings.contains_key(&'/'));
    let draw =
        |hosts: &[&str], previous: Option<&regions::Layout>, key: Option<char>| -> Result<_> {
            let threads = hosts
                .iter()
                .map(|host| Summary {
                    execution_host: (*host).into(),
                    thread_id: "review".into(),
                    workspace_name: "Work".into(),
                    online: true,
                    ..Summary::default()
                })
                .collect();
            rt.submit(Job::Regions(
                ROUTE,
                id,
                regions::Input {
                    dashboard: None,
                    width: 80,
                    height: 10,
                    initial: previous.is_none(),
                    selected: previous.and_then(|layout| layout.selected.clone()),
                    movement: key.map(|key| (key, previous.unwrap().regions.clone())),
                    threads,
                    query: None,
                },
            ))?;
            let Reply::Regions(ROUTE, _, layout) = receive(&rt) else {
                panic!("missing layout reply")
            };
            layout.map_err(anyhow::Error::msg)
        };
    let hosts = ["laptop", "devbox"];
    let initial = draw(&hosts, None, None)?;
    assert_eq!(initial.selected.as_deref(), Some("laptop/review"));
    for key in ['x', 'c'] {
        assert!(draw(&hosts, Some(&initial), Some(key)).is_err());
    }
    let moved = draw(&hosts, Some(&initial), Some('j'))?;
    assert_eq!(moved.selected.as_deref(), Some("devbox/review"));
    assert_eq!(moved.regions[1].thread, Some(2));
    assert_eq!(moved.drawings[0].text, "devbox");
    let reordered = draw(&["devbox", "laptop"], Some(&moved), None)?;
    assert_eq!(reordered.selected, moved.selected);
    assert_eq!(reordered.regions[0].thread, Some(1));
    assert_eq!(reordered.drawings[0].row, 1);
    let removed = draw(&["laptop"], Some(&reordered), None)?;
    assert!(removed.selected.is_none() && removed.drawings.is_empty());
    assert!(draw(&["laptop", "laptop"], None, None).is_err());
    assert!(draw(&["malformed/host"], None, None).is_err());
    Ok(())
}

#[test]
fn region_mapping_and_draw_share_the_bounded_query_and_mask_it_in_errors() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/filter.lua"),
        r#"
        orb.command("Filter", function()
          local b = orb.buf.get_or_create("filter", {editable=false})
          orb.keymap.set("j", function(ctx)
            assert(ctx.query == "search" and ctx.selected == "one")
            ctx.query = "mutation"
            return "two"
          end, {buffer=b})
          orb.keymap.set("x", function(ctx) error(ctx.query) end, {buffer=b})
          orb.view.open(b, {threads=true, filter=true, regions=function(c, threads, query)
            assert(type(query) == "string" and #threads == 0)
            if query == "draw secret" then error(query) end
            c:region("one",1,1,1,1)
            c:region("two",2,1,1,1)
            c:text(1,1,query)
          end})
        end)
        "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Filter".into()))?;
    let Reply::BufferOpen(ROUTE, id, spec) = receive(&rt) else {
        panic!("missing filterable view")
    };
    assert!(spec.filter && spec.threads && spec.regions);
    let draw = |query: &str, movement: Option<(char, &regions::Layout)>| -> Result<_> {
        rt.submit(Job::Regions(
            ROUTE,
            id,
            regions::Input {
                dashboard: None,
                width: 600,
                height: 3,
                initial: movement.is_none(),
                selected: movement.and_then(|(_, layout)| layout.selected.clone()),
                movement: movement.map(|(key, layout)| (key, layout.regions.clone())),
                threads: Vec::new(),
                query: Some(query.into()),
            },
        ))?;
        let Reply::Regions(ROUTE, _, layout) = receive(&rt) else {
            panic!("missing layout reply")
        };
        layout.map_err(anyhow::Error::msg)
    };
    let initial = draw("search", None)?;
    let moved = draw("search", Some(('j', &initial)))?;
    assert_eq!(moved.selected.as_deref(), Some("two"));
    assert_eq!(moved.drawings[0].text, "search");
    let long = draw(&"\ré".repeat(513), None)?;
    assert_eq!(long.drawings[0].text, "é".repeat(512));
    for (query, key) in [
        ("draw secret", None),
        ("move secret", Some(('x', &initial))),
    ] {
        let error = draw(query, key).unwrap_err().to_string();
        assert!(!error.contains(query), "{error}");
        assert!(!rt.callback_errors().join("\n").contains(query));
    }
    Ok(())
}

#[test]
fn region_callbacks_expire_reject_bad_moves_and_recover_with_diagnostics() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/board.lua"),
        r#"
        orb.command("Board", function()
          local b = orb.buf.get_or_create("board", {editable=false})
          local previous, draws = nil, 0
          local function map(key, f) orb.keymap.set(key, f, {buffer=b}) end
          map("a", function(ctx) ctx.regions[1].id = "fake" return "fake" end)
          map("b", function() return 7 end)
          map("c", function() orb.thread.compose() end)
          map("d", function() orb.buf.get_or_create("late") end)
          map("e", function() previous:region("late",3,1,1,1) end)
          map("f", function() while true do end end)
          map("g", function() assert(draws == 1) return "one" end)
          orb.view.open(b, {regions=function(c)
            draws = draws + 1
            previous = c
            c:region("one",1,1,1,1)
            if c.width == 1 then c:region("bad",1,1,1,1) end
          end})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Board".into()))?;
    let Reply::BufferOpen(ROUTE, id, _) = receive(&rt) else {
        panic!("missing board")
    };
    let submit = |route, width, movement: Option<(char, Vec<regions::Item>)>| {
        rt.submit(Job::Regions(
            route,
            id,
            regions::Input {
                dashboard: None,
                width,
                height: 3,
                initial: movement.is_none(),
                selected: None,
                movement,
                threads: Vec::new(),
                query: None,
            },
        ))
    };
    submit(Route { pane: 8, ..ROUTE }, 40, None)?;
    assert!(matches!(receive(&rt), Reply::Regions(_, _, Err(_))));
    submit(ROUTE, 40, None)?;
    let Reply::Regions(ROUTE, _, Ok(layout)) = receive(&rt) else {
        panic!("missing layout")
    };
    rt.submit(Job::BufferKey(
        ROUTE,
        id,
        BufferKey {
            key: 'g',
            revision: 1,
            row: 1,
            column: 1,
            line: String::new(),
        },
    ))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(ROUTE), _)));
    for key in ['a', 'b', 'c', 'd', 'e', 'f'] {
        submit(ROUTE, 40, Some((key, layout.regions.clone())))?;
        assert!(
            matches!(receive(&rt), Reply::Regions(ROUTE, _, Err(_))),
            "{key}"
        );
    }
    submit(ROUTE, 40, Some(('g', layout.regions)))?;
    assert!(matches!(receive(&rt), Reply::Regions(ROUTE, _, Ok(_))));
    submit(ROUTE, 1, None)?;
    assert!(matches!(receive(&rt), Reply::Regions(ROUTE, _, Err(_))));
    let errors = rt.callback_errors().join("\n");
    for text in [
        "board.lua · region key a",
        "unknown region ID",
        "expected a string",
        "only commands",
        "exceeded",
        "board.lua · regions",
        "overlap",
    ] {
        assert!(errors.contains(text), "{text}: {errors}");
    }
    rt.submit(Job::Close(id))?;
    submit(ROUTE, 40, None)?;
    assert!(matches!(receive(&rt), Reply::Regions(_, _, Err(error)) if error.contains("closed")));
    rt.submit(Job::Reload)?;
    let generation = registry(&rt).generation;
    submit(ROUTE, 40, None)?;
    submit(
        Route {
            generation,
            ..ROUTE
        },
        40,
        None,
    )?;
    assert!(matches!(receive(&rt), Reply::Regions(r, _, Err(_)) if r.generation == generation));
    Ok(())
}

#[test]
fn buffer_mapping_is_bound_to_the_opening_pane_and_runtime() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"
        orb.command("Open", function()
          local b = orb.buf.get_or_create("notes", {text="seed"})
          orb.keymap.set("t", function(c)
            assert(c.row == 3 and c.column == 2 and c.line == "éx")
            assert(c.key == nil and c.revision == nil and c.draft == nil)
            return "✓ " .. c.line
          end, {buffer=b, desc="Toggle"})
          orb.keymap.set("z", function() return 7 end, {buffer=b})
          orb.keymap.set("a", function() orb.thread.compose() end, {buffer=b})
          orb.view.open(b)
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    let info = registry(&rt);
    assert!(info.keys.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Open".into()))?;
    let Reply::BufferOpen(ROUTE, id, spec) = receive(&rt) else {
        panic!("missing buffer")
    };
    assert_eq!(spec.text, "seed");
    assert_eq!(spec.mappings[&'t'], "Toggle");
    // The client can reject a replacement, for example at the document
    // limit. Closing that request must leave the visible mapping intact.
    rt.submit(Job::Invoke(ROUTE, "Open".into()))?;
    let Reply::BufferOpen(ROUTE, rejected, _) = receive(&rt) else {
        panic!("missing replacement")
    };
    rt.submit(Job::Close(rejected))?;
    let press = |route, key| {
        rt.submit(Job::BufferKey(
            route,
            id,
            BufferKey {
                key,
                row: 3,
                column: 2,
                line: "éx".into(),
                revision: 42,
            },
        ))
    };
    press(ROUTE, 't')?;
    assert!(matches!(receive(&rt), Reply::BufferEdit(ROUTE, _, 42, Some(line)) if line == "✓ éx"));
    for key in ['z', 'a', 'k'] {
        press(ROUTE, key)?;
        assert!(matches!(receive(&rt), Reply::Error(..)));
    }
    press(Route { pane: 8, ..ROUTE }, 't')?;
    assert!(matches!(receive(&rt), Reply::Error(..)));
    rt.submit(Job::Reload)?;
    let generation = registry(&rt).generation;
    press(ROUTE, 't')?;
    press(
        Route {
            generation,
            ..ROUTE
        },
        't',
    )?;
    assert!(matches!(receive(&rt), Reply::Error(Some(route), _) if route.generation == generation));
    Ok(())
}

#[test]
fn callback_health_reports_scripts_modules_api_calls_and_invalid_returns() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::create_dir_all(roots.config.join("lua"))?;
    fs::write(
        roots.config.join("lua/helper.lua"),
        "return function()\n  error('helper failed')\nend",
    )?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"orb.command("Module", function() require("helper")() end)
orb.keymap.set("<prefix>K", function() error("key failed") end)
orb.on("ThreadEnter", function(row)
    orb.thread.compose()
end)
orb.ui.statusline(function() return false end)
orb.command("Panel", function()
    orb.ui.threads({title="Panel", filter=function(row) error("filter failed") end})
end)
orb.command("Native", string.upper)"#,
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let info = registry(&rt);
    assert!(info.diagnostics.is_empty(), "{:?}", info.diagnostics);
    let row = Summary {
        thread_name: "unrelated thread name".into(),
        ..Default::default()
    };
    for job in [
        Job::Invoke(ROUTE, "Module".into()),
        Job::Invoke(ROUTE, "Native".into()),
        Job::Key(ROUTE, "<prefix>K".into()),
        Job::Event(Event::ThreadEnter(row.clone())),
    ] {
        rt.submit(job)?;
        assert!(matches!(receive(&rt), Reply::Error(..)));
    }
    rt.submit(Job::Invoke(ROUTE, "Panel".into()))?;
    let Reply::Open(_, id, ..) = receive(&rt) else {
        panic!("expected panel")
    };
    rt.submit(Job::Filter(ROUTE, id, vec![row]))?;
    assert!(matches!(receive(&rt), Reply::Error(..)));
    rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), 50))?;
    assert!(matches!(receive(&rt), Reply::Statusline(_, Err(_))));
    let report = rt.callback_errors().join("\n");
    for entry in [
        "check.lua · :Module\n  lua/helper.lua:2\n  helper failed",
        "check.lua · :Native\n  plugin/check.lua:10 (registration)",
        "check.lua · <prefix>K\n  plugin/check.lua:2\n  key failed",
        "check.lua · ThreadEnter\n  plugin/check.lua:4\n",
        "commands and keys",
        "check.lua · filter\n  plugin/check.lua:8\n  filter failed",
        "check.lua · statusline\n  plugin/check.lua:6 (definition)\n  expected a string",
    ] {
        assert!(report.contains(entry), "{report}");
    }
    for excluded in [
        "stack traceback",
        "unrelated thread name",
        roots.config.to_str().unwrap(),
    ] {
        assert!(!report.contains(excluded), "{report}");
    }
    Ok(())
}

#[test]
fn callback_health_is_client_local_and_follows_retained_registrations() -> Result<()> {
    let (_home, roots) = fixture()?;
    let picker = roots.config.join("plugin/pick.lua");
    fs::write(
        &picker,
        r#"orb.command("Pick", function()
        orb.ui.thread_picker({title="Pick", items=function(_, query)
            error("bad query " .. query .. "\27\nhidden detail")
        end})
    end)"#,
    )?;
    let status = roots.config.join("plugin/counts.lua");
    fs::write(
        &status,
        "orb.ui.statusline(function() error('bad counts') end)",
    )?;
    let rt = Runtime::start(roots.clone(), false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Invoke(ROUTE, "Pick".into()))?;
    let Reply::PickerOpen(_, id, ..) = receive(&rt) else {
        panic!("expected picker")
    };
    for query in ["a", "secret phrase"] {
        rt.submit(Job::Pick(ROUTE, id, vec![], query.into()))?;
        assert!(matches!(receive(&rt), Reply::Error(_, msg) if msg.ends_with("bad query <query>")));
    }
    rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), 50))?;
    assert!(matches!(receive(&rt), Reply::Statusline(_, Err(_))));
    let other = Runtime::start(roots, false);
    assert!(registry(&other).diagnostics.is_empty());
    assert!(other.callback_errors().is_empty());

    fs::write(&picker, "syntax error!")?;
    fs::write(&status, "orb.ui.statusline(function() return 'ok' end)")?;
    rt.submit(Job::Reload)?;
    let info = registry(&rt);
    assert!(!info.diagnostics.is_empty() && info.commands.contains_key("Pick"));
    let report = rt.callback_errors().join("\n");
    assert!(report.contains("bad query <query>"), "{report}");
    for excluded in ["secret phrase", "\x1b", "hidden detail", "bad counts"] {
        assert!(!report.contains(excluded), "{report}");
    }
    fs::remove_file(picker)?;
    rt.submit(Job::Reload)?;
    assert!(registry(&rt).diagnostics.is_empty());
    assert!(rt.callback_errors().is_empty());
    Ok(())
}

#[test]
fn callback_health_bounds_history_and_counts_repeated_renderer_failures() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/bad.lua"),
        r#"
        for i = 1, 33 do
            orb.command("Bad" .. i, function() error(string.rep("x", 2048)) end)
        end
        orb.ui.statusline(function(_, width) error("bad width " .. width) end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    for i in 1..=33 {
        rt.submit(Job::Invoke(ROUTE, format!("Bad{i}")))?;
        assert!(matches!(receive(&rt), Reply::Error(..)));
    }
    for width in 50..55 {
        rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), width))?;
        assert!(matches!(receive(&rt), Reply::Statusline(_, Err(_))));
    }
    let report = rt.callback_errors();
    assert_eq!(report[1], "bad.lua · statusline (×5)");
    assert_eq!(report[3].trim(), "bad width 54");
    assert_eq!(
        report.iter().filter(|s| s.starts_with("bad.lua ·")).count(),
        32
    );
    assert!(report.iter().any(|s| s == "bad.lua · :Bad3"));
    assert!(!report.iter().any(|s| s == "bad.lua · :Bad2"));
    assert!(report.iter().all(|s| s.trim().chars().count() <= MAX_TEXT));
    Ok(())
}

#[test]
fn failed_reload_cannot_retain_an_instance_with_preview_access() -> Result<()> {
    let (_home, roots) = fixture()?;
    let script = roots.config.join("plugin/review.lua");
    let source = r#"
        local remembered
        orb.command("Review", function()
          orb.ui.thread_picker({title="Review",items=function(rows)
            remembered = rows[1].last_user_message or "metadata"
            return {{index=1, label=remembered}}
          end})
        end)
        orb.command("Echo", function() error(remembered) end)
    "#;
    fs::write(&script, source)?;
    let rt = Runtime::start(roots, false);
    let info = registry(&rt);
    let grant = &info.previews["review.lua"];
    rt.submit(Job::Invoke(ROUTE, "Review".into()))?;
    let Reply::PickerOpen(_, id, ..) = receive(&rt) else {
        panic!("missing picker");
    };
    // Supply the same row both times to check permission at the Lua boundary.
    let row = Summary {
        execution_host: "laptop".into(),
        thread_id: "one".into(),
        online: true,
        last_user_message: Some("sensitive text".into()),
        ..Default::default()
    };
    for label in ["metadata", "sensitive text"] {
        rt.submit(Job::Pick(ROUTE, id, vec![row.clone()], String::new()))?;
        assert!(matches!(receive(&rt), Reply::PickerRows(_,_, rows) if rows[0].label == label));
        if label == "metadata" {
            assert!(grant.grant());
        }
    }
    rt.submit(Job::Invoke(ROUTE, "Echo".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(_, msg) if !msg.contains("sensitive text")));
    assert!(!rt.callback_errors().join("\n").contains("sensitive text"));

    fs::write(&script, "invalid syntax!")?;
    rt.submit(Job::Reload)?;
    let broken = registry(&rt);
    assert!(grant.retired() && !grant.grant());
    assert!(!broken.commands.contains_key("Review"));
    assert!(!broken.previews.contains_key("review.lua"));
    fs::write(script, source)?;
    rt.submit(Job::Reload)?;
    let fresh = registry(&rt);
    assert!(!fresh.previews["review.lua"].granted());
    Ok(())
}

#[test]
fn personal_reload() -> Result<()> {
    let (_home, roots) = fixture()?;
    let script = roots.config.join("plugin/waiting.lua");
    fs::write(&script, WAITING)?;
    let rt = Runtime::start(roots.clone(), false);
    assert_eq!(registry(&rt).commands.len(), 1);
    rt.submit(Job::Reload)?;
    let refreshed = registry(&rt);
    assert_eq!(refreshed.commands.len(), 1);
    assert!(refreshed.commands.contains_key("Waiting"));

    fs::write(&script, "not a valid script!")?;
    rt.submit(Job::Reload)?;
    let broken = registry(&rt);
    assert!(broken.diagnostics.iter().any(|d| d.contains("waiting.lua")));
    let route = Route {
        generation: broken.generation,
        ..ROUTE
    };
    rt.submit(Job::Invoke(route, "Waiting".into()))?;
    let Reply::Open(r, id, title, _) = receive(&rt) else {
        panic!("working registration was lost")
    };
    assert_eq!(r, route);
    assert_eq!(title, "Waiting for you");
    let row = Summary {
        execution_host: "remote".into(),
        thread_id: "one".into(),
        status: "waiting_for_you".into(),
        ..Default::default()
    };
    rt.submit(Job::Filter(
        route,
        id,
        vec![row.clone(), row, Summary::default()],
    ))?;
    assert!(
        matches!(receive(&rt), Reply::Filtered(r, i, rows) if r == route && i == id && rows == ["remote/one"])
    );

    fs::write(roots.config.join("init.lua"), "error('bad config')")?;
    fs::remove_file(script)?;
    rt.submit(Job::Reload)?;
    assert!(registry(&rt).commands.contains_key("Waiting"));
    fs::remove_file(roots.config.join("init.lua"))?;
    rt.submit(Job::Reload)?;
    assert!(registry(&rt).commands.is_empty());
    Ok(())
}

#[test]
fn command_conflicts_name_both_owners_and_keep_the_winning_mapping() -> Result<()> {
    let (_home, roots) = fixture()?;
    for (name, command) in [("alpha", "First"), ("beta", "Second")] {
        fs::write(
            roots.config.join(format!("plugin/{name}.lua")),
            format!(
                r#"
            orb.command("Same", function() end)
            orb.command("{command}", function() end)
            orb.keymap.set("<prefix>W", "<cmd>{command}<cr>")
        "#
            ),
        )?;
    }
    fs::write(
        roots.config.join("plugin/third.lua"),
        r#"
        orb.command("Commands", function() end)
        orb.command("help", function() end)
        orb.command("CommandsExtra", function() end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    let info = registry(&rt);
    for name in ["Same", "<prefix>W"] {
        assert!(
            info.diagnostics
                .iter()
                .any(|d| d.contains(name) && d.contains("alpha.lua") && d.contains("beta.lua")),
            "{info:?}"
        );
    }
    for reserved in ["Commands", "help"] {
        assert!(
            info.diagnostics
                .iter()
                .any(|d| d.contains(reserved) && d.contains("built-in") && d.contains("third.lua")),
            "{info:?}"
        );
        assert!(!info.commands.contains_key(reserved));
    }
    assert!(info.commands.contains_key("CommandsExtra"));
    assert_eq!(info.commands["Same"].owner, "alpha.lua");
    assert_eq!(info.keys["<prefix>W"].owner, "alpha.lua");
    assert_eq!(info.keys["<prefix>W"].target.as_deref(), Some("First"));
    Ok(())
}

#[test]
fn statusline_accepts_registration_only_at_load_time() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/counts.lua"),
        r#"
        local function render() return "counts" end
        orb.ui.statusline(render)
        orb.command("Late", function() orb.ui.statusline(render) end)
        "#,
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let info = registry(&rt);
    assert!(info.diagnostics.is_empty(), "{:?}", info.diagnostics);
    rt.submit(Job::Invoke(ROUTE, "Late".into()))?;
    assert!(
        matches!(receive(&rt), Reply::Error(Some(ROUTE), msg) if msg.contains("registrations are closed"))
    );
    fs::write(
        roots.config.join("plugin/over.lua"),
        r#"
        orb.ui.statusline(function() return "" end)
        for i = 1, 256 do orb.on("DashboardEnter", function() end) end
        "#,
    )?;
    rt.submit(Job::Reload)?;
    assert!(
        registry(&rt)
            .diagnostics
            .iter()
            .any(|d| d.contains("over.lua") && d.contains("too many plugin registrations"))
    );
    Ok(())
}

#[test]
fn statusline_uses_only_online_counts_and_echoes_each_route() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/counts.lua"),
        r#"
        orb.ui.statusline(function(c, width)
          local n = 0
          for k,v in pairs(c) do n = n + 1 end
          assert(n == 8)
          local result = table.concat({width, c.parked, c.working, c.waiting_for_you,
            c.turn_finished, c.failed, c.interrupted, c.ready_for_review, c.done}, "/")
          c.working = 100
          return result
        end)
        "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert_eq!(registry(&rt).statusline.as_deref(), Some("counts.lua"));
    let rows = [
        "parked",
        "working",
        "waiting_for_you",
        "turn_finished",
        "failed",
        "interrupted",
        "ready_for_review",
        "done",
    ]
    .iter()
    .enumerate()
    .flat_map(|(i, status)| {
        (0..=i + 1).map(move |j| Summary {
            status: status.to_string(),
            online: j > 0,
            ..Default::default()
        })
    })
    .collect::<Vec<_>>();
    let counts = StatusCounts::from_rows(&rows);
    let other = Route {
        pane: 7,
        revision: 15,
        ..ROUTE
    };
    for (route, input, width, expected) in [
        (ROUTE, counts, 16, "16/1/2/3/4/5/6/7/8"),
        (
            other,
            StatusCounts::from_rows(&[]),
            97,
            "97/0/0/0/0/0/0/0/0",
        ),
        (ROUTE, counts, 43, "43/1/2/3/4/5/6/7/8"),
    ] {
        rt.submit(Job::Statusline(route, input, width))?;
        let reply = receive(&rt);
        assert!(
            matches!(&reply, Reply::Statusline(r, Ok(s)) if *r == route && s == expected),
            "{reply:?}"
        );
    }
    Ok(())
}

#[test]
fn statusline_limits_output_and_recovers_after_errors() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/bad.lua"),
        r#"
        orb.ui.statusline(function(_, width)
          if width == 1 then return 42 end
          if width == 2 then return string.rep("a", 65537) end
          if width == 3 then return string.char(255) end
          if width == 4 then orb.thread.compose() end
          if width == 5 then while true do end end
          return "\27\n" .. string.rep("界", 513)
        end)
        "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    for (width, expected) in [
        (1, "expected a string"),
        (2, "string too large"),
        (3, "utf-8"),
        (4, "commands and keys"),
        (5, "100 ms"),
    ] {
        rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), width))?;
        let reply = receive(&rt);
        assert!(
            matches!(&reply, Reply::Statusline(ROUTE, Err(msg))
            if msg.contains("bad.lua") && msg.contains("statusline") && msg.to_lowercase().contains(expected)),
            "{reply:?}"
        );
    }
    rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), 1024))?;
    assert!(matches!(receive(&rt), Reply::Statusline(ROUTE, Ok(s)) if s == "界".repeat(MAX_TEXT)));
    Ok(())
}

#[test]
fn statusline_waits_for_activation_keeps_first_owner_and_drops_stale_jobs() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        r#"require("plug").setup({{dir="alpha",cmd="Alpha"},{dir="beta",cmd="Beta"}})"#,
    )?;
    for command in ["Alpha", "Beta"] {
        let path = roots.config.join(command.to_lowercase());
        fs::create_dir_all(path.join("plugin"))?;
        fs::write(
            path.join("plugin/init.lua"),
            format!(
                r#"
            orb.command("{command}", function() end)
            orb.ui.statusline(function() return "{command}" end)
        "#
            ),
        )?;
        trust::record(&roots, &[Identity::Local(path)])?;
    }
    let rt = Runtime::start(roots.clone(), false);
    assert!(registry(&rt).statusline.is_none());
    for command in ["Beta", "Alpha"] {
        rt.submit(Job::Invoke(ROUTE, command.into()))?;
        let info = registry(&rt);
        assert_eq!(info.statusline.as_deref(), Some("beta"));
        if command == "Alpha" {
            assert!(
                info.diagnostics
                    .iter()
                    .any(|d| d.contains("statusline") && d.contains("alpha") && d.contains("beta"))
            );
        }
        assert!(matches!(receive(&rt), Reply::Handled(ROUTE)));
    }
    rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), 20))?;
    assert!(matches!(receive(&rt), Reply::Statusline(ROUTE, Ok(s)) if s == "Beta"));
    fs::write(
        roots.config.join("init.lua"),
        r#"require("plug").setup({{dir="alpha",cmd="Alpha"}})"#,
    )?;
    rt.submit(Job::Reload)?;
    let next = registry(&rt);
    assert_eq!(next.statusline.as_deref(), Some("alpha"));
    let route = Route {
        generation: next.generation,
        ..ROUTE
    };
    rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), 20))?;
    rt.submit(Job::Statusline(route, StatusCounts::default(), 20))?;
    assert!(matches!(receive(&rt), Reply::Statusline(r, Ok(s)) if r == route && s == "Alpha"));
    Ok(())
}

#[test]
fn team_preview_requires_two_valid_roles_and_a_successful_user_callback() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/team.lua"),
        r#"
        local function plan()
          return {developer={work="Fix"}, reviewer={work="Check"}}
        end
        orb.on("DashboardEnter", function() orb.team.preview(plan()) end)
        orb.command("Abort", function() orb.team.preview(plan()) error("cancelled") end)
        local function invalid(name, edit)
          orb.command(name, function()
            local p = plan()
            edit(p)
            orb.team.preview(p)
          end)
        end
        invalid("Missing", function(p) p.reviewer = nil end)
        invalid("Empty", function(p) p.developer.work = " " end)
        invalid("Number", function(p) p.reviewer.work = 1 end)
        invalid("Long", function(p) p.reviewer.work = string.rep("x", 513) end)
        invalid("Control", function(p) p.developer.work = "a\nb" end)
        invalid("Host", function(p) p.developer.host = "host/thread" end)
        invalid("Provider", function(p) p.reviewer.provider = "unknown" end)
        invalid("Launch", function(p) p.developer.send = true end)
        invalid("Session", function(p) p.session = "elsewhere" end)
        "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Event(Event::DashboardEnter))?;
    assert!(matches!(receive(&rt), Reply::Error(None, msg) if msg.contains("commands and keys")));
    for (name, expected) in [
        ("Missing", "reviewer"),
        ("Empty", "developer.work"),
        ("Number", "reviewer.work"),
        ("Long", "reviewer.work"),
        ("Control", "developer.work"),
        ("Host", "developer.host"),
        ("Provider", "reviewer.provider"),
        ("Launch", "unknown field send"),
        ("Session", "unknown field session"),
        ("Abort", "cancelled"),
    ] {
        rt.submit(Job::Invoke(ROUTE, name.into()))?;
        let reply = receive(&rt);
        assert!(
            matches!(&reply, Reply::Error(Some(ROUTE), msg) if msg.contains(expected)),
            "{name}: {reply:?}"
        );
    }
    Ok(())
}

#[test]
fn compose_requires_user_input_and_rejects_options_or_failed_callbacks() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/new.lua"),
        r#"
        orb.on("DashboardEnter", function() orb.thread.compose() end)
        orb.command("Prefill", function() orb.thread.compose({text="run", send=true}) end)
        orb.command("Abort", function() orb.thread.compose() error("cancelled") end)
        orb.keymap.set("<prefix>N", function() orb.thread.compose() end)
        orb.command("ThreadNew", function() end)
        orb.command("ThreadNewCustom", function() end)
        "#,
    )?;
    let rt = Runtime::start(roots, false);
    let info = registry(&rt);
    assert!(info.commands.contains_key("ThreadNewCustom"));
    assert!(!info.commands.contains_key("ThreadNew"));
    rt.submit(Job::Event(Event::DashboardEnter))?;
    assert!(matches!(receive(&rt), Reply::Error(None, msg) if msg.contains("commands and keys")));
    for (name, expected) in [("Prefill", "no arguments"), ("Abort", "cancelled")] {
        rt.submit(Job::Invoke(ROUTE, name.into()))?;
        let reply = receive(&rt);
        assert!(
            matches!(&reply, Reply::Error(Some(ROUTE), msg) if msg.contains(expected)),
            "{reply:?}"
        );
    }
    rt.submit(Job::Invoke(ROUTE, "ThreadNewCustom".into()))?;
    assert!(matches!(receive(&rt), Reply::Handled(ROUTE)));
    rt.submit(Job::Key(ROUTE, "<prefix>N".into()))?;
    assert!(matches!(
        receive(&rt),
        Reply::Navigate(ROUTE, Navigation::Compose)
    ));
    Ok(())
}

#[test]
fn next_thread_preserves_status_and_route_for_commands_and_keys() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"
        local statuses = { "parked", "working", "waiting_for_you", "turn_finished",
                           "failed", "interrupted", "ready_for_review", "done" }
        local i = 0
        orb.command("Cycle", function()
          i = i + 1
          orb.thread.next({status=statuses[i]})
        end)
        orb.keymap.set("<prefix>R", function()
          orb.thread.next({status="ready_for_review"})
        end)
        "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    for expected in [
        Status::Parked,
        Status::Working,
        Status::WaitingForYou,
        Status::TurnFinished,
        Status::Failed,
        Status::Interrupted,
        Status::ReadyForReview,
        Status::Done,
    ] {
        rt.submit(Job::Invoke(ROUTE, "Cycle".into()))?;
        let reply = receive(&rt);
        assert!(
            matches!(&reply, Reply::Navigate(ROUTE, Navigation::NextThread(s)) if *s == expected),
            "{reply:?}"
        );
    }
    rt.submit(Job::Reload)?;
    let current = Route {
        generation: registry(&rt).generation,
        ..ROUTE
    };
    rt.submit(Job::Invoke(ROUTE, "Cycle".into()))?;
    rt.submit(Job::Key(current, "<prefix>R".into()))?;
    assert!(
        matches!(receive(&rt), Reply::Navigate(route, Navigation::NextThread(Status::ReadyForReview)) if route == current)
    );
    Ok(())
}

#[test]
fn next_thread_rejects_bad_statuses_and_discards_failed_callbacks() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"
        local function jump(status) orb.thread.next({status=status}) end
        orb.command("Missing", function() jump(nil) end)
        orb.command("Number", function() jump(1) end)
        orb.command("Table", function() jump({working=true}) end)
        orb.command("Unknown", function() jump("ready") end)
        orb.command("Case", function() jump("Done") end)
        orb.command("Aborted", function() jump("done") error("cancelled") end)
        "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    for name in ["Missing", "Number", "Table", "Unknown", "Case", "Aborted"] {
        rt.submit(Job::Invoke(ROUTE, name.into()))?;
        let expected = if name == "Aborted" {
            "cancelled"
        } else {
            "status"
        };
        let reply = receive(&rt);
        assert!(
            matches!(&reply, Reply::Error(Some(ROUTE), msg) if msg.contains(expected)),
            "{name}: {reply:?}"
        );
    }
    Ok(())
}

#[test]
fn next_thread_is_unavailable_to_background_callbacks() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"
        local function jump() orb.thread.next({status="working"}) end
        orb.on("DashboardEnter", jump)
        orb.command("List", function() orb.ui.threads({title="List", filter=jump}) end)
        orb.command("Pick", function() orb.ui.thread_picker({title="Pick", items=jump}) end)
        "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).diagnostics.is_empty());
    rt.submit(Job::Event(Event::DashboardEnter))?;
    assert!(matches!(receive(&rt), Reply::Error(None, msg) if msg.contains("commands and keys")));
    rt.submit(Job::Invoke(ROUTE, "List".into()))?;
    let Reply::Open(_, id, ..) = receive(&rt) else {
        panic!("missing panel")
    };
    rt.submit(Job::Filter(ROUTE, id, vec![Summary::default()]))?;
    assert!(
        matches!(receive(&rt), Reply::Error(Some(ROUTE), msg) if msg.contains("commands and keys"))
    );
    rt.submit(Job::Invoke(ROUTE, "Pick".into()))?;
    let Reply::PickerOpen(_, id, ..) = receive(&rt) else {
        panic!("missing picker")
    };
    rt.submit(Job::Pick(ROUTE, id, vec![], String::new()))?;
    assert!(
        matches!(receive(&rt), Reply::Error(Some(ROUTE), msg) if msg.contains("commands and keys"))
    );
    Ok(())
}

#[test]
fn restricted_and_bounded() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::create_dir_all(roots.config.join("lua/dupe"))?;
    fs::write(roots.config.join("lua/dupe.lua"), "return 1")?;
    fs::write(roots.config.join("lua/dupe/init.lua"), "return 2")?;
    let outside = roots.state.with_file_name("outside.lua");
    fs::write(&outside, "return 3")?;
    std::os::unix::fs::symlink(&outside, roots.config.join("lua/escape.lua"))?;
    for (name, body) in [
        (
            "system",
            r#"assert(orb.api_version == 1 and not (os or io or debug or dofile or loadfile or loadstring or package))
                     orb.command("Safe", function() end)"#,
        ),
        ("ambiguous", "require('dupe')"),
        ("paths", "require('../outside')"),
        ("symlink", "require('escape')"),
        ("loop", "while true do end"),
        (
            "large",
            "local huge = string.rep('xxxxxxxxxxxxxxxxxxxx', 1000000)",
        ),
        ("waiting", WAITING),
    ] {
        fs::write(roots.config.join(format!("plugin/{name}.lua")), body)?;
    }
    fs::write(roots.config.join("plugin/bytecode.lua"), b"\x1bLua")?;
    let rt = Runtime::start(roots.clone(), false);
    let info = registry(&rt);
    for failure in ["bytecode", "paths", "symlink", "ambiguous", "loop", "large"] {
        assert!(
            info.diagnostics
                .iter()
                .any(|d| d.contains(&format!("{failure}.lua"))),
            "{info:?}"
        );
    }
    assert!(info.commands.contains_key("Safe") && info.commands.contains_key("Waiting"));
    rt.submit(Job::Invoke(ROUTE, "Waiting".into()))?;
    assert!(matches!(receive(&rt), Reply::Open(..)));

    fs::write(
        roots.config.join("init.lua"),
        "error('should never execute')",
    )?;
    let clean = Runtime::start(roots, true);
    for _ in 0..2 {
        let info = registry(&clean);
        assert!(
            info.commands.is_empty() && info.diagnostics.is_empty(),
            "{info:?}"
        );
        clean.submit(Job::Reload)?;
    }
    Ok(())
}

#[test]
fn inspection_keeps_deferred_plugins_idle_and_follows_the_configured_command() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("board");
    fs::create_dir_all(dir.join("plugin"))?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
        require("plug").setup({{dir="board", cmd="Show",
            keys={{"<prefix>W", "<cmd>Show<cr>"}} }})
    "#,
    )?;
    fs::write(
        dir.join("plugin/a.lua"),
        r#"orb.command("Show", function() end)
orb.keymap.set("<prefix>W", function() error("shadowed") end)
orb.on("ThreadStatusChanged", function() end)
"#,
    )?;
    trust::record(&roots, &[Identity::Local(dir)])?;
    let rt = Runtime::start(roots, false);
    assert_eq!(registry(&rt).deferred, ["board"]);
    let inspect = || -> Result<inspect::Snapshot> {
        let (tx, rx) = mpsc::channel();
        rt.submit(Job::Inspect(ROUTE, None, tx))?;
        Ok(rx.recv_timeout(Duration::from_secs(3))?)
    };
    let before = inspect()?;
    assert!(before.keys["<prefix>W"].location.is_none());
    assert!(
        before
            .handlers
            .iter()
            .any(|e| e.label.contains(":Show · board · deferred"))
    );
    rt.submit(Job::Key(ROUTE, "<prefix>W".into()))?;
    assert!(registry(&rt).loaded.contains_key("board"));
    assert!(matches!(receive(&rt), Reply::Handled(_)));
    let snapshot = inspect()?;
    let location = snapshot.keys["<prefix>W"].location.as_ref().unwrap();
    assert_eq!(location.label, "plugin/a.lua:1");
    assert!(snapshot.handlers.iter().any(|e| {
        e.label.contains("ThreadStatusChanged · board")
            && e.location
                .as_ref()
                .is_some_and(|l| l.label == "plugin/a.lua:3")
    }));
    Ok(())
}

#[test]
fn lazy_command_key_and_event_replay_once() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("waiting.orbmux");
    fs::create_dir_all(dir.join("plugin"))?;
    fs::create_dir_all(dir.join("lua/waiting"))?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
        require("plug").setup({{ dir="waiting.orbmux", cmd="Show",
            event="ThreadStatusChanged", opts={seed=12},
            keys={{"<prefix>W", "<cmd>Show<cr>"}} }})
    "#,
    )?;
    fs::write(
        dir.join("plugin/a.lua"),
        r#"
        local mod = require("waiting")
        orb.on("ThreadStatusChanged", function(row)
            assert(row.thread_id=="test" and row.draft==nil)
            mod.count=mod.count+1
        end)
        orb.command("Show", function()
            mod.count=mod.count+1
            orb.ui.threads({title=tostring(mod.count), filter=function() return true end})
        end)
    "#,
    )?;
    fs::write(
        dir.join("lua/waiting/init.lua"),
        r#"
        local mod = {}
        function mod.setup(opts) assert(mod.count==nil) mod.count=opts.seed end
        return mod
    "#,
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = registry(&rt);
    assert!(initial.commands.is_empty());
    assert_eq!(initial.pending, std::slice::from_ref(&dir));
    trust::record(&roots, &[Identity::Local(dir)])?;
    rt.submit(Job::Reload)?;
    let info = registry(&rt);
    assert!(info.loaded.is_empty());
    assert_eq!(info.deferred, ["waiting.orbmux"]);
    let route = Route {
        generation: info.generation,
        ..ROUTE
    };
    rt.submit(Job::Event(Event::ThreadStatusChanged(Summary {
        thread_id: "test".into(),
        ..Default::default()
    })))?;
    assert_eq!(registry(&rt).loaded.len(), 1);
    rt.submit(Job::Key(route, "<prefix>W".into()))?;
    assert!(matches!(receive(&rt), Reply::Open(_,_,title,_) if title=="14"));
    rt.submit(Job::Invoke(route, "Show".into()))?;
    assert!(matches!(receive(&rt), Reply::Open(_,_,title,_) if title=="15"));
    Ok(())
}

#[test]
fn delayed_activation_failure_does_not_disable_another_plugin() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("broken");
    fs::create_dir(&dir)?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
        require("plug").setup({{dir="broken",cmd="Promised"}})
    "#,
    )?;
    fs::write(roots.config.join("plugin/waiting.lua"), WAITING)?;
    trust::record(&roots, &[Identity::Local(dir)])?;
    let rt = Runtime::start(roots.clone(), false);
    assert!(registry(&rt).commands.contains_key("Promised"));
    rt.submit(Job::Invoke(ROUTE, "Promised".into()))?;
    let after = registry(&rt);
    assert!(!after.commands.contains_key("Promised"));
    assert!(after.commands.contains_key("Waiting"));
    assert!(
        store::recent(&roots)?
            .iter()
            .any(|entry| entry.contains("broken") && entry.contains("Promised"))
    );
    assert!(
        matches!(receive(&rt), Reply::Error(Some(_), message) if message.contains("broken") && message.contains("Promised"))
    );
    Ok(())
}

#[test]
fn validate_deferred_syntax_and_eager_registration() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("target");
    fs::create_dir_all(dir.join("plugin"))?;
    fs::create_dir_all(dir.join("lua/sub"))?;
    let config_file = roots.config.join("init.lua");
    fs::write(
        &config_file,
        r#"require("plug").setup({{dir="target",cmd="Show"}})"#,
    )?;
    let paths = BTreeMap::from([("target".into(), dir.clone())]);
    fs::write(dir.join("plugin/a.lua"), "error('late failure')")?;
    let graph = graph::resolve(&config::read(&roots)?);
    validate(&roots, &store::Lock::default(), &graph, &paths, true)?;
    let module = dir.join("lua/sub/c.lua");
    fs::write(&module, "syntax error")?;
    assert!(validate(&roots, &store::Lock::default(), &graph, &paths, true).is_err());
    fs::remove_file(module)?;
    fs::write(config_file, r#"require("plug").setup({{dir="target"}})"#)?;
    assert!(
        validate(
            &roots,
            &store::Lock::default(),
            &graph::resolve(&config::read(&roots)?),
            &paths,
            true
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn validation_and_lazy_load_recheck_the_approved_directory() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("local");
    fs::create_dir_all(dir.join("plugin"))?;
    fs::write(dir.join("plugin/waiting.lua"), WAITING)?;
    fs::write(
        roots.config.join("init.lua"),
        r#"require("plug").setup({{dir="local",cmd="Waiting"}})"#,
    )?;
    let graph = graph::resolve(&config::read(&roots)?);
    let paths = BTreeMap::from([("local".into(), dir.canonicalize()?)]);
    trust::record(&roots, &[Identity::Local(dir.canonicalize()?)])?;
    let rt = Runtime::start(roots.clone(), false);
    assert_eq!(registry(&rt).deferred, ["local"]);
    let moved = roots.config.join("moved");
    fs::rename(&dir, &moved)?;
    std::os::unix::fs::symlink(moved, dir)?;
    assert!(validate(&roots, &store::Lock::default(), &graph, &paths, true).is_err());
    rt.submit(Job::Invoke(ROUTE, "Waiting".into()))?;
    assert!(registry(&rt).commands.is_empty());
    assert!(matches!(receive(&rt), Reply::Error(Some(_), _)));
    Ok(())
}

#[test]
fn callback_timeout_leaves_the_worker_usable() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/loop.lua"),
        r#"
        orb.command("Stall", function()
            orb.ui.threads({title="Discard",filter=function()return true end})
            while true do end
        end)
        orb.command("SlowFilter", function()
            orb.ui.threads({title="Slow",filter=function() while true do end end})
        end)
    "#,
    )?;
    fs::write(roots.config.join("plugin/waiting.lua"), WAITING)?;
    let rt = Runtime::start(roots, false);
    assert_eq!(registry(&rt).commands.len(), 3);
    rt.submit(Job::Invoke(ROUTE, "Stall".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(_), _)));
    rt.submit(Job::Invoke(ROUTE, "SlowFilter".into()))?;
    let Reply::Open(_, id, ..) = receive(&rt) else {
        panic!("expected slow panel")
    };
    rt.submit(Job::Filter(ROUTE, id, vec![Summary::default()]))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(_), _)));
    rt.submit(Job::Invoke(ROUTE, "Waiting".into()))?;
    assert!(matches!(receive(&rt), Reply::Open(_,_,title,_) if title=="Waiting for you"));
    Ok(())
}

#[test]
fn optional_fields_are_nil_and_events_cannot_open_panels() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/check.lua"),
        r#"
        local dashboard, thread
        orb.on("DashboardEnter", function(row) dashboard = row == nil end)
        orb.on("ThreadEnter", function(row)
            thread = row.provider == nil and row.pending_request == nil and row.workspace_name == nil
            orb.ui.threads({title="Unexpected", filter=function() return true end})
        end)
        orb.keymap.set("<prefix>T", function()
            assert(dashboard and thread)
            orb.ui.threads({title="Okay", filter=function(row)
                return row.provider == nil and row.pending_request == nil and row.workspace_name == nil
            end})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).keys.contains_key("<prefix>T"));
    rt.submit(Job::Event(Event::DashboardEnter))?;
    rt.submit(Job::Event(Event::ThreadEnter(Summary::default())))?;
    assert!(matches!(receive(&rt), Reply::Error(None, _)));
    rt.submit(Job::Key(ROUTE, "<prefix>T".into()))?;
    let Reply::Open(_, id, title, _) = receive(&rt) else {
        panic!("optional fields should be nil")
    };
    assert_eq!(title, "Okay");
    rt.submit(Job::Filter(ROUTE, id, vec![Summary::default()]))?;
    assert!(matches!(receive(&rt), Reply::Filtered(_,_,rows) if rows.len()==1));
    Ok(())
}

#[test]
fn picker_preserves_plugin_order_and_resolves_against_the_visible_snapshot() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/pick.lua"),
        r#"
        orb.command("Pick", function()
            orb.ui.thread_picker({
                title="A\nB", prompt="?\t ", query="λ\r",
                items=function(threads, query)
                    if query == "empty" then
                        assert(#threads == 0)
                        return {}
                    end
                    assert(query == "λ" and #threads == 2)
                    assert(threads[1].workspace_name == "" and threads[1].provider == nil)
                    assert(threads[2].workspace_name == "Work" and threads[2].thread_id == "same")
                    threads[2].thread_id = "forged"
                    return {
                        { index=2, label="\t🪐Я\naé", highlights={6,2,2,1,4,3},
                          preview={threads[2].workspace_name, "\027line\r\n"} },
                        { index=1, label=string.rep("ü", 513), highlights={512,513} },
                    }
                end,
            })
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).commands.contains_key("Pick"));
    rt.submit(Job::Invoke(ROUTE, "Pick".into()))?;
    let Reply::PickerOpen(route, id, title, prompt, query, ..) = receive(&rt) else {
        panic!("expected picker")
    };
    assert_eq!(route, ROUTE);
    assert_eq!(title, "AB");
    assert_eq!(prompt, "? ");
    assert_eq!(query, "λ");
    let local = Summary {
        execution_host: "local".into(),
        thread_id: "same".into(),
        ..Default::default()
    };
    let remote = Summary {
        execution_host: "remote".into(),
        workspace_name: "Work".into(),
        ..local.clone()
    };
    rt.submit(Job::Pick(route, id, vec![local, remote], query))?;
    let reply = receive(&rt);
    let Reply::PickerRows(r, i, rows) = reply else {
        panic!("{reply:?}")
    };
    assert_eq!((r, i, rows.len()), (route, id, 2));
    assert_eq!(rows[0].address, "remote/same");
    assert_eq!(rows[0].label, "🪐Яaé");
    assert_eq!(rows[0].highlights, [1, 2, 4]);
    assert_eq!(rows[0].preview, ["Work", "line"]);
    assert_eq!(rows[1].address, "local/same");
    assert_eq!(rows[1].label, "ü".repeat(512));
    assert_eq!(rows[1].highlights, [512]);
    assert!(rows[1].preview.is_empty());
    let next = Route {
        revision: route.revision + 1,
        ..route
    };
    rt.submit(Job::Pick(next, id, vec![], "empty".into()))?;
    assert!(
        matches!(receive(&rt), Reply::PickerRows(r, i, rows) if r == next && i == id && rows.is_empty())
    );
    Ok(())
}

#[test]
fn invalid_picker_results_and_timeouts_do_not_break_later_queries() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/pick.lua"),
        r#"
        local row = { index=1, label="ok" }
        local lines = {}
        for i=1,33 do lines[i]="line" end
        local cases = {
            scalar=1, mixed={row, extra=row}, sparse={[2]=row}, item={false},
            duplicate={row,row}, same_address={row,{index=2,label="copy"}},
            zero={{index=0, label="x"}}, outside={{index=3, label="x"}},
            string={{index="1", label="x"}}, fraction={{index=1.5, label="x"}},
            label={{index=1, label=9}}, mark={{index=1, label="Я", highlights={2}}},
            preview={{index=1, label="x", preview={3}}},
            lines={{index=1, label="x", preview=lines}},
            valid={row},
        }
        orb.keymap.set("<prefix>T", function()
            orb.ui.thread_picker({title="Pick", items=function(_, query)
                if query == "loop" then while true do end end
                return cases[query]
            end})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).keys.contains_key("<prefix>T"));
    rt.submit(Job::Key(ROUTE, "<prefix>T".into()))?;
    let Reply::PickerOpen(_, id, _, prompt, query, ..) = receive(&rt) else {
        panic!("expected picker")
    };
    assert_eq!(prompt, "> ");
    assert!(query.is_empty());
    for (query, expected) in [
        ("scalar", "array"),
        ("mixed", "array"),
        ("sparse", "array"),
        ("item", "table"),
        ("duplicate", "duplicate"),
        ("same_address", "duplicate"),
        ("zero", "positive integer"),
        ("outside", "bounds"),
        ("string", "positive integer"),
        ("fraction", "positive integer"),
        ("label", "string"),
        ("mark", "bounds"),
        ("preview", "string"),
        ("lines", "32"),
        ("loop", "100 ms"),
    ] {
        rt.submit(Job::Pick(
            ROUTE,
            id,
            vec![Summary::default(); 2],
            query.into(),
        ))?;
        let reply = receive(&rt);
        assert!(
            matches!(&reply, Reply::Error(Some(r), msg) if *r == ROUTE && msg.contains(expected)),
            "{query}: {reply:?}"
        );
    }
    rt.submit(Job::Pick(
        ROUTE,
        id,
        vec![Summary::default()],
        "valid".into(),
    ))?;
    assert!(matches!(receive(&rt), Reply::PickerRows(_, _, rows) if rows.len() == 1));
    Ok(())
}

#[test]
fn picker_shares_panel_lifetime_and_requires_a_command_or_key() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/pick.lua"),
        r#"
        local function pick()
            orb.ui.thread_picker({title="Pick", items=function() return {} end})
        end
        orb.on("DashboardEnter", pick)
        orb.command("Pick", pick)
        orb.command("Bad", function() orb.ui.thread_picker({title="Bad", items=42}) end)
        orb.command("Quiet", function() end)
    "#,
    )?;
    fs::write(roots.config.join("plugin/waiting.lua"), WAITING)?;
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).commands.contains_key("Pick"));
    rt.submit(Job::Event(Event::DashboardEnter))?;
    assert!(matches!(receive(&rt), Reply::Error(None, msg) if msg.contains("commands and keys")));
    rt.submit(Job::Invoke(ROUTE, "Bad".into()))?;
    assert!(matches!(receive(&rt), Reply::Error(_, msg) if msg.contains("items")));
    rt.submit(Job::Invoke(ROUTE, "Quiet".into()))?;
    assert!(matches!(receive(&rt), Reply::Handled(ROUTE)));
    let open = || -> Result<u64> {
        rt.submit(Job::Invoke(ROUTE, "Pick".into()))?;
        let Reply::PickerOpen(_, id, ..) = receive(&rt) else {
            panic!("expected picker")
        };
        Ok(id)
    };
    let pick = |route, id| rt.submit(Job::Pick(route, id, vec![], String::new()));
    let id = open()?;
    pick(Route { pane: 99, ..ROUTE }, id)?;
    assert!(matches!(receive(&rt), Reply::Error(_, msg) if msg.contains("wrong panel")));
    rt.submit(Job::Filter(ROUTE, id, vec![]))?;
    assert!(matches!(receive(&rt), Reply::Error(_, msg) if msg.contains("panel type")));
    rt.submit(Job::Invoke(ROUTE, "Waiting".into()))?;
    assert!(matches!(receive(&rt), Reply::Open(..)));
    pick(ROUTE, id)?;
    assert!(matches!(receive(&rt), Reply::Error(_, msg) if msg.contains("closed")));
    let id = open()?;
    rt.submit(Job::Close(id))?;
    pick(ROUTE, id)?;
    assert!(matches!(receive(&rt), Reply::Error(_, msg) if msg.contains("closed")));
    let id = open()?;
    rt.submit(Job::Reload)?;
    let current = Route {
        generation: registry(&rt).generation,
        ..ROUTE
    };
    pick(ROUTE, id)?;
    pick(current, id)?;
    assert!(
        matches!(receive(&rt), Reply::Error(Some(r), msg) if r == current && msg.contains("closed"))
    );
    Ok(())
}

#[test]
fn simultaneous_event_activations_respect_spec_order() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
        require("plug").setup({
            {dir="z", event="DashboardEnter"},
            {dir="a", event="DashboardEnter"}
        })
    "#,
    )?;
    for name in ["z", "a"] {
        let path = roots.config.join(name);
        fs::create_dir_all(path.join("plugin"))?;
        fs::write(
            path.join("plugin/init.lua"),
            r#"orb.keymap.set("<prefix>T", function() end)"#,
        )?;
        trust::record(&roots, &[Identity::Local(path)])?;
    }
    let rt = Runtime::start(roots, false);
    assert!(registry(&rt).keys.is_empty());
    rt.submit(Job::Event(Event::DashboardEnter))?;
    let mut activated = registry(&rt);
    while !activated.deferred.is_empty() {
        activated = registry(&rt);
    }
    assert_eq!(activated.keys["<prefix>T"].owner, "z");
    assert!(
        activated
            .diagnostics
            .iter()
            .any(|d| d.contains("z") && d.contains("a"))
    );
    Ok(())
}

#[test]
fn a_failed_lazy_library_blocks_its_dependents() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        r#"
        require("plug").setup({
            {dir="a",cmd="Alpha", dependencies={{dir="common"}}},
            {dir="b",cmd="Beta", dependencies={{dir="common"}}}
        })
    "#,
    )?;
    for name in ["a", "b", "common"] {
        let path = roots.config.join(name);
        fs::create_dir_all(path.join("plugin"))?;
        trust::record(&roots, &[Identity::Local(path)])?;
    }
    fs::write(
        roots.config.join("common/plugin/main.lua"),
        "error('library failed')",
    )?;
    let rt = Runtime::start(roots, false);
    assert_eq!(registry(&rt).commands.len(), 2);
    rt.submit(Job::Invoke(ROUTE, "Alpha".into()))?;
    let failed = registry(&rt);
    assert!(
        failed.commands.is_empty() && failed.deferred.is_empty(),
        "{failed:?}"
    );
    assert!(matches!(receive(&rt), Reply::Error(_,message) if message.contains("common")));
    Ok(())
}

#[allow(dead_code)]
#[path = "../../../tests/common/git.rs"]
pub(super) mod git_fixture;

#[test]
fn deferred_snapshot_uses_only_verified_scripts_and_modules() -> Result<()> {
    let (_home, roots) = fixture()?;
    let repo = git_fixture::Repo::new();
    repo.commit("plugin/waiting.lua", WAITING);
    repo.commit("lua/label.lua", "return 'Original module'");
    let commit = repo.commit(
        "plugin/title.lua",
        r#"
        orb.command("Title", function()
            orb.ui.threads({title=require("label"), filter=function() return true end})
        end)
    "#,
    );
    let source = repo.source().to_owned();
    fs::write(
        roots.config.join("init.lua"),
        format!(
            r#"
        require("plug").setup({{{{url="{source}", cmd={{"Waiting","Title"}}}}}})
    "#
        ),
    )?;
    let tree = {
        let _guard = store::writer(&roots)?;
        crate::plugins::git::export(repo.path(), &commit, &repo.path().join("tree"))?;
        let entry = store::Entry {
            source: source.clone(),
            requested: "HEAD".into(),
            commit: commit.clone(),
        };
        let tree = store::materialize(&roots, &entry, repo.path())?;
        let mut lock = store::Lock::default();
        lock.plugins.insert("waiting.orbmux".into(), entry);
        trust::record(&roots, &[Identity::Git { source, commit }])?;
        store::publish(&roots, &store::Lock::default(), &lock)?;
        tree
    };

    let rt = Runtime::start(roots, false);
    assert_eq!(registry(&rt).deferred, ["waiting.orbmux"]);
    fs::write(
        tree.join("plugin/waiting.lua"),
        WAITING.replace("Waiting for you", "Modified entry"),
    )?;
    rt.submit(Job::Invoke(ROUTE, "Waiting".into()))?;
    assert_eq!(registry(&rt).loaded.len(), 1);
    let Reply::Open(_, _, title, _) = receive(&rt) else {
        panic!("missing deferred view")
    };
    assert_eq!(title, "Waiting for you");

    fs::write(tree.join("lua/label.lua"), "return 'Modified module'")?;
    rt.submit(Job::Invoke(ROUTE, "Title".into()))?;
    let Reply::Open(_, _, title, _) = receive(&rt) else {
        panic!("missing module view")
    };
    assert_eq!(title, "Original module");

    rt.submit(Job::Reload)?;
    let reloaded = registry(&rt);
    assert!(reloaded.commands.is_empty());
    assert!(reloaded.diagnostics.iter().any(|d| d.contains("snapshot")));
    Ok(())
}

#[test]
fn status_batches_drop_stale_generations_and_continue_after_errors() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("plugin/events.lua"),
        r#"
        local seen = ""
        orb.on("ThreadStatusChanged", function(row)
            if row.status == "failed" then error("event failed") end
            seen = seen .. row.thread_id
        end)
        orb.command("Seen", function()
            orb.ui.threads({title=seen,filter=function()return true end})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    let initial = registry(&rt);
    rt.submit(Job::Reload)?;
    let current = registry(&rt);
    let event = |id: &str, status: &str| {
        Event::ThreadStatusChanged(Summary {
            thread_id: id.to_owned(),
            status: status.to_owned(),
            ..Default::default()
        })
    };
    rt.submit(Job::Events(
        initial.generation,
        vec![event("old", "working")],
    ))?;
    rt.submit(Job::Events(
        current.generation,
        vec![
            event("before", "working"),
            event("error", "failed"),
            event("after", "done"),
        ],
    ))?;
    assert!(matches!(receive(&rt), Reply::Error(None,message) if message.contains("event failed")));
    rt.submit(Job::Invoke(
        Route {
            generation: current.generation,
            ..ROUTE
        },
        "Seen".into(),
    ))?;
    assert!(matches!(receive(&rt),Reply::Open(_,_,title,_) if title=="beforeafter"));
    Ok(())
}

#[test]
fn placement_changes_only_after_a_successful_configuration_reload() -> Result<()> {
    let (_home, roots) = fixture()?;
    let init = roots.config.join("init.lua");
    fs::write(&init, r#"require("plug").place({["scratch.lua"]="popup"})"#)?;
    let clean = Runtime::start(roots.clone(), true);
    assert!(registry(&clean).placements.is_empty());
    let rt = Runtime::start(roots, false);
    let first = registry(&rt);
    assert_eq!(first.placements["scratch.lua"], config::Placement::Popup);

    fs::write(
        &init,
        r#"require("plug").place({["scratch.lua"]="unknown"})"#,
    )?;
    rt.submit(Job::Reload)?;
    let failed = registry(&rt);
    assert_eq!(failed.placements, first.placements);
    assert!(failed.diagnostics.iter().any(|d| d.contains("placement")));

    fs::write(&init, r#"require("plug").place({["notes.lua"]="split"})"#)?;
    rt.submit(Job::Reload)?;
    let changed = registry(&rt);
    assert_eq!(changed.placements["notes.lua"], config::Placement::Split);
    assert!(!changed.placements.contains_key("scratch.lua"));
    assert!(changed.diagnostics.is_empty());
    fs::write(&init, "")?;
    rt.submit(Job::Reload)?;
    assert!(registry(&rt).placements.is_empty());
    Ok(())
}

#[test]
fn modular_profile_runs_keymaps_and_autocmds_only_in_normal_clients() -> Result<()> {
    let (_home, roots) = fixture()?;
    let dir = roots.config.join("lua/config");
    fs::create_dir_all(&dir)?;
    fs::write(roots.config.join("init.lua"), "")?;
    fs::write(
        roots.config.join("plugin/keymaps.lua"),
        "orb.command('Legacy', function() end)",
    )?;
    fs::write(
        dir.join("keymaps.lua"),
        r#"
        assert(not orb_seen and not os)
        orb_seen = true
        orb.keymap.set("<prefix>L", "<cmd>LastEvent<cr>")
    "#,
    )?;
    fs::write(
        dir.join("autocmds.lua"),
        r#"
        assert(not orb_seen)
        local count = 0
        orb.on("DashboardEnter", function() count = count + 1 end)
        orb.command("LastEvent", function()
          orb.ui.threads({title="Visits " .. count, filter=function() return true end})
        end)
    "#,
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = registry(&rt);
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    assert_eq!(initial.keys["<prefix>L"].owner, "config.keymaps");
    assert_eq!(initial.commands["LastEvent"].owner, "config.autocmds");
    assert_eq!(initial.commands["Legacy"].owner, "keymaps.lua");
    rt.submit(Job::Event(Event::DashboardEnter))?;
    rt.submit(Job::Key(ROUTE, "<prefix>L".into()))?;
    assert!(matches!(receive(&rt), Reply::Open(ROUTE, _, title, _) if title == "Visits 1"));

    let clean = registry(&Runtime::start(roots.clone(), true));
    assert!(clean.keys.is_empty() && clean.commands.is_empty() && clean.diagnostics.is_empty());

    fs::write(dir.join("options.lua"), "error('bad option')")?;
    rt.submit(Job::Reload)?;
    let failed = registry(&rt);
    assert_eq!(failed.generation, initial.generation);
    assert!(failed.keys.contains_key("<prefix>L"));
    assert!(
        failed
            .diagnostics
            .iter()
            .any(|d| d.contains("lua/config/options.lua") && !d.contains("bad option"))
    );
    fs::remove_file(dir.join("options.lua"))?;
    fs::remove_file(dir.join("keymaps.lua"))?;
    rt.submit(Job::Reload)?;
    let updated = registry(&rt);
    assert!(!updated.keys.contains_key("<prefix>L"));
    assert!(updated.commands.contains_key("LastEvent"));
    Ok(())
}
