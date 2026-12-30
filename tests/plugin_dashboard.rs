//! A user-selected Lua root in the interactive client.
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

const HOME: &str = r#"
local mounted = false
orb.ui.dashboard("home", function()
  mounted = true
  local buf = orb.buf.get_or_create("home", {editable=false, text="Local home"})
  return buf
end)
orb.command("Probe", function()
  orb.ui.threads({title=mounted and "Mounted" or "Skipped", filter=function() return true end})
end)
"#;

const CHOICE: &str = r#"require("plug").dashboard({plugin="home.lua", view="home"})"#;
const BROKEN: &str = r#"orb.ui.dashboard("home", function() error("BROKEN") end)"#;

#[test]
fn direct_reader_and_clean_mode_bypass_the_selected_dashboard() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(config.join("init.lua"), CHOICE).unwrap();
    fs::write(config.join("plugin/home.lua"), HOME).unwrap();
    let tm = plug::client(&orb, &orb.dir);

    let direct = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&direct, "Write a prompt");
    tm.command(&direct, "Probe");
    tm.shows(&direct, "Skipped");

    let clean = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&clean, "n new thread");
    tm.command(&clean, "Probe");
    tm.shows(&clean, "Clean mode");

    let normal = tm.dashboard(&orb, &[]);
    tm.shows(&normal, "Local home");
    tm.command(&normal, "Probe");
    tm.shows(&normal, "Mounted");
    tm.keys(&normal, &["q"]);
    tm.shows(&normal, "Local home");
    assert!(!tm.capture(&normal).contains("n new thread"));
    tm.keys(&normal, &["q"]);
    native::until(
        || tm.run(&["list-panes", "-a", "-F", "#{pane_id}"]),
        |ids| !ids.lines().any(|id| id == normal),
    );
}

#[test]
fn dashboard_from_a_local_directory_requires_approval_and_can_recover_in_place() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&[
        "park",
        "private unsubmitted title",
        "--session",
        "devbox/default",
        "--name",
        "draft",
    ]);
    let config = plug::config(&orb.dir);
    fs::create_dir_all(config.join("inbox/plugin")).unwrap();
    fs::write(config.join("inbox/plugin/dashboard.lua"), HOME).unwrap();
    fs::write(
        config.join("init.lua"),
        r#"
        local plug = require("plug")
        plug.setup({{dir="inbox", name="custom"}})
        plug.dashboard({plugin="custom", view="home"})
        "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, ":Plug reload");
    tm.shows(&pane, "--clean");
    let blocked = tm.capture(&pane);
    assert!(blocked.contains("custom"), "{blocked}");
    assert!(!blocked.contains("Local home") && !blocked.contains("n new thread"));
    assert!(!blocked.contains("private unsubmitted title"), "{blocked}");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Local home");
    let fresh = tm.dashboard(&orb, &[]);
    tm.shows(&fresh, "Local home");
}

fn inbox(placement: &str) -> (Orb, tmux::Tmux, String) {
    let mut orb = Orb::new();
    orb.start();
    fs::write(
        orb.dir.join("workspaces.json"),
        r#"{"Empty":[],"Studio":["devbox/default"]}"#,
    )
    .unwrap();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        format!(
            r#"{CHOICE}
            require("plug").place({{["peek.lua"]="{placement}"}})"#
        ),
    )
    .unwrap();
    fs::write(
        config.join("plugin/peek.lua"),
        r#"
        orb.command("Peek", function()
          local buf = orb.buf.get_or_create("peek", {editable=false, text="Detached preview"})
          orb.keymap.set("j", function() return "next" end, {buffer=buf, desc="Next excerpt"})
          orb.view.open(buf, {threads=true, regions=function(c, threads)
            c:thread(1, 1, 1, c.width, 1)
            c:text(1, 1, "Peek " .. (threads[1].last_user_message or "metadata only"))
            if c:region("next", 2, 1, c.width, 1) then c:text(2, 1, "Second row") end
          end})
        end)
        "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/home.lua"),
        r#"
        orb.ui.dashboard("home", function()
          local buf = orb.buf.get_or_create("scope", {editable=false})
          orb.keymap.set("j", function(ctx)
            for i, item in ipairs(ctx.regions) do
              if ctx.selected == item.id then return ctx.regions[i % #ctx.regions + 1].id end
            end
          end, {buffer=buf})
          local function draw(c, threads, query)
            c:text(1, 1, "Inbox [" .. query .. "]")
            local active = c:region("count", 2, 1, c.width, 1)
            c:text(2, 1, (active and "> " or "  ") .. "Visible " .. #threads)
            for i, t in ipairs(threads) do
              active = c:thread(i, i + 2, 1, c.width, 1)
              c:text(i + 2, 1, (active and "> " or "  ") .. t.workspace_name .. " / " .. t.thread_name)
            end
          end
          return buf, {regions=draw, threads=true, filter=true}
        end)
        "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Studio / default");
    (orb, tm, pane)
}

#[test]
fn dashboard_splits_keep_filters_and_workspace_data_local_to_each_window() {
    let (_orb, tm, pane) = inbox("current");
    tm.keys(&pane, &["/left", "Enter"]);
    tm.shows(&pane, "Inbox [left]");
    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "Inbox []");
    tm.keys(&pane, &["/right", "Enter"]);
    tm.shows(&pane, "Inbox [right]");
    tm.shows(&pane, "Inbox [left]");

    tm.keys(&pane, &["C-b", "w"]);
    tm.shows(&pane, "[2] Empty");
    tm.keys(&pane, &["2"]);
    tm.shows(&pane, "Visible 0");
    tm.shows(&pane, "Visible 1");
    tm.keys(&pane, &["C-b", "z"]);
    tm.shows(&pane, "▶ Pane 2 · zoom");
    tm.shows(&pane, "Visible 0");
    assert!(!tm.capture(&pane).contains("Studio / default"));
    tm.keys(&pane, &["C-b", "x", "y"]);
    tm.shows(&pane, "Inbox [left]");
    tm.shows(&pane, "Studio / default");
    tm.keys(&pane, &["/", "C-u", "kept", "Enter"]);
    tm.shows(&pane, "Inbox [kept]");
    assert!(!tm.capture(&pane).contains("Pane 2"));
}

#[test]
fn broken_factory_reload_preserves_the_original_filter_selection_and_callbacks() {
    let (orb, tm, pane) = inbox("current");
    let script = plug::config(&orb.dir).join("plugin/home.lua");
    tm.keys(&pane, &["/hello", "Enter"]);
    tm.shows(&pane, "Inbox [hello]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Studio / default");
    fs::write(&script, BROKEN).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "BROKEN");
    tm.shows(&pane, "Inbox [hello]");
    tm.shows(&pane, "> Studio / default");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Visible 1");

    // A fresh client has no last working view and must offer recovery.
    let startup = tm.dashboard(&orb, &[]);
    tm.shows(&startup, "BROKEN");
    tm.shows(&startup, ":Plug reload");
    assert!(!tm.capture(&startup).contains("n new thread"));

    fs::write(&script, HOME).unwrap();
    for client in [&pane, &startup] {
        tm.command(client, "Plug reload");
        tm.shows(client, "Local home");
    }
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn failed_dashboard_reload_detaches_the_split_with_preview_access() {
    let (orb, tm, pane) = inbox("split");
    orb.run(&["say", "Private excerpt"]);
    tm.keys(&pane, &["/saved", "Enter"]);
    tm.shows(&pane, "Inbox [saved]");
    tm.command(&pane, "Plug previews peek.lua");
    tm.shows(&pane, "Allow conversation excerpts");
    tm.keys(&pane, &["y"]);
    tm.command(&pane, "Peek");
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "Peek Private excerpt");
    tm.shows(&pane, "j Next excerpt");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Second row");

    tm.keys(&pane, &["C-b", "Up"]);
    tm.shows(&pane, "▶ Pane 1");
    fs::write(plug::config(&orb.dir).join("plugin/home.lua"), BROKEN).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "BROKEN");
    let frame = tm.capture(&pane);
    assert!(!frame.contains("Private excerpt"), "{frame}");
    assert!(!frame.contains("Next excerpt"), "{frame}");
    assert!(frame.contains("Detached preview"), "{frame}");
    assert!(frame.contains("Inbox [saved]"), "{frame}");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Studio / default");
}

#[test]
fn popup_command_keeps_the_filtered_dashboard_visible_behind_it() {
    let (_orb, tm, pane) = inbox("popup");
    tm.keys(&pane, &["/saved", "Enter"]);
    tm.shows(&pane, "Inbox [saved]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Studio / default");
    tm.command(&pane, "Peek");
    tm.shows(&pane, "Peek metadata only");
    let frame = tm.capture(&pane);
    assert!(frame.contains('┌'), "{frame}");
    assert!(frame.contains("Inbox [saved]"), "{frame}");
    tm.keys(&pane, &["q"]);
    native::until(
        || tm.capture(&pane),
        |frame| frame.contains("> Studio / default") && !frame.contains("Peek metadata only"),
    );
}

#[test]
fn thread_new_uses_the_bound_session_and_removing_the_choice_restores_the_list() {
    let (orb, tm, pane) = inbox("current");
    let init = plug::config(&orb.dir).join("init.lua");
    tm.keys(&pane, &["/work", "Enter"]);
    tm.shows(&pane, "Inbox [work]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Studio / default");
    tm.command(&pane, "ThreadNew");
    tm.shows(&pane, "New thread / default");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Inbox [work]");
    tm.shows(&pane, "> Studio / default");

    fs::write(&init, "").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Active sessions");
    assert!(!tm.capture(&pane).contains("Inbox"));
    fs::write(&init, CHOICE).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Inbox []");
    assert!(!tm.capture(&pane).contains("Active sessions"));
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}
