use super::*;
use std::fs;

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
    registry
}

#[test]
fn status_provider_updates_without_thread_events() -> Result<()> {
    let (_home, roots) = fixture()?;
    let script = roots.config.join("plugin/status.lua");
    fs::write(
        &script,
        r#"
        local n = 0
        orb.ui.status_right({
            position = "top", interval_ms = 250,
            render = function()
                n = n + 1
                if n == 1 then return "100% ready" end
                if n == 2 then return "updated" end
                return "bad\noutput"
            end,
        })"#,
    )?;
    let rt = Runtime::start(roots.clone(), false);
    let info = registry(&rt);
    assert!(
        info.diagnostics.is_empty() && !info.needs_threads,
        "{info:?}"
    );
    let status = info.status_right.unwrap();
    assert!(status.top);
    assert_eq!(status.text, "100% ready");
    assert!(matches!(receive(&rt), Reply::Status(status) if status.text == "updated"));
    let failed = registry(&rt);
    assert!(failed.status_right.is_none());
    assert!(
        failed
            .diagnostics
            .iter()
            .any(|d| d.contains("status.lua") && d.contains("single-line"))
    );
    assert!(
        registry(&Runtime::start(roots, true))
            .status_right
            .is_none()
    );
    Ok(())
}

#[test]
fn status_errors_preserve_the_last_working_plugin() -> Result<()> {
    let (_home, roots) = fixture()?;
    let script = roots.config.join("plugin/status.lua");
    fs::write(
        &script,
        r#"orb.ui.status_right({ render = function() return "working" end })"#,
    )?;
    let rt = Runtime::start(roots, false);
    assert!(!registry(&rt).status_right.unwrap().top);
    for options in [
        r#"render = "wrong type""#,
        r#"render = function() return nil end"#,
        r#"render = function() return " " end"#,
        r#"render = function() return "\027[2J" end"#,
        r#"render = function() return string.rep("a", 129) end"#,
        r#"render = function() return "ok" end, position = "middle""#,
        r#"render = function() return "ok" end, interval_ms = 0"#,
        r#"render = function() while true do end end"#,
    ] {
        fs::write(&script, format!("orb.ui.status_right({{{options}}})"))?;
        rt.submit(Job::Reload)?;
        let info = registry(&rt);
        assert!(
            info.diagnostics.iter().any(|d| d.contains("status.lua")),
            "{info:?}"
        );
        assert_eq!(info.status_right.unwrap().text, "working");
    }
    Ok(())
}

#[test]
fn only_the_first_status_provider_refreshes_until_removed() -> Result<()> {
    let (_home, roots) = fixture()?;
    let first = roots.config.join("plugin/a.lua");
    fs::write(
        &first,
        r#"orb.ui.status_right({ render = function() return "first" end })"#,
    )?;
    fs::write(
        roots.config.join("plugin/b.lua"),
        r#"
        local n = 0
        orb.ui.status_right({ interval_ms = 250, render = function()
            n = n + 1
            return "second " .. n
        end })"#,
    )?;
    let rt = Runtime::start(roots, false);
    let info = registry(&rt);
    assert_eq!(info.status_right.unwrap().text, "first");
    assert!(
        info.diagnostics
            .iter()
            .any(|d| d.contains("status_right already registered"))
    );
    fs::remove_file(first)?;
    rt.submit(Job::Reload)?;
    assert_eq!(registry(&rt).status_right.unwrap().text, "second 1");
    assert!(matches!(receive(&rt), Reply::Status(status) if status.text == "second 2"));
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
    let Reply::Open(r, id, title) = receive(&rt) else {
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
            r#"assert(orb.api_version == 1 and not (io or debug or dofile or loadfile or loadstring or package))
                     assert(type(os.date("*t")) == "table")
                     for key in pairs(os) do assert(key == "date") end
                     orb.command("Safe", function() end)"#,
        ),
        ("oversize_date", "os.date(string.rep('x', 129))"),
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
    for failure in [
        "oversize_date",
        "bytecode",
        "paths",
        "symlink",
        "ambiguous",
        "loop",
        "large",
    ] {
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
    assert_eq!(initial.pending, [dir.clone()]);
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
    assert!(matches!(receive(&rt), Reply::Open(_,_,title) if title=="14"));
    rt.submit(Job::Invoke(route, "Show".into()))?;
    assert!(matches!(receive(&rt), Reply::Open(_,_,title) if title=="15"));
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
    validate(&roots, &store::Lock::default(), &graph, &paths)?;
    let module = dir.join("lua/sub/c.lua");
    fs::write(&module, "syntax error")?;
    assert!(validate(&roots, &store::Lock::default(), &graph, &paths).is_err());
    fs::remove_file(module)?;
    fs::write(config_file, r#"require("plug").setup({{dir="target"}})"#)?;
    assert!(
        validate(
            &roots,
            &store::Lock::default(),
            &graph::resolve(&config::read(&roots)?),
            &paths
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
    assert!(validate(&roots, &store::Lock::default(), &graph, &paths).is_err());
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
    let Reply::Open(_, id, _) = receive(&rt) else {
        panic!("expected slow panel")
    };
    rt.submit(Job::Filter(ROUTE, id, vec![Summary::default()]))?;
    assert!(matches!(receive(&rt), Reply::Error(Some(_), _)));
    rt.submit(Job::Invoke(ROUTE, "Waiting".into()))?;
    assert!(matches!(receive(&rt), Reply::Open(_,_,title) if title=="Waiting for you"));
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
            thread = row.provider == nil and row.pending_request == nil
            orb.ui.threads({title="Unexpected", filter=function() return true end})
        end)
        orb.keymap.set("<prefix>T", function()
            assert(dashboard and thread)
            orb.ui.threads({title="Okay", filter=function(row)
                return row.provider == nil and row.pending_request == nil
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
    let Reply::Open(_, id, title) = receive(&rt) else {
        panic!("optional fields should be nil")
    };
    assert_eq!(title, "Okay");
    rt.submit(Job::Filter(ROUTE, id, vec![Summary::default()]))?;
    assert!(matches!(receive(&rt), Reply::Filtered(_,_,rows) if rows.len()==1));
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
mod git_fixture;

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
    let Reply::Open(_, _, title) = receive(&rt) else {
        panic!("missing deferred view")
    };
    assert_eq!(title, "Waiting for you");

    fs::write(tree.join("lua/label.lua"), "return 'Modified module'")?;
    rt.submit(Job::Invoke(ROUTE, "Title".into()))?;
    let Reply::Open(_, _, title) = receive(&rt) else {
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
    assert!(matches!(receive(&rt),Reply::Open(_,_,title) if title=="beforeafter"));
    Ok(())
}
