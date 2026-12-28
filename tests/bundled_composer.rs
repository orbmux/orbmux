//! Exercise composer replacements with real terminal input and isolated profiles.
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

use Role::*;
use common::Orb;
use native::until;
use serde_json::json;
use std::fs;
use tmux::Tmux;
use unicode_width::UnicodeWidthStr;

const READER: &str = r#"
orb.ui.reader("conversation", function(v)
  return {{text="Reading "..v.address}, "transcript", "status"}
end)
"#;

const COMPOSER: &str = r#"
orb.ui.composer("book", function(v, ...)
  assert(select('#', ...) == 0)
  assert(not orb.draft.current())
  for key in pairs(v) do
    assert(key == "kind" or key == "width" or key == "height")
  end
  assert(type(v.width) == "number" and type(v.height) == "number")
  local size = v.width < 80 and " compact" or ""
  return {rows={{text="Custom "..v.kind..size}, "editor", "controls"}}
end)
"#;

#[derive(PartialEq)]
enum Role {
    Dashboard,
    Reader,
    Composer,
}

fn profile(orb: &Orb, custom: &[Role]) -> Tmux {
    let dir = plug::config(&orb.dir);
    let mut init = String::from("local plug = require('plug')\n");
    if custom.contains(&Dashboard) {
        fs::write(
            dir.join("plugin/actions.lua"),
            include_str!("../examples/dashboard-actions.orbmux/plugin/actions.lua"),
        )
        .unwrap();
        init.push_str("plug.dashboard({plugin='actions.lua',view='sessions'})\n");
    }
    if custom.contains(&Reader) {
        fs::write(dir.join("plugin/read.lua"), READER).unwrap();
        init.push_str("plug.reader({plugin='read.lua',view='conversation'})\n");
    }
    if custom.contains(&Composer) {
        fs::write(dir.join("plugin/write.lua"), COMPOSER).unwrap();
        init.push_str("plug.composer({plugin='write.lua',view='book'})\n");
    }
    fs::write(dir.join("init.lua"), init).unwrap();
    let tm = plug::client(orb, &orb.dir);
    let editor = orb.dir.join("external.py");
    fs::write(
        &editor,
        r#"import sys
from pathlib import Path
path = Path(sys.argv[1])
text = path.read_text()
print("\x1b[2J\x1b[HEditing draft", text, sep="\n", flush=True)
addition = input()
path.write_text(text.removesuffix("\n") + addition.replace(r"\n","\n") + "\n")
if addition == "abort":
    sys.exit(7)
"#,
    )
    .unwrap();
    tm.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        &format!("python3 '{}'", editor.display()),
    ]);
    tm
}

fn paste(tm: &Tmux, pane: &str, text: &str) {
    tm.run(&[
        "send-keys",
        "-t",
        pane,
        "-l",
        &format!("\x1b[200~{text}\x1b[201~"),
    ]);
}

fn command(tm: &Tmux, pane: &str, text: &str) {
    tm.keys(pane, &["C-o", text, "Enter"]);
}

#[test]
fn replacing_all_roles_delivers_one_reviewed_prompt_to_the_confirmed_host_and_provider() {
    let mut local = hosts::orb("devbox", &[]);
    let mut remote = hosts::orb("remote", &["devbox"]);
    hosts::link(&local, &remote);
    remote.start();
    local.start();
    let tm = profile(&local, &[Dashboard, Reader, Composer]);
    let pane = tm.dashboard(&local, &[]);
    tm.shows(&pane, "> Session  main  devbox/main");
    tm.command(&pane, "Plug health");
    for name in [
        "Dashboard · actions.lua",
        "Reader · read.lua",
        "Composer · write.lua",
    ] {
        tm.shows(&pane, name);
    }
    assert!(!tm.capture(&pane).contains("bundled/"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "h host  devbox");
    tm.keys(&pane, &["h"]);
    tm.shows(&pane, "h host  remote");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "Custom new");
    tm.shows(&pane, "Host · remote");
    tm.keys(&pane, &["Mes", "F3", "sage", "C-g"]);
    tm.shows(&pane, "Editing draft");
    tm.shows(&pane, "Message");
    tm.keys(&pane, &[" snapshots", "Enter"]);
    tm.shows(&pane, "› Message snapshots");
    tm.keys(&pane, &["F2", "Down", "Tab"]);
    tm.shows(&pane, "Codex model");
    tm.keys(&pane, &["model-B", "Enter"]);
    tm.shows(&pane, "Provider · Codex · model-B");
    tm.shows(&pane, "Custom new");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Run this thread on");
    tm.shows(&pane, "Session main on devbox");
    assert_eq!(local.run(&["list"]).as_array().unwrap().len(), 2);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "One more.");
    let rows = local.run(&["list"]);
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let row = rows.iter().find(|r| r["thread_id"] != "main").unwrap();
    assert_eq!(row["session_host"], "devbox");
    assert_eq!(row["session_id"], "main");
    assert_eq!(row["execution_host"], "remote");
    let target = format!("remote/{}", row["thread_id"].as_str().unwrap());
    tm.shows(&pane, &format!("Reading {target}"));
    let state = remote.run(&["--thread", &target, "status"]);
    assert_eq!(state["provider_settings"]["provider"], "codex");
    assert_eq!(state["provider_settings"]["model"], "model-B");
    assert_eq!(state["turns"].as_array().unwrap().len(), 1);
    assert_eq!(state["turns"][0]["input"]["text"], "Message snapshots");
    assert!(state["draft"].is_null());
    for orb in [&local, &remote] {
        assert_eq!(orb.run(&["status"])["turns"], json!([]));
    }
}

#[test]
fn new_prompt_stays_local_until_f5_even_after_external_edit_and_provider_choice() {
    let mut orb = hosts::orb("devbox", &[]);
    orb.start();
    let tm = profile(&orb, &[Composer]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "Custom new");
    tm.keys(&pane, &["First", "F3", " line", "C-g"]);
    tm.shows(&pane, "Editing draft");
    tm.keys(&pane, &[r"\nSecond line", "Enter"]);
    tm.shows(&pane, "› First line");
    tm.shows(&pane, "Second line");
    tm.keys(&pane, &["F2", "Down", "Tab"]);
    tm.shows(&pane, "Pi model");
    tm.keys(&pane, &["local/choice", "Enter"]);
    tm.shows(&pane, "Provider · Pi · local/choice");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "First line");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Custom new");
    tm.shows(&pane, "Second line");
    tm.shows(&pane, "Provider · Pi · local/choice");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "n new thread");
    let rows = orb.run(&["list"]);
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let row = rows.iter().find(|r| r["thread_id"] != "main").unwrap();
    let target = format!("devbox/{}", row["thread_id"].as_str().unwrap());
    let saved = orb.run(&["--thread", &target, "status"]);
    assert_eq!(saved["turns"], json!([]));
    assert_eq!(saved["draft"], "First line\nSecond line");
    assert_eq!(
        saved["provider_settings"],
        json!({"provider":"pi","model":"local/choice"})
    );
}

#[test]
fn reply_review_and_literal_paste_work_with_every_reader_and_composer_pair() {
    for custom in [&[][..], &[Reader], &[Composer], &[Reader, Composer]] {
        let mut orb = hosts::orb("devbox", &[]);
        orb.start();
        orb.run(&["say", "Message snapshots"]);
        let tm = profile(&orb, custom);
        let pane = tm.dashboard(&orb, &["--thread", "devbox/main"]);
        tm.shows(&pane, "Turn finished");
        if custom.contains(&Reader) {
            tm.shows(&pane, "Reading devbox/main");
        }
        tm.keys(&pane, &["i", "Private", "F3", " text"]);
        tm.shows(&pane, "› Private text");
        if custom.contains(&Composer) {
            tm.shows(&pane, "Custom reply");
        }
        let visible = tm.capture(&pane);
        assert!(visible.contains("Ctrl+G editor"), "{visible}");
        assert!(
            !visible.contains("F3") && !visible.contains("INSERT"),
            "{visible}"
        );
        paste(&tm, &pane, " ✓\n:Plug reload");
        tm.shows(&pane, ":Plug reload");
        tm.keys(&pane, &["C-g"]);
        tm.shows(&pane, "Editing draft");
        tm.shows(&pane, "One more.");
        tm.shows(&pane, "Private text ✓");
        tm.keys(&pane, &["abort", "Enter"]);
        tm.shows(&pane, "Your original draft was kept");
        tm.keys(&pane, &["C-g"]);
        tm.shows(&pane, "Editing draft");
        assert!(!tm.capture(&pane).contains("reloadabort"));
        tm.keys(&pane, &[" kept", "Enter"]);
        tm.shows(&pane, ":Plug reload kept");
        tm.keys(&pane, &["Escape"]);
        tm.shows(&pane, "i or Enter to reply");
        tm.keys(&pane, &["i"]);
        tm.shows(&pane, "› Private text ✓");
        tm.shows(&pane, ":Plug reload kept");
        tm.keys(&pane, &["F5"]);
        tm.shows(&pane, "Local draft");
        let state = orb.run(&["status"]);
        assert!(state["draft"].is_null());
        assert_eq!(state["turns"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn custom_composer_keeps_ctrl_g_answer_bound_while_a_new_question_arrives() {
    let mut orb = hosts::orb("devbox", &[]);
    orb.start();
    let tm = profile(&orb, &[Reader, Composer]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/main"]);
    orb.run(&["say", "Overlapping questions"]);
    tm.shows(&pane, "Question 2/2");
    tm.keys(&pane, &["i", "Use", "F3"]);
    tm.shows(&pane, "Custom answer");
    tm.keys(&pane, &["C-g"]);
    tm.shows(&pane, "Editing draft");
    tm.shows(&pane, "Which plugin workflow?");
    fs::write(orb.dir.join("work/step-permissions"), "").unwrap();
    until(
        || orb.run(&["status"]),
        |s| s["summary"]["pending_request"]["text"] == "Which permissions?",
    );
    tm.keys(&pane, &[r"\nlazy.nvim", "Enter"]);
    tm.shows(&pane, "Question 2/3");
    tm.shows(&pane, "Custom answer");
    tm.shows(&pane, "lazy.nvim");
    let state = orb.run(&["status"]);
    assert!(
        state["turns"][0]["requests"]
            .as_array()
            .unwrap()
            .iter()
            .all(|q| q["state"] == "open")
    );
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question 2/2");
    let state = orb.run(&["status"]);
    let questions = &state["turns"][0]["requests"];
    assert_eq!(questions[0]["state"], "open");
    assert_eq!(questions[1]["state"], "resolved");
    assert_eq!(questions[2]["state"], "open");
    let calls = fs::read_to_string(orb.dir.join("work/calls")).unwrap();
    assert_eq!(
        calls
            .matches("> Which plugin workflow?\n\nUse\nlazy.nvim\n")
            .count(),
        1
    );
}

#[test]
fn private_editor_accepts_formatter_only_after_a_separate_grant() {
    let mut orb = Orb::new();
    orb.start();
    let tm = profile(&orb, &[Composer]);
    let file = plug::config(&orb.dir).join("plugin/write.lua");
    fs::write(
        file,
        format!(
            "{COMPOSER}\n{}",
            include_str!("../examples/draft-format.orbmux/plugin/format.lua")
        ),
    )
    .unwrap();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["i", "private prompt"]);
    tm.shows(&pane, "Custom prompt");
    command(&tm, &pane, "FormatDraft");
    tm.shows(&pane, "No draft grant");
    tm.shows(&pane, "› private prompt");
    command(&tm, &pane, "Plug draft write.lua read edit");
    tm.shows(&pane, "y allow");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Draft access granted");
    command(&tm, &pane, "FormatDraft");
    tm.shows(&pane, "› PRIVATE PROMPT");
    tm.run(&["resize-window", "-t", &pane, "-x", "62", "-y", "15"]);
    tm.shows(&pane, "Custom prompt compact");
    tm.shows(&pane, "› PRIVATE PROMPT");
    command(&tm, &pane, "Plug undraft write.lua");
    tm.shows(&pane, "Draft access revoked");
    command(&tm, &pane, "FormatDraft");
    tm.shows(&pane, "No draft grant");
    let state = orb.run(&["status"]);
    assert!(state["draft"].is_null());
    assert_eq!(state["turns"], json!([]));
}

#[test]
fn custom_rows_yield_to_the_destination_and_editor_caret_in_small_windows() {
    let mut orb = Orb::new();
    orb.start();
    let tm = profile(&orb, &[Composer]);
    fs::write(
        plug::config(&orb.dir).join("plugin/write.lua"),
        r#"orb.ui.composer("book", function()
          return {rows={{text="Notes"}, {control="external"}, "editor", {control="draft"}}}
        end)"#,
    )
    .unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n", "First line"]);
    tm.shows(&pane, "› First line");
    let frame = tm.capture(&pane);
    let mut rows = frame.lines();
    for label in ["Notes", "Ctrl+G editor", "› First line", "F5 draft"] {
        assert!(
            rows.any(|r| r.contains(label)),
            "missing {label} in order\n{frame}"
        );
    }

    paste(&tm, &pane, "\nsecond\nthird\nfourth\nfifth\n界last");
    tm.shows(&pane, "界last");
    tm.run(&["resize-window", "-t", &pane, "-x", "42", "-y", "5"]);
    tm.keys(&pane, &["!"]);
    let frame = until(
        || tm.capture(&pane),
        |f| f.lines().count() <= 5 && f.contains("devbox") && f.contains("界last!"),
    );
    assert!(!frame.contains("Notes"), "{frame}");
    let (row, line) = frame
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains("界last!"))
        .unwrap();
    let expected = format!("{},{row},1", line.width());
    until(
        || {
            tm.run(&[
                "display",
                "-p",
                "-t",
                &pane,
                "#{cursor_x},#{cursor_y},#{cursor_flag}",
            ])
        },
        |cursor| cursor == &expected,
    );
    tm.run(&["resize-window", "-t", &pane, "-x", "42", "-y", "2"]);
    tm.keys(&pane, &["?"]);
    until(
        || tm.capture(&pane),
        |frame| {
            frame.lines().count() == 2
                && frame.contains("界last!?")
                && frame.contains("devbox")
                && frame.contains("default")
        },
    );
    tm.run(&["resize-window", "-t", &pane, "-x", "100", "-y", "32"]);
    tm.shows(&pane, "Notes");
    tm.shows(&pane, "› First line");
    tm.shows(&pane, "界last!");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
}

#[test]
fn failed_resize_cannot_edit_or_send_a_hidden_local_reply() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Run both suites"]);
    let tm = profile(&orb, &[Composer]);
    fs::write(
        plug::config(&orb.dir).join("plugin/write.lua"),
        r#"orb.ui.composer("book", function(v)
            if v.width < 70 then error("private diagnostic") end
            return {rows={{text="Compose here"}, "editor", "controls"}}
        end)"#,
    )
    .unwrap();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.run(&["resize-window", "-t", &pane, "-x", "60", "-y", "16"]);
    tm.shows(&pane, "Composer callback failed");
    let hidden = tm.capture(&pane);
    assert!(!hidden.contains("private"), "{hidden}");
    tm.keys(&pane, &["Enter", "i", "C-g", "HIDDEN", "F5"]);
    paste(&tm, &pane, "PASTE");
    tm.keys(&pane, &["Enter"]);
    tm.run(&["resize-window", "-t", &pane, "-x", "98", "-y", "28"]);
    tm.shows(&pane, "Local draft");
    tm.shows(&pane, "private reply");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "Compose here");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains("HIDDEN") && !frame.contains("PASTE"),
        "{frame}"
    );
    let status = orb.run(&["status"]);
    assert_eq!(status["turns"].as_array().unwrap().len(), 1);
    assert_eq!(status["inbox"], json!([]));
}

#[test]
fn modal_composer_reviews_external_edits_and_sends_only_from_normal_mode() {
    let mut orb = Orb::new();
    orb.start();
    let tm = profile(&orb, &[Composer]);
    fs::write(
        plug::config(&orb.dir).join("plugin/write.lua"),
        r#"orb.ui.composer("book", function()
            return {vim=true, rows={"editor"}}
        end)"#,
    )
    .unwrap();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "i", "check", "Enter", "both", "C-g"]);
    tm.shows(&pane, "Editing draft");
    tm.shows(&pane, "both");
    tm.keys(&pane, &[" suites", "Enter"]);
    tm.shows(&pane, "both suites");
    tm.shows(&pane, "INSERT");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
    tm.keys(&pane, &["Enter"]);
    let state = until(
        || orb.run(&["status"]),
        |state| state["turns"].as_array().unwrap().len() == 1,
    );
    assert_eq!(state["turns"].as_array().unwrap().len(), 1);
    assert_eq!(state["turns"][0]["input"]["text"], "check\nboth suites");
}
