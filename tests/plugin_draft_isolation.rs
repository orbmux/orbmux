//! Real plugin trust decisions and client boundaries for private draft access.
mod common;
#[allow(dead_code)]
#[path = "common/git.rs"]
mod git;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use serde_json::{Value, json};
use std::{fs, process::Command};
use tmux::Tmux;

fn command(tm: &Tmux, pane: &str, name: &str) {
    tm.keys(pane, &["C-o"]);
    tm.run(&["send-keys", "-t", pane, "-l", name]);
    tm.keys(pane, &["Enter"]);
}

fn confirm(tm: &Tmux, pane: &str) {
    tm.keys(pane, &["End"]);
    tm.shows(pane, "y allow");
    tm.keys(pane, &["y"]);
    tm.shows(pane, "Draft access granted");
}

#[test]
fn installed_formatter_review_includes_the_local_module_and_rechecks_its_bytes() {
    // The Git fixture uses a local upload-pack server exclusively.
    let repo = git::Repo::new();
    let commit = repo.commit(
        "plugin/formatter.lua",
        r#"
        local format = require("formatter")
        orb.command("Decorate", function()
          local d = assert(orb.draft.current())
          local text = assert(d:read())
          assert(d:replace(0, #text, format(text)))
        end)
    "#,
    );
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"
        require("plug").setup({
          {"alice/waiting.orbmux", dependencies={{dir="Library"}}}
        })
    "#,
    )
    .unwrap();
    let library = config.join("Library");
    fs::create_dir_all(library.join("lua")).unwrap();
    fs::create_dir_all(library.join("plugin")).unwrap();
    fs::write(
        library.join("plugin/init.lua"),
        r#"
        orb.command("LibraryWrite", function()
          assert(orb.draft.current()):insert(0, "wrong owner ")
        end)
    "#,
    )
    .unwrap();
    let helper = library.join("lua/formatter.lua");
    fs::write(
        &helper,
        "return function(text) return '[' .. text .. ']' end",
    )
    .unwrap();

    let tm = plug::client(&orb, &orb.dir);
    let mut cmd = Command::new("git");
    repo.env(&mut cmd);
    for (name, value) in cmd.get_envs() {
        tm.run(&[
            "set-environment",
            "-g",
            name.to_str().unwrap(),
            value.unwrap().to_str().unwrap(),
        ]);
    }
    let install = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        &format!(
            "'{}' plug install; echo exit=$?; exec cat",
            env!("CARGO_BIN_EXE_orbmux")
        ),
    ]);
    tm.shows(&install, "Confirm");
    tm.keys(&install, &["y", "Enter"]);
    tm.shows(&install, "exit=0");

    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "i compose");
    tm.keys(&pane, &["i", "private"]);
    command(&tm, &pane, "Decorate");
    tm.shows(&pane, "No draft grant");
    command(&tm, &pane, "Plug draft waiting.orbmux read edit");
    tm.shows(&pane, "Allow private draft access?");
    tm.shows(&pane, "alice/waiting.orbmux");
    tm.shows(&pane, "Library");
    tm.shows(&pane, "sha256");
    assert!(
        tm.capture(&pane)
            .split_whitespace()
            .collect::<String>()
            .contains(&commit)
    );
    confirm(&tm, &pane);
    command(&tm, &pane, "Decorate");
    tm.shows(&pane, "› [private]");
    // Modules can run inside the reviewed state. The library's own commands
    // are a separate Lua instance and need their own review.
    command(&tm, &pane, "LibraryWrite");
    tm.shows(&pane, "No draft grant");
    fs::write(&helper, "return function(text) return 'changed' end").unwrap();
    command(&tm, &pane, "Decorate");
    tm.shows(&pane, "Draft access expired");
    tm.shows(&pane, "› [private]");
    assert!(orb.run(&["status"])["turns"].as_array().unwrap().is_empty());
}

#[test]
fn another_client_and_a_new_view_of_the_same_document_cannot_reuse_a_grant() {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"
        require("plug").tabs({keys = {["<prefix>T"]="new review", ["<prefix>N"]="next"}})
    "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/note.lua"),
        r#"
        orb.command("Tag", function() assert(orb.draft.current()):insert(0, "tag ") end)
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    let first = tm.all_threads(&orb, &[]);
    tm.shows(&first, "Enter open");
    tm.keys(&first, &["Enter", "i", "memo"]);
    command(&tm, &first, "Plug draft note.lua edit");
    tm.shows(&first, "Allow private draft access?");
    confirm(&tm, &first);
    command(&tm, &first, "Tag");
    tm.shows(&first, "› tag memo");

    let other = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&other, "i compose");
    tm.keys(&other, &["i"]);
    tm.shows(&other, "› tag memo");
    command(&tm, &other, "Tag");
    tm.shows(&other, "No draft grant");

    tm.keys(&first, &["C-a", "T"]);
    tm.shows(&first, "Tab 2 · review");
    tm.keys(&first, &["Enter", "i"]);
    tm.shows(&first, "› tag memo");
    command(&tm, &first, "Tag");
    tm.shows(&first, "No draft grant");
    tm.keys(&first, &["C-a", "N"]);
    tm.shows(&first, "Tab 1 · main");
    command(&tm, &first, "Tag");
    tm.shows(&first, "No draft grant");
    tm.shows(&first, "› tag memo");

    // Keep the same pane, loaded plugin and session. A different target
    // never inherits the grant, even when both readers use the same host.
    command(&tm, &first, "Plug draft note.lua edit");
    tm.shows(&first, "Allow private draft access?");
    confirm(&tm, &first);
    let row = orb.run(&[
        "park",
        "Open command session",
        "--name",
        "second thread",
        "--session",
        "devbox/default",
    ]);
    let key = format!("devbox/{}", row["thread_id"].as_str().unwrap());
    orb.run(&["--thread", &key, "send"]);
    tm.keys(&first, &["Escape"]);
    tm.shows(&first, "i compose");
    tm.keys(&first, &["BSpace"]);
    tm.shows(&first, "second thread");
    tm.keys(&first, &["Down", "Enter"]);
    tm.shows(&first, "Open command session");
    tm.keys(&first, &["i", "other"]);
    tm.shows(&first, "› other");
    command(&tm, &first, "Tag");
    tm.shows(&first, "No draft grant");
    tm.shows(&first, "› other");
}

#[test]
fn synthetic_events_and_fixtures_never_inherit_even_an_active_submit_grant() {
    let mut orb = Orb::new();
    orb.start();
    let script = plug::config(&orb.dir).join("plugin/probe.lua");
    fs::write(
        &script,
        r#"
        local remembered, label
        orb.command("Remember", function()
          remembered = assert(orb.draft.current()):read()
          assert(remembered)
        end)
        orb.on("WindowFocused", function()
          assert(not orb.draft.current())
          orb.emit("probe.lua:Submit", {foreground=true, submit=true, target="devbox/default"})
        end)
        orb.on("probe.lua:Submit", function(e)
          assert(e.data.foreground and e.data.submit)
          assert(not orb.draft.current())
          label = "no authority"
        end)
        orb.ui.statusline(function()
          assert(not orb.draft.current())
          return remembered or label or "waiting"
        end)
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "i compose");
    let marker = "DRAFT_PRIVATE_FIXTURE_MARKER";
    tm.keys(&pane, &["i", marker]);
    command(&tm, &pane, "Plug draft probe.lua read submit");
    tm.shows(&pane, "Allow private draft access?");
    confirm(&tm, &pane);
    command(&tm, &pane, "Remember");
    tm.shows(&pane, "Draft command complete");
    let fixture = orb.dir.join("fixture.json");
    fs::write(
        &fixture,
        json!({
            "previews": true,
            "threads":[{"execution_host":"devbox","thread_id":"default"}],
            "events":[{"name":"WindowFocused","window":"source"}]
        })
        .to_string(),
    )
    .unwrap();
    let output = plug::shell(&orb)
        .args(["plug", "test"])
        .arg(&script)
        .arg("--fixture")
        .arg(&fixture)
        .arg("--statusline")
        .output()
        .unwrap();
    for bytes in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(bytes).contains(marker));
    }
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap()["text"],
        "no authority"
    );
    let state = orb.run(&["status"]);
    assert!(!state.to_string().contains(marker));
    assert_eq!(state["turns"], json!([]));
}
