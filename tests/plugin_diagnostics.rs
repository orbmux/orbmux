//! Verify the focused handler and private diagnostic boundaries in real clients.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
};
use tmux::Tmux;

// The registration site is on line 4 and its handler definition is on line 1.
fn board(name: &str) -> String {
    r#"local function mark(cursor) return "NAME " .. cursor.line end
orb.view.define("NAME", function()
  local buf = orb.buf.get_or_create("NAME", {text="NAME note"})
  orb.keymap.set("!", mark, {buffer=buf, desc="Mark NAME"})
  return buf, {}
end)
orb.command("NAME", function() orb.view.show("NAME") end)
"#
    .replace("NAME", name)
}

fn boards() -> (Orb, Tmux, String, PathBuf) {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    let scripts = config.join("local boards/plugin");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(
        config.join("init.lua"),
        r#"require('plug').setup({{dir="local boards", name="boards"}})"#,
    )
    .unwrap();
    fs::write(scripts.join("left.lua"), board("Left")).unwrap();
    fs::write(scripts.join("right.lua"), board("Right")).unwrap();
    let (tm, pane) = approve_with_recording_editor(&orb);
    tm.command(&pane, "Left");
    tm.shows(&pane, "Left note");
    (orb, tm, pane, scripts)
}

fn approve_with_recording_editor(orb: &Orb) -> (Tmux, String) {
    let editor = orb.dir.join("nvim");
    fs::write(
        &editor,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$HOME/jumps\"\n",
    )
    .unwrap();
    fs::set_permissions(&editor, fs::Permissions::from_mode(0o700)).unwrap();
    let tm = plug::client(orb, &orb.dir);
    tm.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        &format!("'{}' --clean", editor.display()),
    ]);
    let pane = tm.dashboard(orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    (tm, pane)
}

#[test]
fn trace_example_jumps_to_the_mapping_filters_warnings_and_recovers_from_a_bad_edit() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    let scripts = config.join("diagnostics/plugin");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({{dir="diagnostics"}})"#,
    )
    .unwrap();
    let example = include_str!("../examples/diagnostics.orbmux/plugin/diagnostics.lua");
    let script = scripts.join("diagnostics.lua");
    fs::write(&script, example).unwrap();
    let (tm, pane) = approve_with_recording_editor(&orb);
    tm.command(&pane, "Trace");
    tm.shows(&pane, "> Plan");
    tm.command(&pane, "Inspect");
    let line = example
        .lines()
        .position(|row| row.contains(r#"orb.keymap.set("j","#))
        .unwrap()
        + 1;
    let location = format!("plugin/diagnostics.lua:{line}");
    tm.shows(&pane, &location);
    let draw = example
        .lines()
        .position(|row| row.starts_with("local function draw("))
        .unwrap()
        + 1;
    tm.shows(
        &pane,
        &format!("draw · plugin/diagnostics.lua:{draw} (definition)"),
    );
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Returned from editor");
    let jumps = orb.dir.join("jumps");
    let expected = format!("--clean\n+{line}\n{}\n", script.display());
    assert_eq!(fs::read_to_string(&jumps).unwrap(), expected);
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "> Plan");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Build");
    tm.keys(&pane, &["j"]);
    tm.command(
        &pane,
        "Messages plugin=diagnostics level=warn source=diagnostics.lua",
    );
    tm.shows(&pane, "No more rows");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains("Selected Build") && !frame.contains("Board opened"),
        "{frame}"
    );
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "> Build");

    fs::write(&script, "local =").unwrap();
    tm.command(&pane, "Plug reload diagnostics");
    tm.shows(&pane, "Reload failed · diagnostics");
    tm.command(
        &pane,
        "Messages plugin=diagnostics level=error source=reload",
    );
    tm.shows(&pane, "Messages");
    tm.shows(&pane, "Reload failed");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "> Build");
    tm.keys(&pane, &["k"]);
    tm.shows(&pane, "> Plan");

    // Keep diagnostics.lua unchanged while a sibling file replaces the VM.
    // The other pane shows exactly when the watched reload has committed.
    fs::write(&script, example).unwrap();
    let sibling = scripts.join("sibling.lua");
    fs::write(&sibling, board("Sibling")).unwrap();
    tm.command(&pane, "Plug reload diagnostics");
    tm.shows(&pane, "Reloaded · diagnostics");
    tm.command(&pane, "Plug dev diagnostics");
    tm.shows(&pane, "Watching · diagnostics");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Sibling");
    tm.shows(&pane, "Sibling note");
    tm.keys(&pane, &["C-b", "\""]);
    tm.shows(&pane, "▶ Pane 2");
    tm.command(&pane, "Trace");
    tm.shows(&pane, "> Plan");
    tm.command(&pane, "Inspect");
    tm.shows(&pane, &location);
    fs::write(
        &sibling,
        board("Sibling").replace("Mark Sibling", "New binding"),
    )
    .unwrap();
    tm.shows(&pane, "New binding");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Source unavailable");
    assert_eq!(fs::read_to_string(&jumps).unwrap(), expected);
}

#[test]
fn inspect_follows_the_focused_local_mapping_and_its_replacement() {
    let (orb, tm, pane, scripts) = boards();
    let jumps = orb.dir.join("jumps");
    tm.keys(&pane, &["!", "C-b", "%"]);
    tm.shows(&pane, "Left Left note");
    tm.shows(&pane, "▶ Pane 2");
    tm.command(&pane, "Right");
    tm.shows(&pane, "Right note");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "Right Right note");
    tm.command(&pane, "Inspect");
    tm.shows(&pane, "plugin/right.lua:4");
    tm.shows(&pane, "boards");
    let frame = tm.capture(&pane);
    assert!(
        frame
            .lines()
            .any(|row| row.contains('!') && row.contains("plugin/right.lua:4")),
        "{frame}"
    );
    assert!(!jumps.exists());
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Returned from editor");
    let right = scripts.join("right.lua");
    let mut expected = format!("--clean\n+4\n{}\n", right.display());
    assert_eq!(fs::read_to_string(&jumps).unwrap(), expected);
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Right Right note");
    tm.keys(&pane, &["C-b", "Left"]);
    tm.shows(&pane, "▶ Pane 1");
    tm.command(&pane, "Inspect");
    tm.shows(&pane, "plugin/left.lua:4");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Returned from editor");
    let left = scripts.join("left.lua");
    expected.push_str(&format!("--clean\n+4\n{}\n", left.display()));
    assert_eq!(fs::read_to_string(&jumps).unwrap(), expected);
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Left Left note");

    // The existing buffer survives but a successful reload moves its mapping.
    let changed = board("Left").replace("return \"Left ", "return \"Revised ");
    fs::write(&left, format!("-- extra line\n{changed}")).unwrap();
    tm.command(&pane, "Plug reload boards");
    tm.shows(&pane, "Reloaded · boards");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "Revised Left Left note");
    tm.command(&pane, "Inspect");
    tm.shows(&pane, "plugin/left.lua:5");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Returned from editor");
    expected.push_str(&format!("--clean\n+5\n{}\n", left.display()));
    assert_eq!(fs::read_to_string(&jumps).unwrap(), expected);
    tm.keys(&pane, &["Escape"]);
    fs::write(&left, "local =").unwrap();
    tm.command(&pane, "Plug reload boards");
    tm.shows(&pane, "Reload failed · boards");
    tm.command(&pane, "Messages plugin=boards level=error source=reload");
    tm.shows(&pane, "Messages");
    tm.shows(&pane, "Reload failed");
    assert!(!tm.capture(&pane).contains("Reloaded"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Revised Left Left note");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "Revised Revised Left Left note");
}

#[test]
fn a_retargeted_source_cannot_launch_an_editor_or_break_the_open_view() {
    let (orb, tm, pane, scripts) = boards();
    tm.command(&pane, "Inspect");
    tm.shows(&pane, "plugin/left.lua:4");
    let left = scripts.join("left.lua");
    let outside = orb.dir.join("outside.lua");
    fs::rename(&left, &outside).unwrap();
    symlink(&outside, &left).unwrap();
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Source unavailable");
    tm.shows(&pane, ":Inspect");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Left note");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "Left Left note");
    assert!(!orb.dir.join("jumps").exists());
    assert_eq!(fs::read_to_string(outside).unwrap(), board("Left"));
}

#[test]
fn builtin_conflicts_are_visible_in_a_narrow_client() {
    let mut orb = Orb::new();
    orb.start();
    fs::write(
        plug::config(&orb.dir).join("plugin/clash.lua"),
        r#"
        orb.command("Inspect", function() error("shadowed") end)
        orb.command("Messages", function() error("shadowed") end)
        "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.run(&["resize-window", "-t", &pane, "-x", "55", "-y", "24"]);
    tm.command(&pane, "Plug health");
    for name in ["Inspect", "Messages"] {
        tm.shows(
            &pane,
            &format!(":{name}: built-in takes priority over clash.lua"),
        );
    }
    tm.keys(&pane, &["q", ":Ins", "Tab", "Enter"]);
    tm.shows(&pane, "Inspect");
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "Messages plugin=clash.lua");
    tm.shows(&pane, "No matching messages");
    assert!(!tm.capture(&pane).contains("shadowed"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
}

#[test]
fn private_errors_are_redacted_and_a_burst_preserves_other_owners_filtered_logs() {
    let mut orb = Orb::new();
    orb.start();
    let marker = "HIDDEN-EXCERPT-70";
    orb.run(&["say", marker]);
    let config = plug::config(&orb.dir);
    fs::create_dir_all(config.join("lua")).unwrap();
    fs::write(
        config.join("lua/notes.lua"),
        r#"return function(text)
          orb.log.warn(text)
          orb.log.info("other severity")
        end"#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/report.lua"),
        r#"
        local notes = require("notes")
        orb.command("Report", function()
          notes("report survived")
          orb.log.warn("other source")
          orb.ui.threads({title="Report complete", filter=function() return true end})
        end)
        "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/noise.lua"),
        r#"
        local notes = require("notes")
        orb.command("Flood", function()
          orb.log.error("expired row")
          for n = 1, 100 do orb.log.debug("burst " .. n) end
          notes("other owner")
          orb.ui.threads({title="Flood complete", filter=function() return true end})
        end)
        "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/private.lua"),
        r#"
        local saved
        orb.command("Watch", function()
          local buf = orb.buf.get_or_create("protected", {editable=false})
          orb.view.open(buf, {threads=true, regions=function(c, threads)
            saved = threads[1].last_user_message
            if saved then orb.log.info(saved) end
            c:text(1, 1, saved and "Excerpt received" or "Awaiting grant")
          end})
        end)
        orb.command("FailLater", function()
          orb.log.error(saved)
          error("plugin/forged.lua:9: " .. saved)
        end)
        "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Report");
    tm.shows(&pane, "Report complete");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Watch");
    tm.shows(&pane, "Awaiting grant");
    tm.command(&pane, "Plug previews private.lua");
    tm.shows(&pane, "Allow conversation excerpts");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Excerpt received");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "FailLater");
    tm.shows(&pane, "details hidden");
    assert!(!tm.capture(&pane).contains(marker));
    tm.command(&pane, "Flood");
    tm.shows(&pane, "Flood complete");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Messages plugin=private.lua");
    tm.shows(&pane, "Private callback failed");
    let private = tm.capture(&pane);
    assert!(
        !private.contains(marker) && !private.contains("forged.lua"),
        "{private}"
    );
    tm.keys(&pane, &["Escape"]);
    tm.run(&["resize-window", "-t", &pane, "-x", "55", "-y", "24"]);
    tm.command(
        &pane,
        "Messages plugin=report.lua level=warn source=notes.lua",
    );
    tm.shows(&pane, "report survived");
    let report = tm.capture(&pane);
    for other in [
        marker,
        "other severity",
        "other source",
        "other owner",
        "burst ",
    ] {
        assert!(!report.contains(other), "{report}");
    }
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "Messages plugin=noise.lua level=debug");
    tm.shows(&pane, "burst 100");
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "Messages plugin=noise.lua level=error");
    tm.shows(&pane, "No matching messages");
    let another = tm.dashboard(&orb, &[]);
    tm.shows(&another, "[0] default");
    tm.command(&another, "Messages plugin=report.lua");
    tm.shows(&another, "No matching messages");
}
