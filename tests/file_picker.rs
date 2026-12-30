//! Exercise file completion through the real composer, worker and tmux.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use serde_json::json;
use std::fs;

#[test]
fn returning_after_space_reopens_the_query_and_replaces_the_whole_path() {
    let mut orb = Orb::new();
    for file in ["main.rs", "map.rs"] {
        fs::write(orb.dir.join("work").join(file), "").unwrap();
    }
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "Find @mn"]);
    tm.shows(&pane, "› main.rs");
    tm.keys(&pane, &["Space"]);
    tm.shows(&pane, "Enter send");
    tm.keys(&pane, &["Left"]);
    tm.shows(&pane, "› main.rs");
    tm.keys(&pane, &["Left", "ap"]);
    tm.shows(&pane, "› map.rs");
    tm.keys(&pane, &["Tab", "next"]);
    tm.shows(&pane, "Find @map.rs next");
    tm.keys(
        &pane,
        &["End", "Left", "Left", "Left", "Left", "Left", "Left"],
    );
    tm.shows(&pane, "› map.rs");
    tm.keys(&pane, &["Tab", "!"]);
    tm.shows(&pane, "Find @map.rs! next");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn returning_to_a_path_preserves_punctuation_and_adjacent_references() {
    let mut orb = Orb::new();
    for file in ["alpha.txt", "beta.txt"] {
        fs::write(orb.dir.join("work").join(file), "").unwrap();
    }
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "See (@alp)", "Left", "Tab"]);
    tm.shows(&pane, "See (@alpha.txt)");
    tm.keys(&pane, &["C-u", "Try @alp,@bet done", "Home"]);
    tm.keys(&pane, &["Right"; 8]);
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "Try @alpha.txt,@bet done");
    tm.keys(&pane, &["Right"; 5]);
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "Try @alpha.txt,@beta.txt done");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn escape_followed_immediately_by_left_moves_inside_the_path() {
    let mut orb = Orb::new();
    fs::write(orb.dir.join("work/alpha.txt"), "").unwrap();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "Open @alp"]);
    tm.shows(&pane, "› alpha.txt");
    tm.keys(&pane, &["Escape", "Left", "Tab"]);
    tm.shows(&pane, "Open @alpha.txt");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn reentering_a_completed_reference_preserves_neighbors_and_undo() {
    let mut orb = Orb::new();
    for file in ["old.rs", "new.rs"] {
        fs::write(orb.dir.join("work").join(file), "").unwrap();
    }
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "@old", "Tab", "and @old", "Tab", "today"]);
    tm.shows(&pane, "@old.rs and @old.rs today");
    tm.keys(&pane, &["Home", "Right", "nw"]);
    tm.shows(&pane, "› new.rs");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "@new.rs and @old.rs today");
    tm.keys(&pane, &["C-z"]);
    tm.shows(&pane, "@nwold.rs and @old.rs today");
    tm.shows(&pane, "Enter send");
    tm.keys(&pane, &["C-y", "!"]);
    tm.shows(&pane, "@new.rs! and @old.rs today");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn backspacing_the_separator_reopens_a_quoted_path_and_escape_stays_closed() {
    let mut orb = Orb::new();
    fs::write(orb.dir.join("work/Зима notes.md"), "").unwrap();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "Read @зnt", "Tab"]);
    tm.shows(&pane, "Read @\"Зима notes.md\"");
    tm.shows(&pane, "Enter send");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "› Зима notes.md");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Enter send");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "Read @\"Зима notes.md\"!");
    tm.shows(&pane, "Enter send");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn new_prompt_selects_relative_paths_without_creating_a_thread() {
    let mut orb = Orb::new();
    let root = orb.dir.join("work");
    fs::create_dir(root.join("src")).unwrap();
    for file in ["src/Alpha.rs", "src/Alpine.rs", "src/Alps.rs"] {
        fs::write(root.join(file), "contents stay private").unwrap();
    }
    fs::write(root.join(".gitignore"), "src/Alps.rs\n").unwrap();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["n", "Check @"]);
    tm.shows(&pane, "› src/Alpha.rs");
    tm.keys(&pane, &["salprs"]);
    tm.shows(&pane, "  src/Alpine.rs");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains("Alps.rs") && !frame.contains("contents stay private"),
        "{frame}"
    );
    tm.keys(&pane, &["Down"]);
    tm.shows(&pane, "› src/Alpine.rs");
    tm.keys(&pane, &["Up", "Enter", "and @alpn"]);
    tm.shows(&pane, "› src/Alpine.rs");
    tm.keys(&pane, &["Tab", "together"]);
    tm.shows(&pane, "Check @src/Alpha.rs and @src/Alpine.rs together");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
}

#[test]
fn completion_in_the_middle_preserves_text_caret_and_one_step_undo() {
    let mut orb = Orb::new();
    fs::write(orb.dir.join("work/Зима notes.md"), "").unwrap();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--clean", "--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(
        &pane,
        &[
            "i",
            "See  today",
            "Home",
            "Right",
            "Right",
            "Right",
            "Right",
            "@змн",
        ],
    );
    tm.shows(&pane, "No matching files");
    tm.keys(&pane, &["BSpace", "nt"]);
    tm.shows(&pane, "› Зима notes.md");
    tm.keys(&pane, &["Tab", "C-z"]);
    tm.shows(&pane, "See @змnt today");
    tm.keys(&pane, &["C-y", "!"]);
    tm.shows(&pane, "See @\"Зима notes.md\"! today");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}

#[test]
fn escape_and_no_match_preserve_literal_input_in_replies() {
    let mut orb = Orb::new();
    fs::write(orb.dir.join("work/main.rs"), "").unwrap();
    orb.start();
    orb.run(&["say", "Run both suites"]);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "dev@main.rs"]);
    tm.shows(&pane, "dev@main.rs");
    assert!(!tm.capture(&pane).contains("› main.rs"));
    tm.keys(&pane, &[" @unknown"]);
    tm.shows(&pane, "No matching files");
    tm.keys(&pane, &["Enter", "Escape"]);
    tm.shows(&pane, "Enter send");
    tm.keys(&pane, &[" @mr"]);
    tm.shows(&pane, "› main.rs");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Enter send");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "dev@main.rs @unknown @mr!");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn vim_insert_completes_in_the_current_directory_and_sends_only_the_path() {
    let mut orb = Orb::new();
    let root = orb.dir.join("work");
    fs::create_dir(root.join("project")).unwrap();
    fs::write(root.join("outside.txt"), "").unwrap();
    fs::write(root.join("project/inside.txt"), "file contents").unwrap();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("plugin/modal.lua"),
        r#"
        orb.ui.composer("modal", function(v)
            return {vim=true,rows={"editor","controls"}}
        end)
    "#,
    )
    .unwrap();
    fs::write(
        config.join("init.lua"),
        "require('plug').composer({plugin='modal.lua',view='modal'})",
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "i", "/cd project", "Enter"]);
    tm.shows(&pane, "Working directory");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["i", "Explain @"]);
    tm.shows(&pane, "› inside.txt");
    assert!(!tm.capture(&pane).contains("outside.txt"));
    tm.keys(&pane, &["ins", "Tab", "please"]);
    tm.shows(&pane, "Explain @inside.txt please");
    tm.shows(&pane, "INSERT");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["0", "w", "a"]);
    tm.shows(&pane, "› inside.txt");
    tm.keys(&pane, &["Tab", "Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Waiting for you");
    let launch: serde_json::Value =
        serde_json::from_slice(&fs::read(orb.dir.join("launches")).unwrap()).unwrap();
    assert_eq!(
        launch,
        json!([
            "devbox/default",
            "Explain @inside.txt please",
            root.join("project")
        ])
    );
    fs::write(orb.dir.join("finish"), "").unwrap();
}

#[test]
fn rapid_completion_uses_the_current_query_even_outside_the_initial_page() {
    let mut orb = Orb::new();
    let root = orb.dir.join("work");
    for i in 0..110 {
        fs::write(root.join(format!("a{i:03}")), "").unwrap();
    }
    fs::write(root.join("amn"), "").unwrap();
    fs::write(root.join("main.rs"), "").unwrap();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "@"]);
    tm.shows(&pane, "› amn");
    tm.keys(&pane, &["mn", "Enter", "then @main", "Tab", "done"]);
    tm.shows(&pane, "@main.rs then @main.rs done");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}
