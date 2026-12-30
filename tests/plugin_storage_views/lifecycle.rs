//! A storage callback can update its view but cannot borrow a mapping's rights.
use super::*;

const WATCHES: &str = r#"
local db = orb.storage.workspace
orb.view.define("board", function()
  local buf = orb.buf.get_or_create("cards", {editable=false})
  local rev, seen, first, attempts = 0, 0, 0, 0
  local state, stopped, late = "waiting", false, "-"

  local stop
  stop = assert(db.watch("card", function(_, meta)
    if not meta.fresh then return end
    first = first + 1
    stop()
    stop()
  end))

  -- The dashboard API raises outside a foreground invocation. Only this
  -- subscriber should be retired, even though its siblings use the same key.
  assert(db.watch("card", function(_, meta)
    if not meta.fresh then return end
    attempts = attempts + 1
    orb.dashboard.request("workspace.browse")
    attempts = -1
  end))

  local cancel = assert(db.watch("card", function()
    if stopped then late = "replayed" end
  end))
  assert(db.watch("card", function(value, meta)
    if not meta.fresh then return end
    cancel()
    stopped = true
    assert(db.set("card", "recursive", meta.revision).status == "rejected")
    assert(db.delete("card", meta.revision).status == "rejected")
    assert(not db.watch("card", function() late = "recursive" end))
    local copy, info = db.get("card")
    assert(copy == value and info.revision == meta.revision)
    seen = seen + 1
    rev = meta.revision
    state = meta.status .. " " .. tostring(value) .. " r" .. rev
  end))

  orb.keymap.set("s", function()
    assert(db.set("card", "PRIVATE_" .. (rev + 1), rev).status == "committed")
  end, {buffer=buf, desc="Save"})
  orb.keymap.set("d", function()
    assert(db.delete("card", rev).status == "committed")
  end, {buffer=buf, desc="Delete"})
  orb.keymap.set("w", function()
    assert(db.watch("card", function(_, meta)
      if meta.fresh then late = "r" .. meta.revision end
    end))
  end, {buffer=buf, desc="Watch current version"})
  return buf, {regions=function(c)
    c:region("card", 1, 1, c.width, 1)
    c:text(1, 1, state .. " seen=" .. seen .. " once=" .. first ..
      " attempts=" .. attempts .. " late=" .. late)
  end}
end)
"#;

fn launch(plugin: &str) -> (Orb, Tmux, String) {
    let orb = daemon();
    let dir = plug::config(&orb.dir);
    fs::write(dir.join("plugin/cards.lua"), plugin).unwrap();
    let id = source_id(&orb, "cards.lua");
    profile(&orb, &dir, &id, "writer", true);
    profile(&orb, &dir, &id, "reader", false);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    (orb, tm, pane)
}

#[test]
fn cancelling_and_failing_subscribers_leave_other_callbacks_live_and_unprivileged() {
    let (_orb, tm, pane) = launch(WATCHES);
    open(&tm, &pane, "writer");
    tm.shows(&pane, "missing nil r0 seen=1 once=1 attempts=1 late=-");
    tm.keys(&pane, &["s"]);
    tm.shows(
        &pane,
        "present PRIVATE_1 r1 seen=2 once=1 attempts=1 late=-",
    );
    // A new subscriber gets its own initial snapshot without replaying it
    // to the existing one. Both then receive exactly one deletion.
    tm.keys(&pane, &["w"]);
    tm.shows(
        &pane,
        "present PRIVATE_1 r1 seen=2 once=1 attempts=1 late=r1",
    );
    tm.keys(&pane, &["d"]);
    tm.shows(&pane, "deleted nil r2 seen=3 once=1 attempts=1 late=r2");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
}

#[test]
fn a_revoked_hidden_watch_cannot_replay_its_value_or_reach_a_reopened_view() {
    let (orb, tm, pane) = launch(WATCHES);
    open(&tm, &pane, "reader");
    tm.shows(&pane, "missing nil r0 seen=1");
    tm.command(&pane, "Tab new editor");
    tm.shows(&pane, "Tab 2 · editor");
    open(&tm, &pane, "writer");
    tm.shows(&pane, "missing nil r0 seen=1");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "present PRIVATE_1 r1 seen=2");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "read-only");
    tm.shows(&pane, "present PRIVATE_1 r1 seen=2");
    tm.command(&pane, "Tab next");
    tm.shows(&pane, "read/write");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "present PRIVATE_2 r2 seen=3");
    orb.run(&["integration", "revoke", "reader"]);
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Storage access ended");
    assert!(!tm.capture(&pane).contains("PRIVATE_"));
    tm.command(&pane, "Tab next");
    tm.shows(&pane, "present PRIVATE_2 r2 seen=3");
    tm.command(&pane, "Plug unstorage");
    tm.shows(&pane, "[0] default");
    open(&tm, &pane, "writer");
    tm.shows(&pane, "present PRIVATE_2 r2 seen=1");
    tm.keys(&pane, &["d"]);
    tm.shows(&pane, "deleted nil r3 seen=2");
    assert!(!tm.capture(&pane).contains("PRIVATE_"));
}

#[test]
fn timing_out_one_key_leaves_mappings_and_other_subscriptions_responsive() {
    let (_orb, tm, pane) = launch(
        r#"
local db = orb.storage.workspace
orb.view.define("board", function()
  local buf = orb.buf.get_or_create("cards", {editable=false})
  local attempts, healthy, added = 0, "waiting", "waiting"
  assert(db.watch("slow", function()
    attempts = attempts + 1
    while true do end
  end))
  assert(db.watch("healthy", function(value, meta)
    healthy = meta.status .. " r" .. meta.revision
  end))
  orb.keymap.set("s", function()
    assert(db.set("slow", true, 0).status == "committed")
    assert(db.set("healthy", "ready", 0).status == "committed")
    assert(db.watch("healthy", function(value, meta)
      added = tostring(value) .. " r" .. meta.revision
    end))
  end, {buffer=buf, desc="Save and subscribe"})
  return buf, {regions=function(c)
    c:region("card", 1, 1, c.width, 1)
    c:text(1, 1, "attempts=" .. attempts .. " healthy=" .. healthy .. " added=" .. added)
  end}
end)
"#,
    );
    open(&tm, &pane, "writer");
    tm.shows(&pane, "attempts=1 healthy=missing r0 added=waiting");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "attempts=1 healthy=present r1 added=ready r1");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
}

#[test]
fn the_first_loaded_region_is_selected_and_watches_are_bounded_by_view() {
    let (_orb, tm, pane) = launch(
        r#"
local db = orb.storage.workspace
orb.view.define("board", function()
  local buf = orb.buf.get_or_create("cards", {editable=false})
  assert(not orb.storage.daemon.watch("other", function() end))
  assert(not db.watch("", function() end))
  assert(not db.watch("bad", true))
  local count, stops, message = 0, {}, ""
  for n=1,8 do
    stops[n] = assert(db.watch("key" .. n, function(_, meta)
      assert(meta.status == "missing" and meta.fresh)
      count = count + 1
    end))
  end
  orb.keymap.set("a",function(ctx)
    local extra, err = db.watch("extra", function() end)
    assert(not extra and err)
    stops[1]()
    assert(db.watch("extra", function() message = "replacement arrived" end))
    message = "waiting"
  end,{buffer=buf,desc="Replace one watch"})
  return buf,{regions=function(c)
    if count == 0 then
      local v, loading = db.get("key1")
      assert(v == nil and loading.status == "loading" and not loading.fresh)
      return
    end
    local selected = c:region("first",1,1,c.width,1)
    c:text(1,1,"seen=" .. count .. " selected=" .. tostring(selected) .. " " .. message)
  end}
end)
"#,
    );
    open(&tm, &pane, "reader");
    tm.shows(&pane, "seen=8 selected=true");
    tm.keys(&pane, &["a"]);
    tm.shows(&pane, "seen=8 selected=true replacement arrived");
}
