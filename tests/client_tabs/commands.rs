use super::{plug, setup};
use std::fs;

#[test]
fn tab_names_complete_and_duplicate_names_do_not_replace_an_existing_tab() {
    let (orb, tm) = setup();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        "require('plug').tabs({name='work'})",
    )
    .unwrap();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Tab 1 · work");
    tm.command(&pane, "Tab new");
    tm.shows(&pane, "Tab 2 · tab2");
    tm.command(&pane, "Tab rename work");
    tm.shows(&pane, "already exists");
    tm.keys(&pane, &[":Tab select wo", "Tab", "Enter"]);
    tm.shows(&pane, "Tab 1 · work");
    tm.command(&pane, "Tab new tab2");
    tm.shows(&pane, "already exists");
    tm.command(&pane, "Tab close");
    tm.shows(&pane, "Close tab?");
    tm.keys(&pane, &["n"]);
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Tab 2 · tab2");
}

#[test]
fn tab_help_and_config_are_available_without_loading_plugins() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Tab");
    tm.shows(&pane, ":Tab new review");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "require(\"plug\").tabs");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
}

#[test]
fn health_explains_which_tab_chords_override_plugins_and_layouts() {
    let (orb, tm) = setup();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"
        local plug = require('plug')
        plug.tabs({keys={['<prefix>T']='new review', ['<prefix>z']='new ignored'}})
        plug.layout({name='home', plugin='tools.lua', view='home', keys={['<prefix>T']='split'}})
    "#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/tools.lua"),
        r#"
        orb.ui.dashboard("home", function()
          return orb.buf.get_or_create("home", {text="Start here"})
        end)
        orb.command("Tools", function() end)
        orb.keymap.set("<prefix>T", "<cmd>Tools<cr>")
    "#,
    )
    .unwrap();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Start here");
    tm.keys(&pane, &["C-a", "T"]);
    tm.shows(&pane, "Tab 2 · review");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "built-in panes takes priority over plug.tabs");
    tm.shows(&pane, "plug.tabs takes priority over plug.layout");
    tm.shows(&pane, "plug.tabs takes priority over tools.lua");
}

#[test]
fn a_hidden_panel_cannot_open_another_thread_under_its_old_cursor() {
    let (orb, tm) = setup();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        include_str!("../../examples/tabs/init.lua"),
    )
    .unwrap();
    let script = format!(
        "{}\n{}",
        super::VIEWS,
        r#"
        orb.command("CheckOpens", function()
          orb.ui.threads({title="Confirmed " .. opened, filter=function() return true end})
        end)
    "#
    );
    fs::write(config.join("plugin/review.lua"), script).unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Observed");
    tm.shows(&pane, "devbox/default");
    tm.keys(&pane, &["C-a", "T"]);
    tm.shows(&pane, "Tab 2 · tab2");
    orb.run(&[
        "park",
        "private replacement prompt",
        "--session",
        "devbox/default",
        "--name",
        "replacement",
    ]);
    orb.run(&["archive-thread"]);
    tm.keys(&pane, &["C-a", "P"]);
    tm.shows(&pane, "replacement");
    tm.keys(&pane, &["Enter", ":CheckOpens", "Enter"]);
    tm.shows(&pane, "Confirmed 0");
    assert!(!tm.capture(&pane).contains("private replacement prompt"));
}

#[test]
fn a_first_layout_adopts_both_tabs_views_of_the_same_draft() {
    let (orb, tm) = setup();
    orb.run(&["say", "Open command session"]);
    let config = plug::config(&orb.dir);
    fs::write(config.join("plugin/review.lua"), super::VIEWS).unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    for (i, text) in ["one", "two"].into_iter().enumerate() {
        if i > 0 {
            tm.command(&pane, "Tab new");
            tm.shows(&pane, "Tab 2 · tab2");
        }
        tm.keys(&pane, &["Enter"]);
        tm.shows(&pane, "Turn finished");
        tm.keys(&pane, &["i", text, "F5"]);
        tm.shows(&pane, "Local draft");
    }
    fs::write(config.join("init.lua"), super::LAYOUT).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Pane 2 · notes");
    tm.shows(&pane, "Local draft");
    tm.keys(&pane, &["i", "!"]);
    tm.shows(&pane, "› onetwo!");
    tm.keys(&pane, &["C-a", "P", "i", "!"]);
    tm.shows(&pane, "› onetwo!!");
}

#[test]
fn returning_to_a_reader_rechecks_saved_drafts_before_editing() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Write a prompt");
    tm.command(&pane, "Tab new");
    tm.shows(&pane, "Tab 2 · tab2");
    let other = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&other, "Write a prompt");
    tm.keys(&other, &["i", "private parked text", "F5"]);
    tm.shows(&other, "Saved draft");
    tm.keys(&pane, &[":Tab prev", "Enter", "i", "!!!"]);
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "Saved draft");
    tm.shows(&pane, "private parked text");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}
