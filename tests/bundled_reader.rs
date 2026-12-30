//! Exercise the configured reader through the same terminal as an installed plugin.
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

fn install(orb: &Orb) {
    let dir = plug::config(&orb.dir);
    fs::write(
        dir.join("init.lua"),
        r#"require("plug").reader({plugin="mine.lua",view="book"})"#,
    )
    .unwrap();
    fs::write(
        dir.join("plugin/mine.lua"),
        r#"
        local remembered
        orb.ui.reader("book", function(view)
          local label = remembered or "sealed"
          for _, entry in ipairs(view.entries) do
            local body = view.text(entry.id)
            if body then remembered = body; label = body end
          end
          return {{text="Book "..view.address.." "..label}, "transcript", "status"}
        end)
    "#,
    )
    .unwrap();
}

#[test]
fn direct_and_dashboard_use_the_same_configured_reader_and_clean_bypasses_it() {
    let mut orb = Orb::new();
    orb.start();
    install(&orb);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Book devbox/default sealed");
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "[0] default");
    let direct = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&direct, "Book devbox/default sealed");
    let clean = tm.dashboard(&orb, &["--clean", "--thread", "devbox/default"]);
    tm.shows(&clean, "Write a prompt");
    assert!(!tm.capture(&clean).contains("Book "));
}

#[test]
fn preview_permission_cannot_unlock_history_and_revocation_discards_private_lua() {
    let mut orb = Orb::new();
    orb.start();
    install(&orb);
    orb.run(&["say", "Run both suites"]);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    let sealed = "Book devbox/default sealed";
    let granted = "Book devbox/default Now checking integration.";
    tm.shows(&pane, "Now checking integration.");
    tm.command(&pane, "Plug previews mine.lua");
    tm.shows(&pane, "Allow conversation excerpts");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, sealed);
    for action in ["revoke", "workspace", "reload"] {
        tm.command(&pane, "Plug reader mine.lua");
        tm.shows(&pane, "Allow transcript text");
        tm.shows(&pane, "devbox/default");
        tm.keys(&pane, &["y"]);
        tm.shows(&pane, granted);
        match action {
            "workspace" => fs::write(
                orb.dir.join("workspaces.json"),
                r#"{"Studio":["devbox/default"]}"#,
            )
            .unwrap(),
            "reload" => tm.command(&pane, "Plug reload"),
            _ => tm.command(&pane, "Plug unreader mine.lua"),
        };
        tm.shows(&pane, sealed);
        tm.shows(&pane, "Now checking integration.");
    }
}

#[test]
fn disabled_reader_recovers_by_reload_without_replacing_the_dashboard() {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    fs::write(dir.join("init.lua"), "require('plug').reader(false)").unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Reader disabled");
    tm.shows(&pane, ":Plug reload");
    assert!(!tm.capture(&pane).contains("Write a prompt"));
    install(&orb);
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Book devbox/default sealed");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "[0] default");
}

#[test]
fn filtered_lua_dashboard_returns_to_the_same_card_after_a_custom_reader() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Run both suites"]);
    install(&orb);
    let dir = plug::config(&orb.dir);
    fs::write(
        dir.join("init.lua"),
        r#"
        local plug = require("plug")
        plug.dashboard({plugin="home.lua",view="inbox"})
        plug.reader({plugin="mine.lua",view="book"})
    "#,
    )
    .unwrap();
    fs::write(
        dir.join("plugin/home.lua"),
        r#"
        orb.ui.dashboard("inbox", function()
          local buf = orb.buf.get_or_create("inbox", {editable=false})
          return buf, {threads=true,filter=true,regions=function(c,threads,query)
            c:text(1,1,"Inbox ["..query.."]")
            for i,t in ipairs(threads) do
              if query == "" or t.thread_id:sub(-#query) == query then
                local active = c:thread(i,i+1,1,c.width,1)
                c:text(i+1,1,(active and "> " or "  ")..t.thread_id)
              end
            end
          end}
        end)
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Inbox []");
    tm.keys(&pane, &["/", "fault", "Enter"]);
    tm.shows(&pane, "Inbox [fault]");
    tm.shows(&pane, "> default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Book devbox/default sealed");
    tm.shows(&pane, "Now checking integration.");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Inbox [fault]");
    tm.shows(&pane, "> default");
}

#[test]
fn terminal_focus_loss_revokes_granted_text_and_cancels_pending_consent() {
    let mut orb = Orb::new();
    orb.start();
    install(&orb);
    orb.run(&["say", "Run both suites"]);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    let sealed = "Book devbox/default sealed";
    tm.shows(&pane, sealed);
    for confirm in [true, false] {
        tm.command(&pane, "Plug reader mine.lua");
        tm.shows(&pane, "Allow transcript text");
        if confirm {
            tm.keys(&pane, &["y"]);
            tm.shows(&pane, "Book devbox/default Now checking integration.");
        }
        tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[O"]);
        tm.shows(&pane, sealed);
        tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[I"]);
    }
}

fn scripted() -> Orb {
    let mut orb = Orb::new();
    let mut config: serde_json::Value =
        serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    config["provider"] = serde_json::json!("codex");
    config["worker"] = serde_json::json!([
        "python3",
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/codex_stdio.py")
    ]);
    fs::write(&orb.config, config.to_string()).unwrap();
    orb.start();
    install(&orb);
    orb
}

#[test]
fn live_reader_can_follow_or_hold_a_stable_entry_without_receiving_stream_text() {
    let orb = scripted();
    fs::write(
        plug::config(&orb.dir).join("plugin/mine.lua"),
        r#"
        local initial
        orb.ui.reader("book", function(v)
            local state = v.following and "tail" or "history"
            local label = "sealed"
            for _,e in ipairs(v.entries) do
                local text = v.text(e.id)
                if e.kind == "user" and text then label = text end
                if e.kind == "assistant" and #v.entries <= 2 then
                    assert(not text)
                    initial = initial or e.id
                    assert(initial == e.id)
                end
                if e.kind=="approval" then assert(not text) end
                if e.kind=="result" and text then label=text end
            end
            if not v.following then assert(v.anchor and v.line >= 0) end
            return {{text=state.." "..label}, "transcript", "status"}
        end)
    "#,
    )
    .unwrap();
    orb.run(&["say", "Stream and review"]);
    let tm = plug::client(&orb, &orb.dir);
    let at = &["--thread", "devbox/default"];
    let older = tm.dashboard(&orb, at);
    let tail = tm.dashboard(&orb, at);
    tm.shows(&older, "Stream line 59");
    tm.shows(&tail, "Stream line 59");
    tm.keys(&older, &["PPage"]);
    tm.shows(&older, "history sealed");
    let stream = || {
        tm.capture(&older)
            .lines()
            .filter(|l| l.contains("Stream line "))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let frozen = stream();
    assert!(!frozen.is_empty());
    tm.command(&tail, "Plug reader mine.lua");
    tm.shows(&tail, "Allow transcript text");
    tm.keys(&tail, &["y"]);
    tm.shows(&tail, "tail Stream and review");
    fs::write(orb.dir.join("work/step-stream"), "").unwrap();
    tm.shows(&tail, "More output 59");
    tm.shows(&older, "25% used");
    assert_eq!(stream(), frozen);
    fs::write(orb.dir.join("work/step-review"), "").unwrap();
    tm.shows(&tail, "tail Review version 2");
    tm.shows(&tail, "1 Allow once");
    tm.keys(&tail, &["1"]);
    tm.shows(&tail, "[Accept]");
    tm.keys(&tail, &["Enter"]);
    tm.shows(&tail, "Done");
    tm.shows(&older, "history sealed");
}

#[test]
fn cycling_questions_updates_only_the_selected_handle() {
    let orb = scripted();
    fs::write(
        plug::config(&orb.dir).join("plugin/mine.lua"),
        r#"
        orb.ui.reader("book", function(v)
            local number, selected = 0, 0
            for _,e in ipairs(v.entries) do
                if e.kind == "question" then
                    assert(v.text(e.id) == nil)
                    number = number + 1
                    if v.target == e.id then selected = number end
                end
            end
            return {{text="Selected request "..selected}, "transcript", "status"}
        end)
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    orb.run(&["say", "Overlapping questions"]);
    tm.shows(&pane, "Question 2/2");
    tm.shows(&pane, "Selected request 2");
    tm.command(&pane, "Plug reader mine.lua");
    tm.shows(&pane, "Allow transcript text");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Selected request 2");
    tm.keys(&pane, &["Tab"]);
    tm.shows(&pane, "Question 1/2");
    tm.shows(&pane, "Selected request 1");
    assert_eq!(
        orb.run(&["status"])["turns"][0]["requests"][0]["state"],
        "open"
    );
}
