//! A private tmux terminal hosts all three Lua windows in one real pane.
mod common;
#[allow(dead_code)]
#[path = "common/native.rs"]
mod native;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;
use unicode_width::UnicodeWidthStr;

const LAYOUT: &str = r#"
require("plug").layout({
  focus = "files",
  columns = {
    {name="files", plugin="files.lua", view="home", size=32},
    {rows={
      {name="main", plugin="main.lua", view="home"},
      {name="log", plugin="main.lua", view="activity", size=10},
    }},
  },
  keys = {["<prefix>H"]="resize width +4", ["<prefix>J"]="focus log"},
})
"#;

const FILES: &str = r#"
local status = "Skipped"
orb.ui.dashboard("home", function()
  status = "Mounted"
  local buf = orb.buf.get_or_create("tree", {editable=false})
  orb.keymap.set("j", function() return "src" end, {buffer=buf})
  orb.keymap.set("t", function(ctx) return ctx.regions[3].id end, {buffer=buf})
  return buf, {threads=true, filter=true, regions=function(c, threads, query)
    if query == "pending" then
      -- Keep the worker drawing while the terminal consumes the close chord.
      for i=1,2000000 do end
      status = "Draw finished"
      c:text(5, 1, "Obsolete file listing")
    end
    c:text(1, 1, "Files " .. c.width)
    c:text(1, c.width - 1, "x界")
    for i, name in ipairs({"docs", "src"}) do
      local active = c:region(name, i + 1, 1, c.width, 1)
      c:text(i + 1, 1, (active and "> " or "  ") .. name)
    end
    if threads[1] then
      local active = c:thread(1, 4, 1, c.width, 1)
      c:text(4, 1, (active and "> " or "  ") .. threads[1].thread_name)
    end
  end}
end)
orb.command("Probe", function()
  orb.ui.threads({title=status, filter=function() return true end})
end)
"#;

const MAIN: &str = r#"
orb.ui.dashboard("home", function()
  return orb.buf.get_or_create("notes", {text="Draft"})
end)
orb.ui.dashboard("broken", function() error("BROKEN") end)
orb.ui.dashboard("activity", function()
  local buf = orb.buf.get_or_create("events", {editable=false})
  orb.keymap.set("j", function(ctx)
    return ctx.selected == "start" and "finish" or "start"
  end, {buffer=buf})
  return buf, {threads=true, filter=true, regions=function(c, threads, query)
    c:text(1, 1, "Log " .. c.width .. "x" .. c.height .. " [" .. query .. "]")
    for i, name in ipairs({"start", "finish"}) do
      local active = c:region(name, i + 1, 1, c.width, 1)
      c:text(i + 1, 1, (active and "> " or "  ") .. name)
    end
  end}
end)
"#;

fn setup() -> (Orb, Tmux) {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(config.join("init.lua"), LAYOUT).unwrap();
    fs::write(config.join("plugin/files.lua"), FILES).unwrap();
    fs::write(config.join("plugin/main.lua"), MAIN).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    (orb, tm)
}

fn geometry(tm: &Tmux) -> String {
    tm.run(&[
        "list-panes",
        "-a",
        "-F",
        "#{session_id} #{window_id} #{pane_id} #{window_layout}",
    ])
}

fn cursor(tm: &Tmux, pane: &str) -> String {
    tm.run(&["display", "-p", "-t", pane, "#{cursor_x},#{cursor_y}"])
}

// The right-hand border, pane header and buffer footer consume real cells.
fn nested(tm: &Tmux, pane: &str, left: usize, bottom: usize) -> String {
    tm.shows(pane, &format!("Files {left}"));
    tm.shows(pane, &format!("Log {}x{} ", 100 - left - 1, bottom - 2));
    let frame = tm.capture(pane);
    for (row, label) in [(0, "Pane 2 · main"), (32 - bottom, "Pane 3 · log")] {
        let line = frame.lines().nth(row).unwrap();
        let (before, after) = line.split_once('│').unwrap();
        assert_eq!(before.width(), left, "{frame}");
        assert!(after.contains(label), "{frame}");
    }
    assert!(frame.contains("x │"), "{frame}");
    assert!(!frame.contains('界'), "{frame}");
    frame
}

#[test]
fn adopting_a_temporary_split_keeps_the_named_window_when_scratch_closes() {
    let (orb, tm) = setup();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("plugin/scratch.lua"),
        include_str!("../examples/scratch.orbmux/plugin/scratch.lua"),
    )
    .unwrap();
    let init = config.join("init.lua");
    fs::write(&init, r#"require('plug').place({['scratch.lua']='split'})"#).unwrap();
    let pane = tm.dashboard(&orb, &[]);
    let original = geometry(&tm);
    tm.shows(&pane, "Active sessions");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "▶ Pane 2");
    tm.keys(&pane, &["i", "review patch", "Escape"]);
    tm.shows(&pane, "review patch");
    fs::write(
        &init,
        format!("{LAYOUT}\nrequire('plug').place({{['scratch.lua']='popup'}})"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "▶ Pane 1 · files");
    tm.keys(&pane, &["q"]);
    nested(&tm, &pane, 32, 10);
    tm.keys(&pane, &[":Window focus ma", "Tab", "Enter"]);
    tm.shows(&pane, "▶ Pane 2 · main");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "┌");
    tm.shows(&pane, "review patch");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Draft");
    tm.command(&pane, "Window");
    tm.shows(&pane, "examples/dashboard_demo.py --layout");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "workspace.lua");
    tm.keys(&pane, &["Escape"]);
    let restored = nested(&tm, &pane, 32, 10);
    assert!(
        restored.contains("▶ Pane 2 · main") && restored.contains("Draft"),
        "{restored}"
    );
    assert_eq!(geometry(&tm), original);
}

#[test]
fn nested_windows_keep_cursor_selection_and_input_through_zoom_and_terminal_resize() {
    let (orb, tm) = setup();
    let pane = tm.dashboard(&orb, &[]);
    let original = geometry(&tm);
    tm.shows(&pane, "▶ Pane 1 · files");
    nested(&tm, &pane, 32, 10);
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> src");
    tm.keys(&pane, &["C-a", "H"]);
    nested(&tm, &pane, 36, 10);
    tm.command(&pane, "Window resize width +4");
    nested(&tm, &pane, 40, 10);

    tm.keys(&pane, &["C-a", "Right"]);
    tm.shows(&pane, "▶ Pane 2 · main");
    tm.keys(&pane, &["i", "local ", "Escape"]);
    tm.shows(&pane, "local Draft");
    let draft_caret = native::until(|| cursor(&tm, &pane), |pos| pos == "46,2");
    tm.keys(&pane, &["C-a", "J"]);
    tm.shows(&pane, "▶ Pane 3 · log");
    tm.keys(&pane, &["/saved", "Enter"]);
    tm.shows(&pane, "[saved]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> finish");
    tm.command(&pane, "Window resize height +3");
    nested(&tm, &pane, 40, 13);
    tm.command(&pane, "Window resize height -2");
    nested(&tm, &pane, 40, 11);
    let selected = cursor(&tm, &pane);
    assert_eq!(selected, "41,24");
    tm.command(&pane, "Window zoom");
    tm.shows(&pane, "▶ Pane 3 · log · zoom");
    tm.shows(&pane, "Log 100x30 [saved]");
    assert!(!tm.capture(&pane).contains("local Draft"));
    tm.keys(&pane, &["C-a", "z"]);
    let frame = nested(&tm, &pane, 40, 11);
    assert!(
        frame.contains("> finish") && frame.contains("> src"),
        "{frame}"
    );
    assert_eq!(cursor(&tm, &pane), selected);
    assert_eq!(geometry(&tm), original);

    tm.run(&["resize-window", "-t", &pane, "-x", "42"]);
    tm.shows(&pane, "▶ Pane 3 · log · small terminal");
    tm.shows(&pane, "Log 42x30 [saved]");
    let small = tm.capture(&pane);
    assert!(
        small.contains("> finish") && !small.contains("Pane 1"),
        "{small}"
    );
    tm.keys(&pane, &["/", "C-u", "narrow", "Enter"]);
    tm.shows(&pane, "Log 42x30 [narrow]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> finish");
    tm.run(&["resize-window", "-t", &pane, "-x", "100"]);
    let restored = nested(&tm, &pane, 40, 11);
    for text in [
        "▶ Pane 3 · log",
        "[narrow]",
        "> finish",
        "> src",
        "local Draft",
    ] {
        assert!(restored.contains(text), "{restored}");
    }
    assert_eq!(cursor(&tm, &pane), selected);
    tm.command(&pane, "Window focus main");
    tm.shows(&pane, "▶ Pane 2 · main");
    assert_eq!(cursor(&tm, &pane), draft_caret);
    tm.keys(&pane, &["i", "!"]);
    tm.shows(&pane, "local! Draft");
    assert_eq!(geometry(&tm), original);
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn window_commands_move_between_neighbors_split_and_close_inside_the_client() {
    let (orb, tm) = setup();
    let pane = tm.dashboard(&orb, &[]);
    let original = geometry(&tm);
    tm.shows(&pane, "▶ Pane 1 · files");
    for (target, title) in [
        ("next", "▶ Pane 2 · main"),
        ("down", "▶ Pane 3 · log"),
        ("up", "▶ Pane 2 · main"),
        ("left", "▶ Pane 1 · files"),
        ("right", "▶ Pane 2 · main"),
    ] {
        tm.command(&pane, &format!("Window focus {target}"));
        tm.shows(&pane, title);
    }

    for command in ["split", "vsplit"] {
        tm.command(&pane, &format!("Window {command}"));
        tm.shows(&pane, "▶ Pane 3");
        tm.shows(&pane, "Pane 4 · log");
        let frame = tm.capture(&pane);
        let (row, line) = frame
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains("▶ Pane 3"))
            .unwrap();
        if command == "split" {
            assert_eq!(row, 11, "{frame}");
        } else {
            assert_eq!(row, 0, "{frame}");
            assert!(line.contains("Pane 2 · main"), "{frame}");
        }
        assert_eq!(geometry(&tm), original);
        tm.command(&pane, "Window close");
        tm.shows(&pane, "Close pane?");
        tm.keys(&pane, &["y"]);
        tm.shows(&pane, "▶ Pane 2 · main");
        nested(&tm, &pane, 32, 10);
    }
    assert_eq!(geometry(&tm), original);
}

#[test]
fn failed_reloads_keep_the_zoomed_view_its_callbacks_and_the_previous_divider() {
    let (orb, tm) = setup();
    let init = plug::config(&orb.dir).join("init.lua");
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "▶ Pane 1 · files");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> src");
    tm.keys(&pane, &["C-a", "H", "C-a", "J"]);
    nested(&tm, &pane, 36, 10);
    tm.shows(&pane, "▶ Pane 3 · log");
    tm.keys(&pane, &["C-a", "z"]);
    tm.shows(&pane, "Log 100x30");
    tm.keys(&pane, &["/kept", "Enter"]);
    tm.shows(&pane, "Log 100x30 [kept]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> finish");

    for (view, issue) in [("ghost", "ghost"), ("broken", "BROKEN")] {
        fs::write(&init, LAYOUT.replace("activity", view)).unwrap();
        tm.command(&pane, "Plug reload");
        tm.shows(&pane, issue);
        let old = tm.capture(&pane);
        for text in ["▶ Pane 3 · log · zoom", "[kept]", "> finish"] {
            assert!(old.contains(text), "{old}");
        }
        tm.keys(&pane, &["j"]);
        tm.shows(&pane, "> start");
        tm.keys(&pane, &["j"]);
        tm.shows(&pane, "> finish");
    }
    tm.keys(&pane, &["C-a", "z"]);
    let old = nested(&tm, &pane, 36, 10);
    assert!(old.contains("> src") && old.contains("Draft"), "{old}");
}

#[test]
fn reloading_a_reordered_layout_keeps_state_with_each_named_window() {
    let (orb, tm) = setup();
    let pane = tm.dashboard(&orb, &[]);
    let original = geometry(&tm);
    tm.shows(&pane, "▶ Pane 1 · files");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> src");
    tm.keys(&pane, &["C-a", "J"]);
    tm.shows(&pane, "▶ Pane 3 · log");
    tm.keys(&pane, &["/saved", "Enter"]);
    tm.shows(&pane, "Log 67x8 [saved]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> finish");
    tm.command(&pane, "Window focus main");
    tm.shows(&pane, "▶ Pane 2 · main");
    tm.keys(&pane, &["i", "test ", "Escape"]);
    tm.shows(&pane, "test Draft");
    native::until(|| cursor(&tm, &pane), |pos| pos == "37,2");

    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        r#"
        require("plug").layout({
          focus = "log",
          columns = {
            {name="files", plugin="files.lua", view="home", size=36},
            {rows={
              {name="log", plugin="main.lua", view="activity", size=12},
              {name="main", plugin="main.lua", view="home"},
            }},
          },
        })
    "#,
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "▶ Pane 2 · log");
    tm.shows(&pane, "Files 36");
    tm.shows(&pane, "Log 63x10 [saved]");
    let frame = tm.capture(&pane);
    for text in ["> src", "> finish", "test Draft", "Pane 3 · main"] {
        assert!(frame.contains(text), "{frame}");
    }
    assert_eq!(cursor(&tm, &pane), "37,3");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> start");
    tm.command(&pane, "Window focus main");
    tm.shows(&pane, "▶ Pane 3 · main");
    assert_eq!(cursor(&tm, &pane), "41,14");
    tm.keys(&pane, &["i", "!"]);
    tm.shows(&pane, "test! Draft");
    assert_eq!(geometry(&tm), original);
}

#[test]
fn an_unknown_view_at_startup_offers_recovery_without_a_partial_layout() {
    let (orb, tm) = setup();
    let init = plug::config(&orb.dir).join("init.lua");
    fs::write(&init, LAYOUT.replace("activity", "ghost")).unwrap();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "ghost");
    tm.shows(&pane, ":Plug reload");
    let frame = tm.capture(&pane);
    for text in ["Pane 1", "Files 32", "Draft", "n new thread"] {
        assert!(!frame.contains(text), "{frame}");
    }
    fs::write(&init, LAYOUT).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "▶ Pane 1 · files");
    nested(&tm, &pane, 32, 10);
}

#[test]
fn reload_after_revocation_restores_one_native_dashboard() {
    let (orb, tm) = setup();
    let pane = tm.dashboard(&orb, &[]);
    let original = geometry(&tm);
    nested(&tm, &pane, 32, 10);
    tm.command(&pane, "Plug previews files.lua");
    tm.shows(&pane, "Allow conversation excerpts");
    tm.keys(&pane, &["End"]);
    tm.shows(&pane, "y allow");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Files 32");
    tm.command(&pane, "Plug revoke files.lua");
    tm.shows(&pane, "Dashboard files.lua unloaded");

    fs::write(plug::config(&orb.dir).join("init.lua"), "").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Active sessions");
    let frame = tm.capture(&pane);
    for label in ["Pane 1", "Pane 2", "Pane 3", "Dashboard unavailable"] {
        assert!(!frame.contains(label), "{frame}");
    }
    assert_eq!(frame.matches("Active sessions").count(), 1, "{frame}");
    assert_eq!(geometry(&tm), original);
}

#[test]
fn reload_from_a_sibling_preserves_a_parked_reply_after_returning_to_the_layout() {
    let (orb, tm) = setup();
    orb.run(&["say", "Open command session"]);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "  default");
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "> default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.keys(&pane, &["C-a", "Right"]);
    tm.shows(&pane, "▶ Pane 2 · main");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["C-a", "Left"]);
    tm.shows(&pane, "▶ Pane 1 · files");
    tm.shows(&pane, "Local draft");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Files 32");
    tm.shows(&pane, "> default");
    assert!(!tm.capture(&pane).contains("private reply"));
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Local draft");
    tm.keys(&pane, &["i", " kept"]);
    tm.shows(&pane, "› private reply kept");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn reload_cannot_remove_a_named_window_holding_an_unsent_prompt() {
    let (orb, tm) = setup();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "▶ Pane 1 · files");
    tm.shows(&pane, "  default");
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "> default");
    tm.command(&pane, "ThreadNew");
    tm.shows(&pane, "New thread / default");
    tm.keys(&pane, &["private prompt"]);
    tm.shows(&pane, "private prompt");
    tm.keys(&pane, &["C-a", "Right"]);
    tm.shows(&pane, "▶ Pane 2 · main");

    // Both the window name and the configured focus change. The replacement
    // layout is valid, but applying it would orphan the prompt in files.
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        LAYOUT.replace("\"files\"", "\"renamed\""),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "keep windows with drafts open");
    tm.keys(&pane, &["C-a", "Left", "!"]);
    tm.shows(&pane, "▶ Pane 1 · files");
    tm.shows(&pane, "private prompt!");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn a_late_render_cannot_cover_the_survivor_that_inherits_the_closed_pane_number() {
    let (orb, tm) = setup();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "▶ Pane 1 · files");
    tm.keys(&pane, &["C-a", "J"]);
    tm.shows(&pane, "▶ Pane 3 · log");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> finish");
    tm.command(&pane, "Window focus files");
    tm.shows(&pane, "▶ Pane 1 · files");
    tm.keys(&pane, &["C-a", "z"]);
    tm.shows(&pane, "Files 100");
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        LAYOUT.replace("name=\"log\"", "name=\"main\""),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "duplicate");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Files 100");
    tm.keys(&pane, &["/pending", "Enter", "C-a", "x", "y"]);
    tm.shows(&pane, "▶ Pane 1 · main · zoom");
    // Probe runs on the same worker after the obsolete render has replied.
    tm.command(&pane, "Probe");
    tm.shows(&pane, "Draw finished");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Draft");
    tm.keys(&pane, &["i", "kept "]);
    tm.shows(&pane, "kept Draft");
    tm.keys(&pane, &["C-a", "z"]);
    tm.shows(&pane, "Pane 2 · log");
    tm.shows(&pane, "> finish");
    let frame = tm.capture(&pane);
    assert!(
        frame.contains("kept Draft") && !frame.contains("Obsolete"),
        "{frame}"
    );
}

#[test]
fn direct_reader_and_clean_mode_bypass_the_layout_factories() {
    let (orb, tm) = setup();
    let direct = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&direct, "Write a prompt");
    tm.command(&direct, "Probe");
    tm.shows(&direct, "Skipped");
    let clean = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&clean, "n new thread");
    tm.command(&clean, "Probe");
    tm.shows(&clean, "Clean mode");
    for client in [&direct, &clean] {
        assert!(!tm.capture(client).contains("Pane 1"));
    }
    let normal = tm.dashboard(&orb, &[]);
    tm.shows(&normal, "▶ Pane 1 · files");
    tm.command(&normal, "Probe");
    tm.shows(&normal, "Mounted");
}
