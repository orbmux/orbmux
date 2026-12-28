//! Real client-local scratchpads in tmux, with no live model credentials.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

const SCRATCH: &str = include_str!("../examples/scratch.orbmux/plugin/scratch.lua");
const WORKLOG: &str = include_str!("../examples/worklog.orbmux/plugin/worklog.lua");

fn setup() -> (Orb, Tmux) {
    let mut orb = Orb::new();
    orb.start();
    fs::write(plug::config(&orb.dir).join("plugin/scratch.lua"), SCRATCH).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    (orb, tm)
}

fn open(tm: &Tmux, pane: &str) {
    tm.command(pane, "Scratch");
    tm.shows(pane, "notes · scratch.lua");
    tm.shows(pane, "NORMAL");
}

#[test]
fn canvas_worklog_reflows_and_updates_counts_without_touching_the_editor() {
    let (orb, tm) = setup();
    fs::write(plug::config(&orb.dir).join("plugin/worklog.lua"), WORKLOG).unwrap();
    tm.run(&["set", "-g", "prefix", "C-a"]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "24"]);
    tm.command(&pane, "Worklog");
    tm.shows(&pane, "Agents");
    tm.shows(&pane, "0 waiting");
    tm.keys(&pane, &["i", "note"]);
    tm.shows(&pane, "note");
    assert!(
        tm.capture(&pane)
            .lines()
            .any(|line| line.starts_with("note") && line.ends_with("0 working"))
    );
    orb.run(&["say", "Check the live count"]);
    tm.shows(&pane, "1 waiting");
    tm.shows(&pane, "INSERT");
    tm.run(&["resize-window", "-t", &pane, "-x", "50", "-y", "14"]);
    tm.shows_row(&pane, "Worklog 0 working 1 waiting");
    tm.keys(&pane, &["!", "Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.shows(&pane, "note!");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "! note!");
    tm.keys(&pane, &["C-a", "%"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.keys(&pane, &["n", "kept private"]);
    tm.shows(&pane, "kept private");
    tm.shows(&pane, "! note!");
    tm.keys(&pane, &["C-a", "Left", "C-a", "z"]);
    tm.shows(&pane, "▶ Pane 1 · zoom");
    tm.shows_row(&pane, "Worklog 0 working 1 waiting");
    tm.keys(&pane, &["u"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["0", "i", "my ", "Escape"]);
    tm.shows(&pane, "my note!");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["C-a", "z"]);
    tm.shows(&pane, "kept private");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn canvas_clips_control_text_and_tracks_the_cursor_inside_an_inset() {
    let (orb, tm) = setup();
    fs::write(
        plug::config(&orb.dir).join("plugin/inset.lua"),
        r#"
        orb.command("Inset", function()
          local notes = orb.buf.get_or_create("inset")
          orb.view.open(notes, {render=function(c)
            c:text(1,1,"Safe\27[2J\ntitle", "Title")
            c:text(2,1,"界界界界", "Accent")
            c:text(3,10,"|")
            c:text(1,c.width-1,"x界")
            c:buffer(2,4,5,2)
            c:text(2,4,"X")
          end})
        end)
    "#,
    )
    .unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Inset");
    tm.shows(&pane, "Safe [2J title");
    let header = tm.capture(&pane);
    assert!(header.lines().next().unwrap().ends_with('x'));
    tm.keys(&pane, &["i"]);
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[200~abcde界x\x1b[201~"]);
    tm.shows(&pane, "界 abcde");
    tm.shows(&pane, "界x   |");
    assert_eq!(
        tm.run(&[
            "display-message",
            "-p",
            "-t",
            &pane,
            "#{cursor_x},#{cursor_y}"
        ]),
        "6,2"
    );
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["0vl"]);
    tm.shows(&pane, "VISUAL");
    tm.shows(&pane, "界x   |");
    tm.keys(&pane, &["d"]);
    tm.shows(&pane, "NORMAL");
    assert!(!tm.capture(&pane).contains("界x"));
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn canvas_timeout_and_reload_preserve_text_and_retire_old_callbacks() {
    let (orb, tm) = setup();
    let script = plug::config(&orb.dir).join("plugin/worklog.lua");
    fs::write(
        &script,
        WORKLOG.replace(
            "local w, h",
            "if c.width < 60 then while true do end end\n  local w, h",
        ),
    )
    .unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Worklog");
    tm.shows(&pane, "Agents");
    tm.run(&["resize-window", "-t", &pane, "-x", "50"]);
    tm.keys(&pane, &["i", "still editing"]);
    tm.shows(&pane, "Render error");
    tm.shows(&pane, "still editing");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "worklog.lua · render");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "still editing");
    tm.run(&["resize-window", "-t", &pane, "-x", "100"]);
    tm.shows(&pane, "Agents");
    fs::write(&script, WORKLOG.replace("\"Agents\"", "\"Online\"")).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "detached");
    assert!(!tm.capture(&pane).contains("Agents"));
    tm.command(&pane, "Worklog");
    tm.shows(&pane, "Online");
    tm.shows(&pane, "still editing");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "! still editing");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn scratch_help_ships_the_example_in_a_clean_client() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help scratch");
    tm.shows(&pane, "orb.buf.get_or_create(name, options)");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "orb.view.open(notes)");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help canvas");
    tm.shows(&pane, "render(canvas, counts)");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "c:buffer(2, 1, w - 18, h - 1)");
}

#[test]
fn scratch_local_keys_history_and_paste_never_reach_the_parked_reply() {
    let (orb, tm) = setup();
    orb.run(&["say", "Open command session"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    open(&tm, &pane);
    tm.shows(&pane, "t Toggle task");
    assert!(!tm.capture(&pane).contains("private reply"));
    tm.keys(&pane, &["i", "test it"]);
    tm.shows(&pane, "INSERT");
    tm.shows(&pane, "test it");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["t", "t"]);
    tm.shows(&pane, "[x] test it");
    tm.keys(&pane, &["u"]);
    tm.shows(&pane, "[ ] test it");
    tm.keys(&pane, &["C-r", "F5", "F3", "C-g", "Escape"]);
    tm.shows(&pane, "[x] test it");
    tm.keys(&pane, &["Enter", "q"]);
    tm.shows(&pane, "private reply");
    open(&tm, &pane);
    tm.shows(&pane, "[x] test it");
    tm.keys(&pane, &["u", "A"]);
    tm.run(&[
        "send-keys",
        "-t",
        &pane,
        "-l",
        "\x1b[200~\rtq:ThreadNew\r\nliteral\x1b[2J\x1b[201~",
    ]);
    tm.shows(&pane, "tq:ThreadNew");
    tm.shows(&pane, "literal");
    tm.shows(&pane, "[ ] test it");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["u", "q"]);
    tm.shows(&pane, "private reply");
    open(&tm, &pane);
    assert!(!tm.capture(&pane).contains(":ThreadNew"));
    tm.keys(&pane, &["q", "i"]);
    tm.shows(&pane, "› private reply");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn scratch_shares_text_across_panes_but_keeps_selections_and_private_drafts_local() {
    let (orb, tm) = setup();
    tm.run(&["set", "-g", "prefix", "C-a"]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    open(&tm, &pane);
    tm.keys(&pane, &["i", "alpha", "Enter", "bravo", "Escape"]);
    tm.shows(&pane, "bravo");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["0vl"]);
    tm.shows(&pane, "VISUAL");
    tm.keys(&pane, &["C-a", "%"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.command(&pane, "Scratch");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["O", "first", "Escape"]);
    tm.shows(&pane, "first");
    tm.shows(&pane, "NORMAL");
    tm.run(&["resize-window", "-t", &pane, "-x", "50"]);
    tm.keys(&pane, &["C-a", "Left", "C-a", "z"]);
    tm.shows(&pane, "▶ Pane 1 · zoom");
    tm.shows(&pane, "VISUAL");
    tm.keys(&pane, &["d"]);
    tm.shows(&pane, "NORMAL");
    tm.shows(&pane, "avo");
    assert!(!tm.capture(&pane).contains("bravo"));
    tm.keys(&pane, &["C-a", "o", "u"]);
    tm.shows(&pane, "bravo");
    tm.keys(&pane, &["C-a", "z", "q", "n", "my private prompt"]);
    tm.shows(&pane, "my private prompt");
    tm.shows(&pane, "bravo");
    tm.keys(&pane, &["C-a", "Left", "t"]);
    tm.shows(&pane, "[ ] bravo");
    tm.shows(&pane, "my private prompt");
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn scratch_names_are_private_to_one_plugin_and_one_client() {
    let (orb, tm) = setup();
    fs::write(
        plug::config(&orb.dir).join("plugin/other.lua"),
        r#"
        orb.command("Other", function()
          local b = orb.buf.get_or_create("notes", {text="other seed"})
          orb.view.open(b)
        end)
    "#,
    )
    .unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    open(&tm, &pane);
    tm.keys(&pane, &["i", "client one", "Escape"]);
    tm.shows(&pane, "client one");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Other");
    tm.shows(&pane, "other seed");
    assert!(!tm.capture(&pane).contains("client one"));
    tm.keys(&pane, &["t", "A", "!", "Escape"]);
    tm.shows(&pane, "other seed!");
    assert!(!tm.capture(&pane).contains("[ ]"));
    let other = tm.all_threads(&orb, &[]);
    tm.shows(&other, "n new thread");
    open(&tm, &other);
    assert!(!tm.capture(&other).contains("client one"));
    tm.keys(&pane, &["q"]);
    open(&tm, &pane);
    tm.shows(&pane, "client one");
}

#[test]
fn scratch_survives_a_broken_reload_and_rebinds_after_repair() {
    let (orb, tm) = setup();
    let script = plug::config(&orb.dir).join("plugin/scratch.lua");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    open(&tm, &pane);
    tm.keys(&pane, &["i", "unsaved", "Escape"]);
    tm.shows(&pane, "unsaved");
    tm.shows(&pane, "NORMAL");
    fs::write(&script, "error('scratch broken')").unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "detached");
    assert!(!tm.capture(&pane).contains("[ ] unsaved"));
    tm.command(&pane, "Plug buffers");
    tm.shows(&pane, "Plugin buffers");
    tm.keys(&pane, &["D"]);
    tm.shows(&pane, "Close all views");
    tm.keys(&pane, &["q", "q"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Plug buffers");
    tm.shows(&pane, "Plugin buffers");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "unsaved");
    fs::write(&script, SCRATCH).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    open(&tm, &pane);
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "[ ] unsaved");
}

#[test]
fn read_only_notes_reject_editing_and_callback_errors_do_not_modify_the_document() {
    let (orb, tm) = setup();
    fs::write(
        plug::config(&orb.dir).join("plugin/other.lua"),
        r#"
        orb.command("Reference", function()
          orb.view.open(orb.buf.get_or_create("reference", {text="look only",editable=false}))
        end)
        orb.command("Broken", function()
          local b = orb.buf.get_or_create("broken", {text="original"})
          orb.keymap.set("t", function() error("mapping failed") end, {buffer=b})
          orb.view.open(b)
        end)
    "#,
    )
    .unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Reference");
    tm.shows(&pane, "look only");
    tm.keys(&pane, &["i", "x", "d", "d", "u", "C-r"]);
    tm.shows(&pane, "Read-only buffer");
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[200~lost\x1b[201~"]);
    tm.keys(&pane, &["0"]);
    tm.shows(&pane, "read only");
    tm.shows(&pane, "look only");
    assert!(!tm.capture(&pane).contains("lost"));
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Broken");
    tm.shows(&pane, "original");
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "mapping failed");
    tm.keys(&pane, &["A", "!", "Escape"]);
    tm.shows(&pane, "original!");
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn scratch_reload_detaches_stale_mappings_and_orphaned_notes_are_recoverable() {
    let (orb, tm) = setup();
    let script = plug::config(&orb.dir).join("plugin/scratch.lua");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    open(&tm, &pane);
    tm.keys(&pane, &["i", "keep me", "Escape"]);
    tm.shows(&pane, "keep me");
    tm.shows(&pane, "NORMAL");
    fs::write(
        &script,
        SCRATCH
            .replace("Toggle task", "Mark task")
            .replace("[ ] ", "TODO "),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.shows(&pane, "keep me");
    tm.keys(&pane, &["t", "A", "!", "Escape"]);
    tm.shows(&pane, "keep me!");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    open(&tm, &pane);
    tm.shows(&pane, "Mark task");
    assert!(!tm.capture(&pane).contains("[ ]"));
    tm.keys(&pane, &["t"]);
    tm.shows(&pane, "TODO keep me!");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    fs::rename(&script, orb.dir.join("unloaded.lua")).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Plug buffers");
    tm.shows(&pane, "Plugin buffers");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "TODO keep me!");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Plug buffers");
    tm.shows(&pane, "Plugin buffers");
    tm.keys(&pane, &["D"]);
    tm.shows(&pane, "Discard");
    tm.keys(&pane, &["n", "Enter"]);
    tm.shows(&pane, "TODO keep me!");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Plug buffers");
    tm.keys(&pane, &["D", "y"]);
    tm.shows(&pane, "No plugin buffers");
}
