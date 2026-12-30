//! Personal Lua routes a host selection to two unrelated dashboard factories.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

const LAYOUT: &str = r#"
local plug = require("plug")
plug.layout({columns={
  {name="threads", plugin="list.lua", view="home", size=64},
  {rows={
    {name="conversation", plugin="summary.lua", view="details"},
    {name="project", plugin="project.lua", view="info"},
  }},
}})
plug.connect({script="links.lua", reader="conversation"})
"#;

const EXPLORER: &str = r#"
local function open_other()
  for _, row in ipairs(orb.dashboard.snapshot().threads) do
    if row.thread_name == "other" then
      return orb.dashboard.request("thread.open", row)
    end
  end
end
orb.command("OpenOther", open_other)
orb.command("OpenArchived", function()
  orb.dashboard.request("thread.open", orb.dashboard.snapshot("archived").threads[1])
end)
orb.ui.dashboard("home", function()
  local buf = orb.buf.get_or_create("inbox", {editable=false})
  orb.keymap.set("o", open_other, {buffer=buf})
  for key, index in pairs({j=2, k=1}) do
    orb.keymap.set(key, function(view) return view.regions[index].id end, {buffer=buf})
  end
  return buf, {threads=true, regions=function(c, threads)
    c:text(3, 1, "Archived count " .. #orb.dashboard.snapshot("archived").threads)
    for row, name in ipairs({"default", "other"}) do
      for i, t in ipairs(threads) do
        if t.thread_name == name then
          local selected = c:thread(i, row, 1, c.width, 1)
          c:text(row, 1, (selected and "> " or "  ") .. name)
        end
      end
    end
  end}
end)
"#;

const LINKS: &str = r#"
orb.on("ThreadSelected", function(event)
  if event.window == "threads" then
    orb.call("conversation", "preview", event.thread)
    orb.call("project", "inspect", event.thread)
  end
end)
"#;

const SUMMARY: &str = r#"
orb.ui.dashboard("details", function()
  local buf = orb.buf.get_or_create("details", {editable=false})
  local title, calls = "empty", 0
  orb.export("preview", function(thread, event)
    calls = calls + 1
    title = event.tab .. "/" .. thread.thread_name
  end)
  return buf, {render=function(c)
    c:buffer(1, 1, c.width, 1)
    c:text(2, 1, "Summary " .. calls .. " " .. title)
  end}
end)
"#;

const PROJECT: &str = r#"
orb.ui.dashboard("info", function()
  local buf = orb.buf.get_or_create("project", {editable=false})
  local title, calls = "empty", 0
  orb.export("inspect", function(thread)
    calls = calls + 1
    title = thread.session_host .. "/" .. thread.session_id .. " " .. thread.thread_name
  end)
  return buf, {regions=function(c)
    c:text(1, 1, "Project " .. calls .. " " .. title)
  end}
end)
"#;

fn setup() -> (Orb, Tmux, String) {
    let mut orb = Orb::new();
    orb.start();
    fs::write(orb.dir.join("workspaces.json"), r#"{"Empty":[]}"#).unwrap();
    orb.run(&[
        "park",
        "private unsent reply",
        "--session",
        "devbox/default",
        "--name",
        "other",
    ]);
    let config = plug::config(&orb.dir);
    for (name, script) in [
        ("init.lua", LAYOUT),
        ("plugin/list.lua", EXPLORER),
        ("plugin/links.lua", LINKS),
        ("plugin/summary.lua", SUMMARY),
        ("plugin/project.lua", PROJECT),
    ] {
        fs::write(config.join(name), script).unwrap();
    }
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Summary 1 main/default");
    tm.shows(&pane, "Project 1 devbox/default default");
    (orb, tm, pane)
}

#[test]
fn dashboard_open_follows_the_reader_and_backspace_restores_the_original_highlight() {
    let (_orb, tm, pane) = setup();
    // The explicit target need not be the highlighted region.
    tm.shows(&pane, "> default");
    tm.keys(&pane, &["o"]);
    tm.shows(&pane, "▶ Pane 2 · conversation");
    tm.shows(&pane, "private unsent reply");
    tm.shows(&pane, "> default");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "▶ Pane 1 · threads");
    tm.shows(&pane, "Summary 1 main/default");
    tm.shows(&pane, "> default");
    assert!(!tm.capture(&pane).contains("private unsent reply"));
}

#[test]
fn dashboard_open_keeps_archived_rows_in_the_original_window() {
    let (orb, tm, pane) = setup();
    orb.run(&["archive-thread"]);
    tm.shows(&pane, "Archived count 1");
    tm.command(&pane, "OpenArchived");
    tm.shows(&pane, "[Archived] default");
    tm.shows(&pane, "▶ Pane 1 · threads");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Archived count 1");
    assert!(!tm.capture(&pane).contains("[Archived] default"));
}

#[test]
fn dashboard_open_respects_a_pinned_or_out_of_scope_reader() {
    let (_orb, tm, pane) = setup();
    for pinned in [true, false] {
        tm.command(&pane, "Window focus conversation");
        if pinned {
            tm.command(&pane, "Window pin");
            tm.shows(&pane, "conversation · pinned");
        } else {
            tm.command(&pane, "Window unpin");
            tm.keys(&pane, &["C-a", "w"]);
            tm.shows(&pane, "[2] Empty");
            tm.keys(&pane, &["2"]);
            tm.shows(&pane, "Summary 0 empty");
        }
        tm.command(&pane, "Window focus threads");
        tm.command(&pane, "OpenOther");
        tm.shows(&pane, "private unsent reply");
        tm.shows(&pane, "▶ Pane 1 · threads");
        tm.shows(
            &pane,
            if pinned {
                "Summary 1 main/default"
            } else {
                "Summary 0 empty"
            },
        );
        tm.keys(&pane, &["BSpace"]);
        tm.shows(&pane, "> default");
    }
}

#[test]
fn follower_workspace_must_include_the_verified_thread() {
    let (_orb, tm, pane) = setup();
    tm.command(&pane, "Window focus project");
    tm.keys(&pane, &["C-a", "w"]);
    tm.shows(&pane, "[2] Empty");
    tm.keys(&pane, &["2"]);
    tm.shows(&pane, "▶ Pane 3 · project");
    // A new workspace mounts another instance. It cannot see either row.
    tm.shows(&pane, "Project 0 empty");
    tm.command(&pane, "Window focus threads");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Summary 2 main/other");
    tm.shows(&pane, "outside connection scope");
    tm.keys(&pane, &["k"]);
    tm.shows(&pane, "Summary 3 main/default");
    tm.shows(&pane, "Project 0 empty");
}

#[test]
fn focus_and_buffer_changes_reach_the_named_view_through_a_custom_event() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"
        local plug = require("plug")
        plug.layout({columns={
          {name="monitor", plugin="monitor.lua", view="status"},
          {name="notes", plugin="workspace.lua", view="notes"},
        }})
        plug.connect({script="links.lua"})
        "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/workspace.lua"),
        r#"
        orb.ui.dashboard("notes", function()
          local buf = orb.buf.get_or_create("notes", {editable=true})
          orb.keymap.set("!", function(cursor)
            orb.emit("workspace.lua:Mark", {row=cursor.row})
          end, {buffer=buf})
          return buf
        end)
        "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/links.lua"),
        r#"
        orb.on("WindowFocused", function(event)
          if event.window == "notes" then orb.call("monitor", "show", "Notes focused") end
        end)
        orb.on("BufferChanged", function(event)
          assert(event.text == nil and event.line == nil and event.window == "notes")
          orb.emit("links.lua:Revision", {buffer=event.buffer, revision=event.revision})
        end)
        orb.on("links.lua:Revision", function(event)
          orb.call("monitor", "show", event.data.buffer .. " revision " .. event.data.revision)
        end)
        orb.on("workspace.lua:Mark", function(event)
          orb.call("monitor", "show", event.window .. " marked row " .. event.data.row)
        end)
        "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/monitor.lua"),
        r#"
        orb.ui.dashboard("status", function()
          local buf = orb.buf.get_or_create("activity", {editable=false})
          local status = "No edits yet"
          orb.export("show", function(value) status = value end)
          return buf, {regions=function(c) c:text(1, 1, status) end}
        end)
        "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "No edits yet");
    tm.command(&pane, "Window focus notes");
    tm.shows(&pane, "Notes focused");
    tm.keys(&pane, &["i", "x", "Escape"]);
    tm.shows(&pane, "notes revision 1");
    tm.keys(&pane, &["u"]);
    tm.shows(&pane, "notes revision 2");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "notes marked row 1");
    tm.shows(&pane, "▶ Pane 2 · notes");
}

#[test]
fn named_reload_preserves_highlight_without_replaying_selection_to_followers() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&[
        "park",
        "private unsent reply",
        "--session",
        "devbox/default",
        "--name",
        "other",
    ]);
    let config = plug::config(&orb.dir);
    fs::create_dir_all(config.join("local/plugin")).unwrap();
    let layout = LAYOUT
        .replace("list.lua", "local")
        .replace("plug.layout", "plug.setup({{dir='local'}})\nplug.layout");
    for (name, script) in [
        ("init.lua", layout.as_str()),
        ("local/plugin/list.lua", EXPLORER),
        ("plugin/links.lua", LINKS),
        ("plugin/summary.lua", SUMMARY),
        ("plugin/project.lua", PROJECT),
    ] {
        fs::write(config.join(name), script).unwrap();
    }
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Dashboard unavailable");
    tm.command(&pane, "Plug install");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Summary 1 main/default");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Project 2 devbox/default other");
    fs::write(
        config.join("local/plugin/list.lua"),
        EXPLORER.replace("Archived count", "New count"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload local");
    tm.shows(&pane, "New count");
    tm.shows(&pane, "> other");
    tm.keys(&pane, &["k"]);
    tm.shows(&pane, "Summary 3 main/default");
    tm.shows(&pane, "Project 3 devbox/default default");
}

#[test]
fn each_highlight_reaches_both_followers_once_in_its_own_tab() {
    let (_orb, tm, pane) = setup();
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Summary 2 main/other");
    tm.shows(&pane, "Project 2 devbox/default other");
    tm.shows(&pane, "▶ Pane 1 · threads");
    assert!(!tm.capture(&pane).contains("private unsent reply"));

    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Summary 1 review/default");
    tm.shows(&pane, "Project 1 devbox/default default");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Summary 2 main/other");
    tm.keys(&pane, &["k"]);
    tm.shows(&pane, "Summary 3 main/default");
    tm.shows(&pane, "Project 3 devbox/default default");
}

#[test]
fn pinning_one_follower_leaves_the_other_connected() {
    let (_orb, tm, pane) = setup();
    tm.command(&pane, "Window focus conversation");
    tm.command(&pane, "Window pin");
    tm.shows(&pane, "conversation · pinned");
    tm.command(&pane, "Window focus threads");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Project 2 devbox/default other");
    tm.shows(&pane, "Summary 1 main/default");
    tm.command(&pane, "Window focus conversation");
    tm.command(&pane, "Window unpin");
    tm.command(&pane, "Window focus threads");
    tm.keys(&pane, &["k"]);
    tm.shows(&pane, "Project 3 devbox/default default");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Project 4 devbox/default other");
    tm.shows(&pane, "Summary 3 main/other");
}

#[test]
fn reloading_a_personal_script_can_disconnect_only_one_follower() {
    let (orb, tm, pane) = setup();
    fs::write(
        plug::config(&orb.dir).join("plugin/links.lua"),
        r#"orb.on("ThreadSelected", function(event)
          if event.window == "threads" then orb.call("project", "inspect", event.thread) end
        end)"#,
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Summary 0 empty");
    tm.shows(&pane, "Project 1 devbox/default default");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Project 2 devbox/default other");
    tm.shows(&pane, "Summary 0 empty");
}

#[test]
fn clean_client_explains_exports_and_shows_the_wiring_script_offline() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help connections");
    tm.shows(&pane, "ThreadSelected");
    tm.shows(&pane, "WindowFocused");
    tm.shows(&pane, "BufferChanged");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, r#"orb.call("conversation", "preview", thread)"#);
    tm.shows(&pane, r#"orb.call("session", "show","#);
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help orb.export");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, r#"orb.export("preview", preview)"#);
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "help orb.emit");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, r#"orb.emit("trace.lua:Seen","#);
}

#[test]
fn published_wiring_updates_the_preview_and_groups_threads_in_the_owning_session() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&[
        "park",
        "unsent draft",
        "--session",
        "devbox/default",
        "--name",
        "Linux checks",
    ]);
    let config = plug::config(&orb.dir);
    let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for file in [
        "init.lua",
        "plugin/links.lua",
        "plugin/preview.lua",
        "plugin/session.lua",
    ] {
        fs::copy(examples.join("connections").join(file), config.join(file)).unwrap();
    }
    fs::copy(
        examples.join("dashboard.orbmux/plugin/dashboard.lua"),
        config.join("plugin/dashboard.lua"),
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Session  devbox/default");
    tm.shows(&pane, "2 visible threads");
    tm.keys(&pane, &["/linux", "Enter"]);
    tm.shows(&pane, "Preview  Linux checks");
    assert!(!tm.capture(&pane).contains("unsent draft"));
}

#[test]
fn queued_movements_publish_each_accepted_highlight_once() {
    let (_orb, tm, pane) = setup();
    tm.keys(&pane, &["j", "k", "j", "k"]);
    tm.shows(&pane, "Summary 5 main/default");
    tm.shows(&pane, "Project 5 devbox/default default");
}
