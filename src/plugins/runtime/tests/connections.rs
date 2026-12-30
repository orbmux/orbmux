use super::*;
use connections::{Scope, Signal, Window};
use std::sync::Arc;

const SECOND: Route = Route { pane: 8, ..ROUTE };
const SECRET: &str = "sensitive excerpt";

const INIT: &str = r#"
    local plug = require("plug")
    plug.layout({columns={
        {name="source", plugin="source.lua", view="home"},
        {name="sink", plugin="sink.lua", view="home"},
    }})
    plug.connect({script="links.lua", allow={source={"sink"}}})
"#;

const SOURCE: &str = r#"
    orb.ui.dashboard("home", function()
        local saved
        orb.export("later", function(action)
            if action == "emit" then orb.emit("source.lua:Saved",saved)
            elseif action == "reply" then return saved
            elseif action == "call" then orb.call("sink","receive",saved)
            else error(saved) end
        end)
        return orb.buf.get_or_create("source",{editable=false}), {
            threads=true, regions=function(c,rows)
                saved = rows[1].last_user_message or saved
                c:text(1,1,saved and "remembered" or "empty")
            end,
        }
    end)
"#;

const LINKS: &str = r#"
    local count = 0
    local function relay(value)
        count = count+1
        orb.call("sink","receive",value)
    end
    orb.ui.statusline(function() return tostring(count) end)
    orb.on("source.lua:Saved",function(event) relay(event.data) end)
    orb.on("WindowFocused",function()
        local action = "ACTION"
        orb.call("source","later",action,action == "reply" and relay or nil)
    end)
"#;

const SINK: &str = r#"
    orb.ui.dashboard("home", function()
        local last = "nothing"
        orb.export("receive",function(value) last = value end)
        return orb.buf.get_or_create("sink",{editable=false}), {
            regions=function(c) c:text(1,1,last) end,
        }
    end)
"#;

fn row() -> Summary {
    Summary {
        execution_host: "remote".into(),
        thread_id: "one".into(),
        session_host: "local".into(),
        session_id: "project".into(),
        online: true,
        ..Default::default()
    }
}

fn draw(rt: &Runtime, route: Route, panel: u64, threads: Vec<Summary>) -> Result<String> {
    rt.submit(Job::Regions(
        route,
        panel,
        regions::Input {
            dashboard: None,
            width: 48,
            height: 8,
            initial: true,
            selected: None,
            movement: None,
            query: None,
            threads,
        },
    ))?;
    let reply = receive(rt);
    let Reply::Regions(_, _, Ok(layout)) = reply else {
        panic!("{reply:?}")
    };
    Ok(layout.drawings[0].text.clone())
}

#[test]
fn remembered_excerpts_need_fresh_scope_and_grants_at_every_delivery() -> Result<()> {
    for action in ["emit", "reply", "call", "error"] {
        let (_home, roots) = fixture()?;
        fs::write(roots.config.join("init.lua"), INIT)?;
        let dir = roots.config.join("plugin");
        fs::write(dir.join("source.lua"), SOURCE)?;
        fs::write(dir.join("links.lua"), LINKS.replace("ACTION", action))?;
        fs::write(dir.join("sink.lua"), SINK)?;
        let rt = Runtime::start(roots, false);
        let info = rt.initial()?;
        assert!(info.connections.is_some(), "{info:?}");
        let mount = |route, name: &str| -> Result<u64> {
            rt.submit(Job::Window(route, name.into()))?;
            let reply = receive(&rt);
            let Reply::Dashboard(_, panel, _) = reply else {
                panic!("{reply:?}")
            };
            Ok(panel)
        };
        let source = mount(ROUTE, "source")?;
        let sink = mount(SECOND, "sink")?;
        assert!(info.previews["source.lua"].grant());
        let mut private = row();
        private.last_user_message = Some(SECRET.into());
        assert_eq!(draw(&rt, ROUTE, source, vec![private])?, "remembered");
        // The next render and all events carry only public data.
        assert_eq!(draw(&rt, ROUTE, source, vec![row()])?, "remembered");

        let dispatch = |visible: Summary, relays: &str, allowed: bool| -> Result<()> {
            let scope = Arc::new(Scope::new(
                1,
                "main".into(),
                0,
                vec![
                    Window {
                        pane: ROUTE.pane,
                        name: "source".into(),
                        panel: Some(source),
                        pinned: false,
                        visible: vec![row()],
                    },
                    Window {
                        pane: SECOND.pane,
                        name: "sink".into(),
                        panel: Some(sink),
                        pinned: false,
                        visible: vec![visible],
                    },
                ],
            ));
            rt.submit(Job::Connect(scope, vec![Signal::Focus]))?;
            let reply = receive(&rt);
            let Reply::Connected(_, touched, error) = reply else {
                panic!("{reply:?}")
            };
            assert_eq!(error.is_none(), allowed, "{action}: {error:?}");
            assert_eq!(touched.contains(&sink), allowed, "{action}");
            assert!(!error.unwrap_or_default().contains(SECRET));
            assert!(!rt.callback_errors().join(" ").contains(SECRET));
            rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), 48))?;
            assert!(
                matches!(receive(&rt), Reply::Statusline(_,Ok(s)) if s == relays),
                "{action}"
            );
            assert_eq!(
                draw(&rt, SECOND, sink, vec![])?,
                if allowed { SECRET } else { "nothing" },
                "{action}"
            );
            Ok(())
        };

        dispatch(row(), "0", false)?;
        if action == "error" {
            assert!(!rt.callback_errors().is_empty());
            continue;
        }
        let via_script = action != "call";
        if via_script {
            // Giving the wiring script access cannot authorize the sink.
            assert!(info.previews["links.lua"].grant());
            dispatch(row(), "1", false)?;
        }
        assert!(info.previews["sink.lua"].grant());
        let mut other = row();
        other.session_host = "elsewhere".into();
        dispatch(other, if via_script { "2" } else { "0" }, false)?;
        dispatch(row(), if via_script { "3" } else { "0" }, true)?;
    }
    Ok(())
}

fn windows(rt: &Runtime, generation: u64) -> Result<Arc<Scope>> {
    let mut windows = vec![];
    for (name, route) in [("source", ROUTE), ("sink", SECOND)] {
        rt.submit(Job::Window(
            Route {
                generation,
                ..route
            },
            name.into(),
        ))?;
        let reply = receive(rt);
        let Reply::Dashboard(_, panel, _) = reply else {
            panic!("{reply:?}")
        };
        windows.push(Window {
            pane: route.pane,
            name: name.into(),
            panel: Some(panel),
            pinned: false,
            visible: vec![row()],
        });
    }
    Ok(Arc::new(Scope::new(generation, "work".into(), 0, windows)))
}

#[test]
fn export_cycles_stop_and_queued_work_cannot_reach_a_replacement() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        INIT.replace("source={\"sink\"}", "source={'sink'},sink={'source'}"),
    )?;
    let dir = roots.config.join("plugin");
    for (name, target) in [("source", "sink"), ("sink", "source")] {
        fs::write(
            dir.join(format!("{name}.lua")),
            r#"
          orb.ui.dashboard("home", function()
            local count=0
            orb.export("hop", function()
                count=count+1
                orb.call("NEXT","hop")
            end)
            return orb.buf.get_or_create("view",{editable=false}), {
              regions=function(c) c:text(1,1,tostring(count)) end
            }
          end)
        "#
            .replace("NEXT", target),
        )?;
    }
    fs::write(
        dir.join("links.lua"),
        "orb.on('WindowFocused',function() orb.call('source','hop') end)",
    )?;
    let rt = Runtime::start(roots, false);
    rt.initial()?;
    let old = windows(&rt, 1)?;
    rt.submit(Job::Connect(old.clone(), vec![Signal::Focus]))?;
    let reply = receive(&rt);
    assert!(
        matches!(reply,Reply::Connected(_,ref ids,Some(ref message)) if ids.len()==2 && message.contains("cycle")),
        "{reply:?}"
    );
    assert_eq!(
        draw(&rt, ROUTE, old.windows[0].panel.unwrap(), vec![])?,
        "1"
    );
    rt.submit(Job::Reload)?;
    rt.submit(Job::Connect(old, vec![Signal::Focus]))?;
    assert_eq!(registry(&rt).generation, 2);
    assert!(matches!(receive(&rt),Reply::Connected(_,ids,_) if ids.is_empty()));
    let new = windows(&rt, 2)?;
    assert_eq!(
        draw(
            &rt,
            Route {
                generation: 2,
                ..ROUTE
            },
            new.windows[0].panel.unwrap(),
            vec![]
        )?,
        "0"
    );
    Ok(())
}

#[test]
fn private_buffer_names_cannot_escape_through_host_edit_events() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(roots.config.join("init.lua"), INIT)?;
    let dir = roots.config.join("plugin");
    fs::write(
        dir.join("source.lua"),
        SOURCE.replace(
            "saved = rows[1].last_user_message or saved",
            "saved = rows[1].last_user_message or saved; title = saved",
        ) + r#"
        orb.command("Open",function() orb.view.open(orb.buf.get_or_create(title)) end)
    "#,
    )?;
    fs::write(dir.join("sink.lua"), SINK)?;
    fs::write(
        dir.join("links.lua"),
        r#"
        local last="untouched"
        orb.on("BufferChanged", function(event) last=event.buffer end)
        orb.ui.statusline(function() return last end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    let info = rt.initial()?;
    let scope = windows(&rt, 1)?;
    assert!(info.previews["source.lua"].grant());
    let private = Summary {
        last_user_message: Some(SECRET.into()),
        ..row()
    };
    draw(&rt, ROUTE, scope.windows[0].panel.unwrap(), vec![private])?;
    rt.submit(Job::Invoke(ROUTE, "Open".into()))?;
    let Reply::BufferOpen(_, panel, spec) = receive(&rt) else {
        panic!("missing private buffer")
    };
    assert_eq!(spec.name, SECRET);
    rt.submit(Job::Connect(scope, vec![Signal::Changed(panel, 1)]))?;
    let response = receive(&rt);
    assert!(
        matches!(response, Reply::Connected(_,_,Some(ref msg)) if msg.contains("private") && !msg.contains(SECRET))
    );
    rt.submit(Job::Statusline(ROUTE, StatusCounts::default(), 48))?;
    assert!(matches!(receive(&rt),Reply::Statusline(_,Ok(text)) if text == "untouched"));
    Ok(())
}

#[test]
fn a_mapped_key_can_emit_but_its_redraw_has_no_outbox() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(roots.config.join("init.lua"), INIT)?;
    let dir = roots.config.join("plugin");
    fs::write(
        dir.join("source.lua"),
        r#"
        orb.ui.dashboard("home", function()
          local buf = orb.buf.get_or_create("view", {editable=false})
          local emitting = false
          orb.keymap.set("j",function() orb.emit("source.lua:Update","mapped") end,{buffer=buf})
          orb.keymap.set("k",function() emitting=true end,{buffer=buf})
          return buf, {regions=function(c)
            if emitting then orb.emit("source.lua:Update","redraw") end
          end}
        end)
    "#,
    )?;
    fs::write(dir.join("sink.lua"), SINK)?;
    fs::write(
        dir.join("links.lua"),
        r#"
        orb.on("source.lua:Update",function(e)
            assert(e.window=="source" and e.tab=="work")
            orb.call("sink","receive",e.data)
        end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    rt.initial()?;
    let scope = windows(&rt, 1)?;
    let source = scope.windows[0].panel.unwrap();
    let sink = scope.windows[1].panel.unwrap();
    rt.submit(Job::Connect(scope, vec![Signal::Focus]))?;
    assert!(matches!(receive(&rt), Reply::Connected(_, _, None)));
    let movement = |key| {
        Job::Regions(
            ROUTE,
            source,
            regions::Input {
                dashboard: None,
                width: 48,
                height: 8,
                initial: false,
                selected: None,
                movement: Some((key, vec![])),
                threads: vec![],
                query: None,
            },
        )
    };
    rt.submit(movement('j'))?;
    assert!(matches!(receive(&rt),Reply::Connected(_,ids,None) if ids==[sink]));
    assert!(matches!(receive(&rt), Reply::Regions(_, _, Ok(_))));
    assert_eq!(draw(&rt, SECOND, sink, vec![])?, "mapped");
    rt.submit(movement('k'))?;
    assert!(
        matches!(receive(&rt),Reply::Regions(_,_,Err(message)) if message.contains("connected callback"))
    );
    assert_eq!(draw(&rt, SECOND, sink, vec![])?, "mapped");
    Ok(())
}

#[test]
fn a_failing_listener_does_not_move_an_earlier_call_to_the_next_event() -> Result<()> {
    let (_home, roots) = fixture()?;
    fs::write(roots.config.join("init.lua"), INIT)?;
    let dir = roots.config.join("plugin");
    fs::write(dir.join("source.lua"), SOURCE)?;
    fs::write(
        dir.join("sink.lua"),
        SINK.replace(
            "last = value",
            "last = event.thread and 'wrong highlight' or value",
        )
        .replace("function(value)", "function(value,event)"),
    )?;
    fs::write(
        dir.join("links.lua"),
        r#"
        orb.on("WindowFocused", function() orb.call("sink","receive","focus") end)
        orb.on("WindowFocused", function() error("broken listener") end)
    "#,
    )?;
    let rt = Runtime::start(roots, false);
    rt.initial()?;
    let scope = windows(&rt, 1)?;
    let sink = scope.windows[1].panel.unwrap();
    rt.submit(Job::Connect(
        scope,
        vec![Signal::Focus, Signal::Selected(0)],
    ))?;
    assert!(
        matches!(receive(&rt),Reply::Connected(_,_,Some(error)) if error.contains("broken listener"))
    );
    assert_eq!(draw(&rt, SECOND, sink, vec![])?, "focus");
    Ok(())
}
