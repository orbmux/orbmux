//! Exercise private drafts across actual windows, clients and daemon restarts.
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
use native::until;
use serde_json::{Value, json};
use std::fs;
use tmux::Tmux;

fn setup() -> (Orb, Tmux) {
    fixture(Orb::new())
}

fn fixture(mut orb: Orb) -> (Orb, Tmux) {
    orb.start();
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        r#"
        require("plug").tabs({keys = {
            ["<prefix>T"]="new review", ["<prefix>N"]="next",
        }})
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    (orb, tm)
}

#[test]
fn named_reload_keeps_a_sibling_draft_private_and_editable_with_ctrl_g() {
    let (orb, tm) = setup();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({{dir="Board"}})"#,
    )
    .unwrap();
    let dir = config.join("Board/plugin");
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join("board.lua");
    let board = r#"
        orb.view.define("board", function()
          return orb.buf.get_or_create("cards"), {render=function(c)
            c:text(1,1,"original board")
            c:buffer(2,1,c.width,c.height-1)
          end}
        end)
        orb.command("Board", function() orb.view.show("board") end)
    "#;
    fs::write(&script, board).unwrap();
    let editor = orb.dir.join("editor.sh");
    fs::write(&editor, "sed -i 's/^private-65.*/& edited/' \"$1\"\n").unwrap();
    tm.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        &format!("sh '{}'", editor.display()),
    ]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Enter open");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    tm.run(&["resize-window", "-t", &pane, "-x", "180"]);
    tm.keys(&pane, &["C-a", "%"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.command(&pane, "Board");
    tm.shows(&pane, "original board");
    tm.keys(&pane, &["C-a", "Left", "Enter", "i", "private-65"]);
    tm.shows(&pane, "› private-65");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["C-a", "Right"]);
    tm.shows(&pane, "▶ Pane 2");

    fs::write(
        &script,
        board.replace("c:text", "error('board failed') c:text"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload Board");
    tm.shows(&pane, "board failed");
    tm.shows(&pane, "original board");
    assert!(!tm.capture(&pane).contains("private-65"));
    tm.keys(&pane, &["C-a", "Left", "i", "C-g"]);
    tm.shows(&pane, "› private-65 edited");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["C-a", "Right"]);
    tm.shows(&pane, "▶ Pane 2");

    fs::write(&script, board.replace("original board", "repaired board")).unwrap();
    tm.command(&pane, "Plug reload Board");
    tm.shows(&pane, "repaired board");
    assert!(!tm.capture(&pane).contains("private-65"));
    tm.keys(&pane, &["C-a", "Left", "i", "C-g"]);
    tm.shows(&pane, "› private-65 edited edited");
    let state = orb.run(&["status"]);
    assert_eq!(state["turns"], json!([]));
    assert!(!state.to_string().contains("private-65"));
}

#[test]
fn first_prompt_is_one_document_in_two_tabs_with_independent_carets_and_shared_undo() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Enter open");
    tm.keys(&pane, &["Enter", "i", "αβ"]);
    tm.shows(&pane, "› αβ");
    tm.keys(&pane, &["C-a", "T"]);
    tm.shows(&pane, "Tab 2 · review");
    tm.keys(&pane, &["Enter", "i", "Home", "界"]);
    tm.shows(&pane, "› 界αβ");
    tm.keys(&pane, &["C-a", "N", "!"]);
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "› 界αβ!");
    tm.keys(&pane, &["C-a", "N", "C-z"]);
    tm.shows(&pane, "Tab 2 · review");
    until(
        || tm.capture(&pane),
        |s| s.contains("› 界αβ") && !s.contains("αβ!"),
    );
    tm.keys(&pane, &["C-a", "N", "C-y"]);
    tm.shows(&pane, "› 界αβ!");
    let state = orb.run(&["status"]);
    assert!(state["draft"].is_null());
    assert_eq!(state["turns"], json!([]));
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

fn restart(orb: &mut Orb, tm: &Tmux, panes: &[&str]) {
    for pane in panes {
        tm.run(&["kill-pane", "-t", pane]);
    }
    orb.stop();
    orb.start();
}

#[test]
fn erasing_the_slash_from_reader_navigation_keeps_an_ordinary_prompt_recoverable() {
    let (orb, tm) = setup();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["/"]);
    tm.shows(&pane, "Change this thread");
    tm.keys(&pane, &["BSpace", "ordinary prompt"]);
    tm.shows(&pane, "› ordinary prompt");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "› ordinary prompt");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn failed_autosave_blocks_quit_until_private_storage_is_repaired() {
    let (orb, tm) = setup();
    // A regular file where the private directory belongs fails even as root.
    let blocked = orb.dir.join("private-drafts");
    fs::write(&blocked, "blocked").unwrap();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "keep this text"]);
    tm.shows(&pane, "› keep this text");
    tm.shows(&pane, "Draft not saved");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "Private storage unavailable");
    tm.shows(&pane, "keep this text");

    fs::remove_file(blocked).unwrap();
    tm.keys(&pane, &["r"]);
    until(
        || tm.capture(&pane),
        |s| s.contains("keep this text") && !s.contains("Private storage unavailable"),
    );
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["q"]);
    until(
        || tm.run(&["list-panes", "-a", "-F", "#{pane_id}"]),
        |ids| !ids.lines().any(|id| id == pane),
    );
    let reopened = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&reopened, "Write a prompt");
    tm.keys(&reopened, &["i"]);
    tm.shows(&reopened, "› keep this text");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn shared_multiline_reply_survives_escape_and_a_cold_restart_at_the_last_active_caret() {
    let (mut orb, tm) = setup();
    orb.run(&["say", "Open command session"]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["Enter", "i"]);
    tm.shows(&pane, "Enter send");
    paste(&tm, &pane, "start\r\nαω");
    tm.shows(&pane, "αω");
    tm.keys(&pane, &["Left", "界", "C-a", "T"]);
    tm.shows(&pane, "Tab 2 · review");
    tm.keys(&pane, &["Enter", "i"]);
    tm.shows(&pane, "α界ω");
    tm.keys(&pane, &["Up", "Home"]);
    paste(&tm, &pane, "header\n");
    tm.shows(&pane, "› header");
    tm.keys(&pane, &["C-a", "N", "!"]);
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "α界!ω");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i or Enter to reply");
    tm.keys(&pane, &["C-a", "N", "Home", "next "]);
    tm.shows(&pane, "next start");
    tm.keys(&pane, &["C-a", "N", "i"]);
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "next start");
    tm.keys(&pane, &["Down", "Down", "End", "Left", "?"]);
    tm.shows(&pane, "α界!?ω");
    // Focus the other view without editing. Its caret is still before "start".
    tm.keys(&pane, &["C-a", "N"]);
    tm.shows(&pane, "Tab 2 · review");
    tm.shows(&pane, "α界!?ω");
    let state = orb.run(&["status"]);
    assert!(!state.to_string().contains("next start"));
    assert_eq!(state["turns"].as_array().unwrap().len(), 1);

    // Abruptly close both processes with the composer still open.
    restart(&mut orb, &tm, &[&pane]);
    let reopened = tm.all_threads(&orb, &[]);
    tm.shows(&reopened, "Turn finished");
    tm.keys(&reopened, &["Enter", "i", "C-z", "-"]);
    tm.shows(&reopened, "› header");
    tm.shows(&reopened, "next -start");
    tm.shows(&reopened, "α界!?ω");
    tm.keys(&reopened, &["C-a", "T"]);
    tm.shows(&reopened, "Tab 2 · review");
    tm.keys(&reopened, &["Enter", "i", "+"]);
    tm.shows(&reopened, "next -+start");
    tm.keys(&reopened, &["C-a", "N", "C-z"]);
    tm.shows(&reopened, "Tab 1 · main");
    tm.shows(&reopened, "next -start");
    assert_eq!(orb.run(&["status"])["turns"], state["turns"]);
}

#[test]
fn uncreated_prompts_are_independent_and_recover_with_placement_and_provider_before_park() {
    let (mut orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    for name in ["First idea", "Second idea"] {
        tm.command(&pane, "ThreadNew");
        tm.shows(&pane, "New thread / default");
        tm.keys(&pane, &[name, "F2", "Down", "Down", "Tab"]);
        tm.shows(&pane, "Pi model");
        tm.keys(&pane, &["local/choice", "Enter"]);
        tm.shows(&pane, "Provider · Pi · local/choice");
        tm.keys(&pane, &["Escape"]);
        tm.shows(&pane, "n new thread");
    }
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    restart(&mut orb, &tm, &[&pane]);
    let reopened = tm.all_threads(&orb, &[]);
    tm.shows(&reopened, "n new thread");
    assert!(!tm.capture(&reopened).contains("idea"));
    tm.command(&reopened, "Drafts");
    tm.shows(&reopened, "Private drafts");
    tm.shows(&reopened, "First idea");
    tm.shows(&reopened, "Second idea");
    tm.keys(&reopened, &["Enter"]);
    tm.shows(&reopened, "New thread / default");
    tm.shows(&reopened, "Provider · Pi · local/choice");
    tm.shows(&reopened, "Host · devbox");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);

    let (parked, remaining) = if tm.capture(&reopened).contains("› First idea") {
        ("First idea", "Second idea")
    } else {
        tm.shows(&reopened, "› Second idea");
        ("Second idea", "First idea")
    };
    // Both views of this new prompt must use the last explicit F2 choice.
    tm.keys(&reopened, &["C-a", "T"]);
    tm.shows(&reopened, "Tab 2 · review");
    tm.command(&reopened, "Drafts");
    tm.shows(&reopened, "Private drafts");
    tm.keys(&reopened, &["Enter", "F2", "Tab"]);
    tm.shows(&reopened, "Pi model");
    tm.keys(&reopened, &["C-u", "local/updated", "Enter"]);
    tm.shows(&reopened, "Provider · Pi · local/updated");
    tm.keys(&reopened, &["C-a", "N"]);
    tm.shows(&reopened, "Tab 1 · main");
    tm.shows(&reopened, "Provider · Pi · local/updated");
    tm.keys(&reopened, &["F5"]);
    tm.shows(&reopened, "n new thread");
    let rows = orb.run(&["list"]);
    assert_eq!(rows.as_array().unwrap().len(), 2);
    let id = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["thread_name"] == parked)
        .unwrap();
    let address = format!("devbox/{}", id["thread_id"].as_str().unwrap());
    tm.command(&reopened, "Drafts");
    tm.shows(&reopened, remaining);
    assert!(!tm.capture(&reopened).contains(parked));
    tm.keys(&reopened, &["D"]);
    tm.shows(&reopened, "Discard draft?");
    tm.keys(&reopened, &["y"]);
    tm.shows(&reopened, "Draft discarded");
    let saved = orb.run(&["--thread", &address, "status"]);
    assert_eq!(saved["draft"], parked);
    assert_eq!(
        saved["provider_settings"],
        json!({"provider":"pi","model":"local/updated"})
    );
    assert_eq!(saved["turns"], json!([]));
}

#[test]
fn discard_is_confirmed_and_clears_the_shared_document_and_undo_everywhere() {
    let (mut orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Enter open");
    tm.keys(&pane, &["Enter", "i", "local secret", "C-a", "T"]);
    tm.shows(&pane, "Tab 2 · review");
    tm.keys(&pane, &["Enter", "i"]);
    tm.shows(&pane, "› local secret");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i compose");
    tm.command(&pane, "DraftDiscard");
    tm.shows(&pane, "Discard draft?");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "Discard cancelled");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "› local secret");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i compose");
    tm.command(&pane, "DraftDiscard");
    tm.shows(&pane, "Discard draft?");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Draft discarded");
    tm.keys(&pane, &["C-a", "N"]);
    tm.shows(&pane, "Tab 1 · main");
    assert!(!tm.capture(&pane).contains("local secret"));
    tm.keys(&pane, &["i", "C-z", "again"]);
    tm.shows(&pane, "› again");
    assert!(!tm.capture(&pane).contains("local secret"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i compose");
    tm.command(&pane, "DraftDiscard");
    tm.shows(&pane, "Discard draft?");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Draft discarded");
    restart(&mut orb, &tm, &[&pane]);
    let reopened = tm.all_threads(&orb, &[]);
    tm.shows(&reopened, "Enter open");
    tm.command(&reopened, "Drafts");
    tm.shows(&reopened, "No private drafts");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

fn two_editors(orb: &Orb, tm: &Tmux, ready: &str) -> (String, String) {
    let a = tm.dashboard(orb, &["--thread", "devbox/default"]);
    tm.shows(&a, ready);
    tm.keys(&a, &["i", "base"]);
    tm.shows(&a, "› base");
    let b = tm.dashboard(orb, &["--thread", "devbox/default"]);
    tm.shows(&b, ready);
    tm.keys(&b, &["i"]);
    tm.shows(&b, "› base");
    (a, b)
}

#[test]
fn a_newer_revision_from_another_client_blocks_a_stale_discard_confirmation() {
    let (mut orb, tm) = setup();
    let (a, b) = two_editors(&orb, &tm, "Write a prompt");
    tm.keys(&a, &["Escape"]);
    tm.shows(&a, "i compose");
    tm.command(&a, "DraftDiscard");
    tm.shows(&a, "Discard draft?");
    tm.shows(&a, "First prompt · devbox/default · revision");
    tm.keys(&b, &[" newer"]);
    tm.shows(&b, "› base newer");
    tm.keys(&a, &["y"]);
    tm.shows(&a, "Draft changed");
    restart(&mut orb, &tm, &[&a, &b]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Enter open");
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "base newer");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn competing_clients_keep_both_replies_across_restart() {
    let (mut orb, tm) = setup();
    orb.run(&["say", "Open command session"]);
    let (a, b) = two_editors(&orb, &tm, "Turn finished");
    tm.keys(&a, &[" one"]);
    tm.shows(&a, "› base one");
    tm.keys(&b, &[" two"]);
    tm.shows(&b, "› base two");
    restart(&mut orb, &tm, &[&a, &b]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Enter open");
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "Conflict · Reply · devbox/default");
    tm.shows(&pane, "base one");
    tm.shows(&pane, "base two");
    // Exiting an explicitly reviewed fork must not redirect discard to
    // the primary version of the same reply.
    tm.keys(&pane, &["j", "Enter"]);
    tm.shows(&pane, "› base two");
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "DraftDiscard");
    tm.shows(&pane, "Discard draft?");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Draft discarded");
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "base one");
    assert!(!tm.capture(&pane).contains("base two"));
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

fn external_editor(orb: &Orb, tm: &Tmux) -> (String, String) {
    tm.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        r#"sh -c 'echo "Editor ready"; read marker; echo "external edit" > "$1"' editor"#,
    ]);
    let (a, b) = two_editors(orb, tm, "Write a prompt");
    tm.keys(&a, &["C-g"]);
    tm.shows(&a, "Editor ready");
    (a, b)
}

#[test]
fn an_external_editor_cannot_overwrite_a_competing_edit() {
    let (mut orb, tm) = setup();
    let (a, b) = external_editor(&orb, &tm);
    tm.keys(&b, &[" newer"]);
    tm.shows(&b, "› base newer");
    tm.keys(&a, &["Enter"]);
    tm.shows(&a, "Enter send");
    restart(&mut orb, &tm, &[&a, &b]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Enter open");
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "Conflict");
    tm.shows(&pane, "external edit");
    tm.shows(&pane, "base newer");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn a_late_external_edit_cannot_resurrect_a_draft_discarded_in_another_client() {
    let (mut orb, tm) = setup();
    let (a, b) = external_editor(&orb, &tm);
    tm.keys(&b, &["Escape"]);
    tm.shows(&b, "i compose");
    tm.command(&b, "DraftDiscard");
    tm.shows(&b, "Discard draft?");
    tm.keys(&b, &["y"]);
    tm.shows(&b, "Draft discarded");
    tm.keys(&a, &["Enter"]);
    tm.shows(&a, "i compose");
    assert!(!tm.capture(&a).contains("external edit"));
    restart(&mut orb, &tm, &[&a, &b]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Enter open");
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "No private drafts");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

fn worker(provider: &str, script: &str) -> (Orb, Tmux) {
    let orb = Orb::new();
    let mut config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    config["provider"] = json!(provider);
    config["worker"] = json!([
        "python3",
        format!("{}/tests/fixtures/{script}", env!("CARGO_MANIFEST_DIR"))
    ]);
    fs::write(&orb.config, config.to_string()).unwrap();
    fixture(orb)
}

#[test]
fn simultaneous_questions_in_two_tabs_keep_separate_answers_when_a_third_arrives() {
    let (orb, tm) = worker("codex", "codex_stdio.py");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "Enter open");
    tm.keys(&pane, &["Enter"]);
    orb.run(&["say", "Overlapping questions"]);
    tm.shows(&pane, "Question 2/2");
    tm.keys(&pane, &["i", "workflow", "C-a", "T"]);
    tm.shows(&pane, "Tab 2 · review");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question 2/2");
    tm.keys(&pane, &["Tab", "i", "browser"]);
    tm.shows(&pane, "Question 1/2");
    tm.shows(&pane, "› browser");
    fs::write(orb.dir.join("work/step-permissions"), "").unwrap();
    tm.shows(&pane, "Question 1/3");
    tm.keys(&pane, &["C-a", "N"]);
    tm.shows(&pane, "Question 2/3");
    tm.shows(&pane, "› workflow");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question 2/2");
    tm.keys(&pane, &["C-a", "N"]);
    tm.shows(&pane, "Question 1/2");
    tm.shows(&pane, "› browser");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Turn finished");
    let calls = fs::read_to_string(orb.dir.join("work/calls")).unwrap();
    for answer in [
        "> Open a browser?\n\nbrowser\n",
        "> Which plugin workflow?\n\nworkflow\n",
    ] {
        assert_eq!(calls.matches(answer).count(), 1, "{calls}");
    }
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "No private drafts");
}

#[test]
fn a_resolved_answer_is_recoverable_without_filling_or_sending_to_the_next_question() {
    let (orb, tm) = worker("command", "manual_review_worker.py");
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    orb.run(&["say", "Ask for input"]);
    tm.shows(&pane, "Which suite?");
    tm.keys(&pane, &["i", "stale answer"]);
    tm.shows(&pane, "› stale answer");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i or Enter to answer");
    let status = orb.run(&["status"]);
    let old = &status["summary"]["pending_request"];
    orb.run(&[
        "answer",
        old["turn_id"].as_str().unwrap(),
        old["id"].as_str().unwrap(),
        "unit",
    ]);
    tm.shows(&pane, "Which branch?");
    tm.keys(&pane, &["i", "main"]);
    tm.shows(&pane, "› main");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i or Enter to answer");
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "Private drafts");
    tm.shows(&pane, "stale answer");
    tm.shows(&pane, "main");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "i or Enter to answer");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "› main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Checks passed for main");
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "stale answer");
    tm.shows(&pane, "Answer · devbox/default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Read only");
    tm.shows(&pane, "stale answer");
    let state = orb.run(&["status"]);
    assert_eq!(state["turns"].as_array().unwrap().len(), 3);
    assert!(!state.to_string().contains("stale answer"));
}

#[tokio::test]
async fn a_request_received_without_acknowledgement_is_never_replayed_after_a_restart() {
    use axum::{
        Json, Router,
        routing::{get, post},
    };
    use std::{
        future::{pending, ready},
        time::Duration,
    };

    let (mut orb, tm) = setup();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "unsure delivery"]);
    tm.shows(&pane, "› unsure delivery");
    let config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    let status = orb.run(&["status"]);
    let hosts = orb.run(&["hosts"]);
    let sessions = orb.run(&["list-sessions"]);
    orb.stop();
    // Complete ordinary refreshes, but lose the connection after the
    // receiving side has read the submission and before it can reply.
    let socket = tokio::net::TcpListener::bind(config["listen"].as_str().unwrap())
        .await
        .unwrap();
    let (send, mut received) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new()
        .route("/status", get(move || ready(Json(status.clone()))))
        .route("/hosts", get(move || ready(Json(hosts.clone()))))
        .route("/sessions", get(move || ready(Json(sessions.clone()))))
        .route(
            "/control",
            post(move |Json(input): Json<Value>| {
                send.send(input).unwrap();
                pending::<()>()
            }),
        );
    let server = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    tm.keys(&pane, &["Enter"]);
    let sent = tokio::time::timeout(Duration::from_secs(5), received.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sent["text"], "unsure delivery");
    tm.run(&["kill-pane", "-t", &pane]);
    server.abort();
    let _ = server.await;

    orb.start();
    let reopened = tm.all_threads(&orb, &[]);
    tm.shows(&reopened, "Enter open");
    tm.command(&reopened, "Drafts");
    tm.shows(&reopened, "Uncertain");
    tm.shows(&reopened, "First prompt · devbox/default");
    tm.shows(&reopened, "unsure delivery");
    tm.keys(&reopened, &["Escape"]);
    tm.shows(&reopened, "Enter open");
    tm.keys(&reopened, &["Enter", "i"]);
    tm.shows(&reopened, "Uncertain submission");
    tm.keys(&reopened, &["Enter"]);
    tm.shows(&reopened, "Review this draft in :Drafts before submitting");
    tm.shows(&reopened, "› unsure delivery");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn archived_session_keeps_an_uncreated_prompt_read_only() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n", "still private"]);
    tm.shows(&pane, "› still private");
    orb.run(&["archive-session", "devbox/default"]);
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "Original session unavailable");
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "Drafts");
    tm.shows(&pane, "New prompt · devbox/default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Read only");
    tm.shows(&pane, "still private");
    assert!(!orb.run(&["list"]).to_string().contains("still private"));
}

#[test]
fn discard_removes_the_open_copy_in_an_idle_second_client() {
    let (orb, tm) = setup();
    let (a, b) = two_editors(&orb, &tm, "Write a prompt");
    tm.keys(&a, &["Escape"]);
    tm.command(&a, "DraftDiscard");
    tm.shows(&a, "Discard draft?");
    tm.keys(&a, &["y"]);
    tm.shows(&a, "Draft discarded");
    tm.shows(&b, "i compose");
    tm.keys(&b, &["i", "C-z", "fresh"]);
    tm.shows(&b, "› fresh");
    assert!(!tm.capture(&b).contains("base"));
}
