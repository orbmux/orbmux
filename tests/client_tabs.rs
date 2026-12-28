//! Independent Orbmux tabs, exercised through real clients on a private tmux server.
#[path = "client_tabs/commands.rs"]
mod commands;
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;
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

const LAYOUT: &str = r#"
local plug = require("plug")
plug.tabs({
  name = "main",
  keys = {
    ["<prefix>T"]="new review", ["<prefix>N"]="next",
    ["<prefix>P"]="prev", ["<prefix>X"]="close",
  },
})
plug.layout({columns={
  {name="board", plugin="review.lua", view="board", size=52},
  {name="notes", plugin="review.lua", view="notes"},
}})
"#;

const VIEWS: &str = r#"
local mounts, finished, opened = 0, 0, 0
local marker = ""
orb.on("ThreadStatusChanged", function(thread)
  if thread.status == "turn_finished" then finished = finished + 1 end
end)
orb.on("ThreadEnter", function() opened = opened + 1 end)
orb.command("Observed", function()
  orb.ui.threads({title="Finished " .. finished .. " / Opened " .. opened .. marker,
    filter=function() return true end})
end)
orb.ui.dashboard("notes", function()
  return orb.buf.get_or_create("notes", {text="Draft"})
end)
orb.ui.dashboard("board", function()
  mounts = mounts + 1
  local id, moves = mounts, 0
  local buf = orb.buf.get_or_create("board", {editable=false})
  orb.keymap.set("j", function()
    moves = moves + 1
    return id == 1 and "first" or "second"
  end, {buffer=buf})
  return buf, {filter=true, threads=true, regions=function(c, threads, query)
    if query == "pending" then
      for i=1,2000000 do end
      marker = " / Rendered " .. id
      c:text(10, 1, "Late result")
    end
    c:text(1, 1, "Board " .. id .. " [" .. query .. "] moves " .. moves .. " rows " .. #threads)
    for i, t in ipairs(threads) do
      local selected = c:thread(i, i + 1, 1, c.width, 1)
      c:text(i + 1, 1, (selected and "> " or "  ") .. t.thread_name .. " " .. t.status)
    end
    for i, name in ipairs({"first", "second"}) do
      local row = #threads + i + 1
      local selected = c:region(name, row, 1, c.width, 1)
      c:text(row, 1, (selected and "> " or "  ") .. name)
    end
  end}
end)
"#;

fn setup() -> (Orb, Tmux) {
    let mut orb = Orb::new();
    orb.start();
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

fn with_views(orb: &Orb, tm: &Tmux) -> String {
    let config = plug::config(&orb.dir);
    fs::write(config.join("init.lua"), LAYOUT).unwrap();
    fs::write(config.join("plugin/review.lua"), VIEWS).unwrap();
    let pane = tm.dashboard(orb, &[]);
    tm.shows(&pane, "Board 1 [] moves 0");
    pane
}

#[test]
fn each_tab_owns_its_filter_zoom_focus_and_local_keys_but_shares_the_document() {
    let (orb, tm) = setup();
    let pane = with_views(&orb, &tm);
    let original = geometry(&tm);
    tm.keys(&pane, &["/main", "Enter"]);
    tm.shows(&pane, "Board 1 [main]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> first");
    tm.keys(&pane, &["C-a", "z"]);
    tm.shows(&pane, "▶ Pane 1 · board · zoom");
    tm.keys(&pane, &["C-a", "T"]);
    tm.shows(&pane, "Tab 2 · review");
    tm.shows(&pane, "Board 2 [] moves 0");
    tm.shows(&pane, "Draft");
    tm.keys(&pane, &["/second", "Enter"]);
    tm.shows(&pane, "Board 2 [second]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> second");
    tm.keys(&pane, &["C-a", "Right", "i", "shared ", "Escape"]);
    tm.shows(&pane, "shared Draft");

    tm.keys(&pane, &["C-a", "P"]);
    tm.shows(&pane, "Board 1 [main] moves 1");
    tm.shows(&pane, "▶ Pane 1 · board · zoom");
    tm.shows(&pane, "> first");
    assert!(!tm.capture(&pane).contains("shared Draft"));
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Board 1 [main] moves 2");
    tm.keys(&pane, &["C-a", "z"]);
    tm.shows(&pane, "shared Draft");
    tm.keys(&pane, &["C-a", "N"]);
    tm.shows(&pane, "▶ Pane 2 · notes");
    tm.shows(&pane, "Board 2 [second] moves 1");
    tm.shows(&pane, "> second");
    tm.keys(&pane, &["C-a", "X", "y"]);
    tm.shows(&pane, "Board 1 [main] moves 2");
    tm.shows(&pane, "shared Draft");
    tm.keys(&pane, &["C-a", "Right", "u"]);
    native::until(
        || tm.capture(&pane),
        |s| s.contains("Draft") && !s.contains("shared Draft"),
    );
    assert_eq!(geometry(&tm), original);
}

#[test]
fn closing_a_rendering_tab_releases_its_view_and_the_agent_finishes_once() {
    let mut orb = hosts::orb("devbox", &[]);
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    let pane = with_views(&orb, &tm);
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> first");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Board 2 []");
    orb.run(&["say", "Inspect the callback"]);
    tm.shows(&pane, "main working");
    let before = orb.run(&["status"]);
    assert!(before["active"]["id"].is_string());

    tm.keys(&pane, &["/pending", "Enter", "C-a", "X", "y"]);
    tm.shows(&pane, "Board 1 [] moves 1");
    // The command runs on the same worker after the second tab's render.
    tm.command(&pane, "Observed");
    tm.shows(&pane, "Finished 0 / Opened 0 / Rendered 2");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "> first");
    assert!(!tm.capture(&pane).contains("Late result"));
    assert_eq!(orb.run(&["status"])["active"]["id"], before["active"]["id"]);

    fs::write(orb.dir.join("work/step-inspection"), "").unwrap();
    tm.shows(&pane, "main turn_finished");
    tm.command(&pane, "Observed");
    tm.shows(&pane, "Finished 1 / Opened 0");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn hidden_workspaces_do_not_emit_status_changes_even_when_their_tab_returns() {
    let (orb, tm) = setup();
    fs::write(orb.dir.join("workspaces.json"), r#"{"Empty":[]}"#).unwrap();
    let pane = with_views(&orb, &tm);
    tm.command(&pane, "Tab new empty");
    tm.shows(&pane, "Board 2 []");
    // Remove the second pane so that the active tab sees no threads at all.
    tm.keys(&pane, &["C-a", "Right", "C-a", "x", "y", "C-a", "w"]);
    tm.shows(&pane, "[2] Empty");
    tm.keys(&pane, &["2"]);
    tm.shows(&pane, "rows 0");
    orb.run(&["say", "Open command session"]);
    native::until(
        || orb.run(&["status"]),
        |s| s["summary"]["status"] == "turn_finished",
    );
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "default turn_finished");
    tm.shows(&pane, "Pane 2 · notes");
    tm.command(&pane, "Observed");
    tm.shows(&pane, "Finished 0 / Opened 0");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Board 1 []");
    orb.run(&["say", "Resume command session"]);
    // The empty workspace remains selected in the other tab.
    tm.command(&pane, "Tab select empty");
    tm.shows(&pane, "rows 0");
}

#[test]
fn empty_new_tab_clears_the_status_baseline_even_with_the_same_pane_count() {
    let (orb, tm) = setup();
    fs::write(orb.dir.join("workspaces.json"), r#"{"Empty":[]}"#).unwrap();
    let pane = with_views(&orb, &tm);
    tm.shows(&pane, "default parked");
    // Leave the board watching default while notes switches to Empty.
    // Both panes in a new tab inherit the workspace of the focused pane.
    tm.keys(&pane, &["C-a", "Right", "C-a", "w"]);
    tm.shows(&pane, "[2] Empty");
    tm.keys(&pane, &["2"]);
    tm.shows(&pane, "▶ Pane 2 · notes");
    tm.shows(&pane, "default parked");
    tm.command(&pane, "Tab new empty");
    tm.shows(&pane, "Tab 2 · empty");
    tm.shows(&pane, "Board 2 [] moves 0 rows 0");
    tm.shows(&pane, "Pane 2 · notes");

    orb.run(&["say", "Open command session"]);
    native::until(
        || orb.run(&["status"]),
        |s| s["summary"]["status"] == "turn_finished",
    );
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "default turn_finished");
    tm.shows(&pane, "▶ Pane 2 · notes");
    tm.command(&pane, "Observed");
    tm.shows(&pane, "Finished 0 / Opened 0");
}

#[test]
fn returning_with_enter_queued_cannot_open_a_replacement_for_a_disappeared_thread() {
    let (orb, tm) = setup();
    let pane = with_views(&orb, &tm);
    tm.shows(&pane, "> default parked");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Board 2 []");
    orb.run(&[
        "park",
        "private prompt",
        "--session",
        "devbox/default",
        "--name",
        "replacement",
    ]);
    orb.run(&["archive-thread"]);
    // Queue Enter with the switch. No input may act on the old thread snapshot.
    tm.keys(&pane, &["C-a", "P", "Enter"]);
    tm.shows(&pane, "Board 1 [] moves 0 rows 1");
    tm.shows(&pane, "replacement parked");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains("> replacement") && !frame.contains("default parked"),
        "{frame}"
    );
    tm.command(&pane, "Observed");
    tm.shows(&pane, "Opened 0");
    tm.keys(&pane, &["q", "j"]);
    tm.shows(&pane, "> first");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn native_tab_requires_a_new_selection_if_the_hidden_thread_disappears() {
    let (orb, tm) = setup();
    // Load the plugin's ThreadEnter listener without selecting its dashboard.
    // The native list has its own selection and Enter handling.
    fs::write(plug::config(&orb.dir).join("plugin/review.lua"), VIEWS).unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Tab 2 · review");
    orb.run(&[
        "park",
        "private replacement prompt",
        "--session",
        "devbox/default",
        "--name",
        "replacement",
    ]);
    orb.run(&["archive-thread"]);

    // Queue Enter before the client can show the refreshed list. Use a
    // command on the same worker to check what the keys actually opened.
    tm.keys(
        &pane,
        &[":Tab prev", "Enter", "Enter", ":Observed", "Enter"],
    );
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "Opened 0");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] replacement");
    tm.keys(&pane, &["j", "Enter"]);
    tm.shows(&pane, "Saved draft");
    tm.shows(&pane, "private replacement prompt");
    tm.command(&pane, "Observed");
    tm.shows(&pane, "Opened 1");
}

#[test]
fn hidden_parked_reply_blocks_layout_removal_and_tab_close() {
    let (orb, tm) = setup();
    orb.run(&["say", "Open command session"]);
    let pane = with_views(&orb, &tm);
    tm.shows(&pane, "> default turn_finished");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Board 2 []");
    assert!(!tm.capture(&pane).contains("private reply"));

    // The active tab contains no prompt. Only the hidden tab needs board.
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        LAYOUT.replace("name=\"board\"", "name=\"replacement\""),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "keep windows with drafts");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "Local draft");
    tm.keys(&pane, &["C-a", "Right"]);
    tm.shows(&pane, "▶ Pane 2 · notes");
    tm.command(&pane, "Tab close");
    tm.shows(&pane, "unsent draft");
    // The guard belongs to the tab holding the reply. The other tab
    // can still close without dropping the hidden editor.
    tm.command(&pane, "Tab next");
    tm.shows(&pane, "Tab 2 · review");
    tm.command(&pane, "Tab close");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Local draft");
    assert!(!tm.capture(&pane).contains("Tab 2 · review"));
    tm.keys(&pane, &["C-a", "Left", "i", " kept"]);
    tm.shows(&pane, "› private reply kept");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn named_tabs_cycle_and_close_only_inside_the_invoking_client() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    let other = tm.all_threads(&orb, &[]);
    let original = geometry(&tm);
    tm.shows(&pane, "n new thread");
    tm.shows(&other, "n new thread");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Tab 2 · review");
    tm.command(&pane, "Tab rename checks");
    tm.shows(&pane, "Tab 2 · checks");
    tm.command(&pane, "Tab new build");
    tm.shows(&pane, "Tab 3 · build");
    tm.command(&pane, "Tab next");
    tm.shows(&pane, "Tab 1 · main");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Tab 3 · build");
    tm.command(&pane, "Tab select checks");
    tm.shows(&pane, "Tab 2 · checks");
    tm.command(&other, "Tab new review");
    tm.shows(&other, "Tab 2 · review");
    tm.command(&pane, "Tab close");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Tab 2 · build");
    tm.command(&pane, "Tab close");
    tm.keys(&pane, &["y"]);
    tm.command(&pane, "Tab close");
    tm.shows(&pane, "Only one tab");
    tm.shows(&pane, "n new thread");
    tm.shows(&other, "Tab 2 · review");
    assert_eq!(geometry(&tm), original);
}
