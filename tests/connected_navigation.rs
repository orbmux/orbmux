//! Committed opens between independent Lua dashboards on a private tmux server.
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

const EXPLORER: &str = r#"
orb.ui.dashboard("home", function()
  local buf = orb.buf.get_or_create("explorer", {editable=false})
  orb.keymap.set("j", function(ctx)
    if ctx.selected == "laptop/main" then return "devbox/main" end
    return "laptop/main"
  end, {buffer=buf})
  return buf, {threads=true, filter=true, regions=function(c, rows, query)
    c:text(1, 1, "Explorer [" .. query .. "]")
    for i, t in ipairs(rows) do
      local selected = c:thread(i, i + 1, 1, c.width, 1)
      c:text(i + 1, 1, (selected and "> " or "  ") .. t.execution_host .. "/" .. t.thread_id)
    end
  end}
end)
"#;

const READER: &str = r#"
orb.ui.dashboard("preview", function()
  return orb.buf.get_or_create("preview", {editable=false, text="Reader available"})
end)
"#;

fn setup() -> (Orb, Orb, Tmux, String) {
    let mut laptop = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&laptop, &dev);
    dev.start();
    laptop.start();
    laptop.run(&["say", "Message snapshots"]);
    dev.run(&["say", "Permission scope"]);
    native::until(
        || laptop.run(&["status"]),
        |s| s["summary"]["status"] == "turn_finished",
    );
    native::until(
        || dev.run(&["status"]),
        |s| s["summary"]["pending_request"]["kind"] == "question",
    );
    fs::write(
        laptop.dir.join("workspaces.json"),
        r#"{"Local":["laptop/main"]}"#,
    )
    .unwrap();
    let config = plug::config(&laptop.dir);
    fs::write(config.join("plugin/explorer.lua"), EXPLORER).unwrap();
    fs::write(config.join("plugin/reader.lua"), READER).unwrap();
    fs::write(config.join("plugin/links.lua"), "").unwrap();
    fs::write(
        config.join("init.lua"),
        r#"
local plug = require("plug")
plug.layout({columns={
  {name="explorer", plugin="explorer.lua", view="home", size=40},
  {name="conversation", plugin="reader.lua", view="preview"},
}, keys={["<prefix>U"]="unpin"}})
plug.connect({script="links.lua", reader="conversation"})
"#,
    )
    .unwrap();
    let tm = plug::client(&laptop, &laptop.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    let pane = tm.dashboard(&laptop, &[]);
    tm.shows(&pane, "Reader available");
    tm.shows(&pane, "> laptop/main");
    tm.shows(&pane, "devbox/main");
    (laptop, dev, tm, pane)
}

#[test]
fn enter_pairs_the_following_reader_and_composer_and_respects_a_pin() {
    let (laptop, dev, tm, pane) = setup();
    tm.keys(&pane, &["/saved", "Enter"]);
    tm.shows(&pane, "Explorer [saved]");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "▶ Pane 2 · conversation");
    tm.shows(&pane, "One more.");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.command(&pane, "Window pin");
    tm.shows(&pane, "conversation · pinned");
    tm.command(&pane, "Window focus explorer");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> devbox/main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question on devbox");
    let pinned = tm.capture(&pane);
    for label in ["▶ Pane 1 · explorer", "One more.", "Local draft"] {
        assert!(pinned.contains(label), "{pinned}");
    }
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> devbox/main");
    tm.command(&pane, "Window focus conversation");
    tm.keys(&pane, &["C-a", "U", "BSpace"]);
    tm.shows(&pane, "▶ Pane 1 · explorer");
    tm.shows(&pane, "Reader available");

    // Both hosts use the thread ID main. The parked reply belongs only to laptop.
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "▶ Pane 2 · conversation");
    tm.shows(&pane, "Question on devbox");
    let remote = tm.capture(&pane);
    assert!(
        !remote.contains("Local draft") && !remote.contains("private reply"),
        "{remote}"
    );
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "▶ Pane 1 · explorer");
    tm.shows(&pane, "Explorer [saved]");
    tm.shows(&pane, "> devbox/main");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> laptop/main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Local draft");
    tm.keys(&pane, &["i", " kept"]);
    tm.shows(&pane, "› private reply kept");
    assert_eq!(
        laptop.run(&["status"])["turns"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        dev.run(&["status"])["summary"]["pending_request"]["kind"],
        "question"
    );
}

#[test]
fn enter_leaves_an_active_composer_with_its_original_thread() {
    let (_laptop, _dev, tm, pane) = setup();
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "▶ Pane 2 · conversation");
    tm.keys(&pane, &["i", "private input"]);
    tm.shows(&pane, "› private input");
    tm.keys(&pane, &["C-a", "Left", "j"]);
    tm.shows(&pane, "> devbox/main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question on devbox");
    let frame = tm.capture(&pane);
    for label in ["▶ Pane 1 · explorer", "One more.", "› private input"] {
        assert!(frame.contains(label), "{frame}");
    }
    tm.keys(&pane, &["BSpace", "C-a", "Right", "BSpace", "!"]);
    tm.shows(&pane, "› private inpu!");
    tm.shows(&pane, "> devbox/main");
}

#[test]
fn replacing_the_reader_returns_to_the_latest_explorer_even_after_renumbering() {
    let (_laptop, _dev, tm, pane) = setup();
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "▶ Pane 2 · conversation");
    tm.keys(&pane, &["i", "saved reply", "F5"]);
    tm.shows(&pane, "Local draft");

    tm.command(&pane, "Window focus explorer");
    tm.command(&pane, "Window split");
    tm.shows(&pane, "▶ Pane 2");
    tm.keys(&pane, &["/second", "Enter"]);
    tm.shows(&pane, "Explorer [second]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> devbox/main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "▶ Pane 3 · conversation");
    tm.shows(&pane, "Question on devbox");
    assert!(!tm.capture(&pane).contains("Local draft"));

    // Drop the first explorer. The second explorer used to be pane 2,
    // which now belongs to the reader.
    tm.command(&pane, "Window focus explorer");
    tm.command(&pane, "Window close");
    tm.shows(&pane, "Close pane?");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Pane 2 · conversation");
    tm.command(&pane, "Window focus conversation");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "▶ Pane 1");
    tm.shows(&pane, "Reader available");
    tm.shows(&pane, "Explorer [second]");
    tm.shows(&pane, "> devbox/main");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> laptop/main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Local draft");
    tm.keys(&pane, &["i", " kept"]);
    tm.shows(&pane, "› saved reply kept");
}

#[test]
fn out_of_scope_reader_stays_in_its_workspace_and_the_explorer_opens_locally() {
    let (_laptop, _dev, tm, pane) = setup();
    tm.keys(&pane, &["C-a", "Right", "C-a", "w"]);
    tm.shows(&pane, "[2] Local");
    tm.keys(&pane, &["2"]);
    tm.shows(&pane, "Reader available");
    tm.command(&pane, "Window focus explorer");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> devbox/main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question on devbox");
    let frame = tm.capture(&pane);
    assert!(
        frame.contains("▶ Pane 1 · explorer") && frame.contains("Reader available"),
        "{frame}"
    );
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> devbox/main");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> laptop/main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "▶ Pane 2 · conversation");
    tm.shows(&pane, "One more.");
}
