//! Real tmux hosts the client, while Orbmux owns the plugin layout.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;
use unicode_width::UnicodeWidthStr;

fn place(orb: &Orb, rules: &str) {
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        format!(r#"require("plug").place({{{rules}}})"#),
    )
    .unwrap();
}

fn setup(rules: &str) -> (Orb, Tmux) {
    let mut orb = Orb::new();
    orb.start();
    let scripts = plug::config(&orb.dir).join("plugin");
    fs::write(
        scripts.join("scratch.lua"),
        include_str!("../examples/scratch.orbmux/plugin/scratch.lua"),
    )
    .unwrap();
    fs::write(
        scripts.join("worklog.lua"),
        include_str!("../examples/worklog.orbmux/plugin/worklog.lua"),
    )
    .unwrap();
    place(&orb, rules);
    let tm = plug::client(&orb, &orb.dir);
    (orb, tm)
}

fn only_tmux_pane(tm: &Tmux, pane: &str) {
    assert_eq!(
        tm.run(&["list-panes", "-t", pane, "-F", "#{pane_id}"]),
        pane
    );
}

#[test]
fn scratch_follows_new_rules_on_reopen_and_keeps_history_and_the_parked_reply() {
    let (orb, tm) = setup("['scratch.lua']='current'");
    orb.run(&["say", "Open command session"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "t Toggle task");
    tm.keys(&pane, &["i", "review patch", "Escape"]);
    tm.shows(&pane, "review patch");
    tm.shows(&pane, "NORMAL");
    place(&orb, "['scratch.lua']='split'");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    let current = tm.capture(&pane);
    assert!(!current.contains("Pane 2") && !current.contains('┌'));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "private reply");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "review patch");
    let split = tm.capture(&pane);
    assert!(split.lines().next().unwrap().starts_with("  Pane 1"));
    assert!(
        split
            .lines()
            .skip(1)
            .any(|line| line.starts_with("▶ Pane 2"))
    );
    only_tmux_pane(&tm, &pane);
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "[ ] review patch");
    tm.keys(&pane, &["q", "i", " kept"]);
    tm.shows(&pane, "› private reply kept");
    assert!(!tm.capture(&pane).contains("Pane 2"));
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "Local draft");
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        include_str!("../examples/placement/init.lua"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "┌");
    tm.shows(&pane, "[ ] review patch");
    only_tmux_pane(&tm, &pane);
    tm.keys(&pane, &["u", "0", "i", "next ", "Escape"]);
    tm.shows(&pane, "next review patch");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["q", "i", " safe"]);
    tm.shows(&pane, "› private reply kept safe");
    assert!(!tm.capture(&pane).contains('┌'));
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn worklog_vsplit_preserves_the_original_scratch_mapping_and_focus() {
    let (orb, tm) = setup("['worklog.lua']='vsplit'");
    tm.run(&["set", "-g", "prefix", "C-a"]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "t Toggle task");
    tm.keys(&pane, &["i", "original", "Escape"]);
    tm.shows(&pane, "original");
    tm.shows(&pane, "NORMAL");
    tm.command(&pane, "Worklog");
    tm.shows_row(&pane, "Worklog 0 working 0 waiting");
    let split = tm.capture(&pane);
    assert!(split.lines().next().unwrap().contains("│▶ Pane 2"));
    assert!(split.contains("original"));
    only_tmux_pane(&tm, &pane);
    orb.run(&["say", "Count this request in the split"]);
    tm.shows_row(&pane, "Worklog 0 working 1 waiting");
    tm.keys(&pane, &["C-a", "z"]);
    tm.shows(&pane, "▶ Pane 2 · zoom");
    tm.shows(&pane, "Agents");
    tm.keys(&pane, &["i", "side note", "Escape"]);
    tm.shows(&pane, "side note");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["C-a", "z", "C-a", "Left", "t"]);
    tm.shows(&pane, "[ ] original");
    tm.shows_row(&pane, "Worklog 0 working 1 waiting");
    tm.keys(&pane, &["C-a", "Right", "!"]);
    tm.shows(&pane, "! side note");
    tm.keys(&pane, &["q", "t"]);
    tm.shows(&pane, "[x] original");
    assert!(!tm.capture(&pane).contains("Pane 2"));
    let status = orb.run(&["status"]);
    assert_eq!(status["turns"].as_array().unwrap().len(), 1);
    assert!(!status["summary"]["pending_request"].is_null());
}

#[test]
fn popup_input_and_cursor_stay_inside_the_right_hand_pane() {
    let (orb, tm) = setup("['worklog.lua']='popup'");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "24"]);
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "t Toggle task");
    tm.keys(&pane, &["i", "left stays visible", "Escape"]);
    tm.shows(&pane, "left stays visible");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["C-b", "%"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.command(&pane, "Worklog");
    tm.shows_row(&pane, "Worklog 0 working 0 waiting");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "INSERT");
    tm.run(&[
        "send-keys",
        "-t",
        &pane,
        "-l",
        "\x1b[200~q:ThreadNew界\x1b[201~",
    ]);
    tm.shows(&pane, "q:ThreadNew界");
    let frame = tm.capture(&pane);
    let border = frame.lines().find(|line| line.contains('┌')).unwrap();
    let (before, inside) = border.split_once('┌').unwrap();
    assert!(before.width() > 60 && inside.contains('┐'));
    let (row, line) = frame
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains("q:ThreadNew界"))
        .unwrap();
    let expected = line.split_once("q:ThreadNew界").unwrap().0.width() + "q:ThreadNew界".width();
    assert_eq!(
        tm.run(&[
            "display-message",
            "-p",
            "-t",
            &pane,
            "#{cursor_x},#{cursor_y}"
        ]),
        format!("{expected},{row}")
    );
    assert!(frame.contains("left stays visible"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "! Flag line");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "! q:ThreadNew界");
    tm.keys(&pane, &["q", "n", "new draft"]);
    tm.shows(&pane, "new draft");
    tm.shows(&pane, "left stays visible");
    assert!(!tm.capture(&pane).contains('┌'));
    only_tmux_pane(&tm, &pane);
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn deferred_plugin_uses_its_installed_alias_instead_of_the_script_filename() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::create_dir_all(config.join("notes.orbmux/plugin")).unwrap();
    fs::write(
        config.join("notes.orbmux/plugin/scratch.lua"),
        include_str!("../examples/scratch.orbmux/plugin/scratch.lua"),
    )
    .unwrap();
    fs::write(
        config.join("init.lua"),
        r#"
        local plug = require("plug")
        plug.setup({{dir="notes.orbmux", name="journal", cmd="Scratch"}})
        plug.place({journal="popup", ["scratch.lua"]="split"})
        "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "notes · journal");
    tm.shows(&pane, "┌");
    assert!(!tm.capture(&pane).contains("Pane 2"));
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "[ ]");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    only_tmux_pane(&tm, &pane);
}

#[test]
fn offline_help_shows_the_user_configuration_in_clean_mode() {
    let (orb, tm) = setup("");
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help placement");
    tm.shows(&pane, "examples/placement/init.lua");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, r#"require("plug").place({"#);
    tm.shows(&pane, r#"["scratch.lua"] = "popup""#);
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
}

#[test]
fn split_falls_back_to_current_when_pane_keys_are_disabled() {
    let (orb, tm) = setup("['scratch.lua']='split'");
    tm.run(&["set", "-g", "prefix", "None"]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "t Toggle task");
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "[ ]");
    assert!(!tm.capture(&pane).contains("Pane 2"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
}

#[test]
fn split_via_second_prefix_restores_zoom_and_focus_after_reload() {
    let (orb, tm) = setup("['scratch.lua']='split'");
    fs::write(
        plug::config(&orb.dir).join("plugin/scratch.lua"),
        concat!(
            include_str!("../examples/scratch.orbmux/plugin/scratch.lua"),
            "\norb.keymap.set('<prefix>S', '<cmd>Scratch<cr>', { desc = 'Take notes' })\n"
        ),
    )
    .unwrap();
    tm.run(&["set", "-g", "prefix", "None"]);
    tm.run(&["set", "-g", "prefix2", "C-a"]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["C-a", "%", "C-a", "z"]);
    tm.shows(&pane, "▶ Pane 2 · zoom");
    tm.keys(&pane, &["C-a", "S"]);
    tm.shows(&pane, "▶ Pane 3");
    tm.shows(&pane, "t Toggle task");
    tm.keys(&pane, &["i", "keep after reload", "Escape"]);
    tm.shows(&pane, "keep after reload");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "▶ Pane 2 · zoom");
    tm.keys(&pane, &["C-a", "z"]);
    tm.shows(&pane, "Pane 1");
    assert!(!tm.capture(&pane).contains("Pane 3"));
    tm.command(&pane, "Plug buffers");
    tm.shows(&pane, "notes · scratch.lua");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "keep after reload");
    tm.shows(&pane, "detached");
    assert!(!tm.capture(&pane).contains("Pane 3"));
    only_tmux_pane(&tm, &pane);
}

#[test]
fn cramped_splits_and_popups_keep_the_editor_usable_through_resize() {
    let (orb, tm) = setup("['scratch.lua']='vsplit', ['worklog.lua']='popup'");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "49", "-y", "14"]);
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "notes · scratch.lua");
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "[ ]");
    assert!(!tm.capture(&pane).contains("Pane 2"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Worklog");
    tm.shows(&pane, "┌");
    tm.shows_row(&pane, "Worklog 0 working 0 waiting");
    tm.keys(&pane, &["i", "save"]);
    tm.shows(&pane, "save");
    tm.run(&["resize-window", "-t", &pane, "-x", "20", "-y", "7"]);
    tm.keys(&pane, &["d"]);
    // The final keystroke can arrive before the resize event. Wait for the
    // narrow canvas, where the editor sits directly under the counts.
    tm.shows(&pane, "Worklog   0 working\nsaved");
    let tiny = tm.capture(&pane);
    assert!(
        !tiny.contains('┌'),
        "popup should yield to the editor\n{tiny}"
    );
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "24"]);
    tm.shows(&pane, "Agents");
    tm.shows(&pane, "┌");
    tm.shows(&pane, "INSERT");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "! saved");
    only_tmux_pane(&tm, &pane);
}
