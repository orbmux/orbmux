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
    let Reply::Open(_, id, _) = receive(&rt) else {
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
    let Reply::Open(_, id, _) = receive(&rt) else {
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
    let Reply::Open(_, id, title) = receive(&rt) else {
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
    let Reply::PickerOpen(route, id, title, prompt, query) = receive(&rt) else {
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
    let Reply::PickerOpen(_, id, _, prompt, query) = receive(&rt) else {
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
