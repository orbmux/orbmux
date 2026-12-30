//! Exercise lifecycle hooks and host-owned state in an isolated tmux client.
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
use std::{fs, path::PathBuf};
use tmux::Tmux;

fn setup(name: &str, body: &str, options: &str) -> (Orb, Tmux, String, PathBuf) {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        format!(
            r#"local plug = require("plug")
            plug.setup({{ {{ dir = "{name}.orbmux", name = "{name}" }} }})
            {options}"#,
        ),
    )
    .unwrap();
    let dir = config.join(format!("{name}.orbmux/plugin"));
    fs::create_dir_all(&dir).unwrap();
    let script = dir.join(format!("{name}.lua"));
    fs::write(&script, body).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    tm.run(&[
        "set-environment",
        "-g",
        "EDITOR",
        r#"sh -c 'sed -i "s/^private-66.*/& edited/" "$1"' editor"#,
    ]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    (orb, tm, pane, script)
}

#[test]
fn columns_survive_a_failed_restore_and_retry_in_two_tabs() {
    let columns = include_str!("../examples/columns.orbmux/plugin/columns.lua");
    let (_orb, tm, pane, script) = setup("columns", columns, "");
    tm.command(&pane, "Columns");
    tm.shows(&pane, "> Plan [-]");
    tm.keys(&pane, &["l", "x"]);
    tm.shows(&pane, "> Build [+]");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Tab 2 · review");
    tm.command(&pane, "Columns");
    tm.shows(&pane, "> Plan [-]");
    tm.keys(&pane, &["x"]);
    tm.shows(&pane, "> Plan [+]");
    tm.shows(&pane, "Build [-]");

    fs::write(&script, columns.replace("Columns v1", "Columns v2")).unwrap();
    tm.command(&pane, "Plug reload columns");
    tm.shows(&pane, "Columns v2");
    tm.shows(&pane, "> Plan [+]");
    tm.shows(&pane, "Build [-]");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "Columns v2");
    tm.shows(&pane, "> Build [+]");
    tm.shows(&pane, "Plan [-]");

    let next = columns.replace("Columns v1", "Columns v3");
    fs::write(
        &script,
        next.replace("old.version == 1", "old.version == 2"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload columns");
    tm.shows(&pane, "Reload failed · columns");
    tm.shows(&pane, "Columns v2");
    tm.shows(&pane, "> Build [+]");
    // The old key still works. A retry must save this new state, too.
    tm.keys(&pane, &["l", "x"]);
    tm.shows(&pane, "> Review [+]");
    fs::write(&script, next).unwrap();
    tm.command(&pane, "Plug reload columns");
    tm.shows(&pane, "Columns v3");
    tm.shows(&pane, "> Review [+]");
    tm.shows(&pane, "Build [+]");
    tm.command(&pane, "Tab next");
    tm.shows(&pane, "Tab 2 · review");
    tm.shows(&pane, "Columns v3");
    tm.shows(&pane, "> Plan [+]");
    tm.shows(&pane, "Build [-]");
    tm.shows(&pane, "Review [-]");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Columns");
    tm.shows(&pane, "> Plan [-]");
}

const DESK: &str = r#"
    local reloads, excerpt
    orb.lifecycle({
        on_load = function()
            assert(reloads == nil)
            reloads = 0
        end,
        on_save = function()
            return {version = 1, reloads = reloads, excerpt = excerpt}
        end,
        on_restore = function(old)
            assert(reloads == 0 and old.version == 1)
            for key in pairs(old) do
                assert(key == "version" or key == "reloads")
            end
            reloads = old.reloads + 1
        end,
        on_unload = function() assert(not excerpt) end,
    })

    orb.view.define("notes", function()
        local title = "Notes #" .. reloads
        return orb.buf.get_or_create("notes", {text="seed"}), {render=function(c)
            c:text(1, 1, title)
            c:buffer(2, 1, c.width, c.height - 1)
        end}
    end)
    orb.command("Notes", function() orb.view.show("notes") end)
    orb.ui.composer("reply", function(view)
        assert(not orb.draft.current())
        return {rows={{text="Compose #" .. reloads}, "editor", "controls"}}
    end)

    local opened = 0
    orb.on("ThreadEnter", function() opened = opened + 1 end)
    orb.command("Observed", function()
        orb.ui.threads({title="Opened " .. opened, filter=function() return true end})
    end)
    orb.view.define("inbox", function()
        local title = "Inbox #" .. reloads
        local buf = orb.buf.get_or_create("inbox", {editable=false})
        orb.keymap.set("j", function(ctx)
            return ctx.regions[#ctx.regions].id
        end, {buffer=buf})
        return buf, {filter=true, threads=true, regions=function(c, threads, query)
            c:text(1, 1, title .. " [" .. query .. "]")
            for i, t in ipairs(threads) do
                excerpt = t.last_user_message or excerpt
                local name = t.thread_name
                if name:sub(1, #query) == query and name ~= "HIDDEN" then
                    local selected = c:thread(i, i + 1, 1, c.width, 1)
                    c:text(i + 1, 1, (selected and "> " or "  ") .. name)
                end
            end
            if excerpt then c:text(#threads + 2, 1, "Excerpt: " .. excerpt) end
        end}
    end)
    orb.command("Inbox", function() orb.view.show("inbox") end)
"#;

#[test]
fn reload_preserves_two_carets_shared_undo_and_a_private_composer() {
    let (orb, tm, pane, script) = setup(
        "desk",
        DESK,
        r#"plug.composer({plugin="desk", view="reply"})"#,
    );
    tm.run(&["resize-window", "-t", &pane, "-x", "180"]);
    tm.keys(&pane, &["0"]);
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["i", "private-66"]);
    tm.shows(&pane, "› private-66");
    tm.shows(&pane, "Compose #0");
    tm.keys(&pane, &["C-a", "%"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.command(&pane, "Notes");
    tm.shows(&pane, "Notes #0");
    tm.keys(&pane, &["i", "alpha ", "Escape"]);
    tm.shows(&pane, "alpha seed");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["0ll"]);
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Tab 2 · review");
    tm.command(&pane, "Notes");
    tm.shows(&pane, "alpha seed");
    tm.keys(&pane, &["0llll"]);

    // A replacement may not submit the hidden tab's pending prompt.
    fs::write(
        &script,
        DESK.replace("reloads = old.reloads + 1", "orb.draft.current():submit()"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload desk");
    tm.shows(&pane, "Reload failed · desk");
    tm.shows(&pane, "Notes #0");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "git version");
    tm.shows(&pane, "on_restore");
    assert!(!tm.capture(&pane).contains("private-66"));
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "alpha seed");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Compose #0");
    tm.shows(&pane, "› private-66");
    tm.command(&pane, "Tab next");
    tm.shows(&pane, "Tab 2 · review");
    tm.shows(&pane, "Notes #0");

    fs::write(&script, DESK).unwrap();
    tm.command(&pane, "Plug reload desk");
    tm.shows(&pane, "Notes #1");
    tm.shows(&pane, "alpha seed");
    assert!(!tm.capture(&pane).contains("private-66"));
    tm.keys(&pane, &["i", "!", "Escape"]);
    tm.shows(&pane, "alph!a seed");
    tm.shows(&pane, "NORMAL");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "Notes #1");
    tm.shows(&pane, "Compose #1");
    tm.shows(&pane, "› private-66");
    tm.keys(&pane, &["i", "?", "Escape"]);
    tm.shows(&pane, "al?ph!a seed");
    tm.shows(&pane, "NORMAL");
    // Undo both post-reload inserts and the original pre-reload edit.
    tm.keys(&pane, &["u"]);
    tm.shows(&pane, "alph!a seed");
    tm.keys(&pane, &["u"]);
    tm.shows(&pane, "alpha seed");
    tm.keys(&pane, &["u"]);
    native::until(
        || tm.capture(&pane),
        |frame| frame.contains("seed") && !frame.contains("alpha seed"),
    );
    tm.keys(&pane, &["C-a", "Left", "C-g"]);
    tm.shows(&pane, "› private-66 edited");
    let status = orb.run(&["status"]);
    assert_eq!(status["turns"], serde_json::json!([]));
    assert!(!status.to_string().contains("private-66"));
}

#[test]
fn reload_keeps_each_filter_and_never_activates_a_replacement_thread() {
    let (orb, tm, pane, script) = setup("desk", DESK, "");
    for name in ["Archive", "Arts"] {
        orb.run(&[
            "park",
            "private prompt",
            "--session",
            "devbox/default",
            "--name",
            name,
        ]);
    }
    tm.shows(&pane, "Arts");
    tm.command(&pane, "Inbox");
    tm.shows(&pane, "Inbox #0 []");
    tm.keys(&pane, &["/Ar", "Enter"]);
    tm.shows(&pane, "Inbox #0 [Ar]");
    tm.shows(&pane, "> Archive");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Arts");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Tab 2 · review");
    tm.command(&pane, "Inbox");
    tm.shows(&pane, "Inbox #0 []");
    tm.keys(&pane, &["/A", "Enter"]);
    tm.shows(&pane, "Inbox #0 [A]");
    tm.shows(&pane, "> Archive");

    tm.command(&pane, "Plug reload desk");
    tm.shows(&pane, "Inbox #1 [A]");
    tm.shows(&pane, "> Archive");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Saved draft");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Inbox #1 [A]");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Inbox #1 [Ar]");
    tm.shows(&pane, "> Arts");

    fs::write(&script, DESK.replace("HIDDEN", "Arts")).unwrap();
    tm.command(&pane, "Plug reload desk");
    tm.shows(&pane, "Inbox #2 [Ar]");
    let frame = tm.capture(&pane);
    assert!(
        frame.contains("Archive") && !frame.contains("> Archive") && !frame.contains("Arts"),
        "{frame}"
    );
    tm.keys(&pane, &["Enter"]);
    tm.command(&pane, "Observed");
    tm.shows(&pane, "Opened 0");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn a_view_that_read_an_excerpt_restarts_without_exporting_its_state_or_grant() {
    let (orb, tm, pane, _script) = setup("desk", DESK, "");
    orb.run(&["say", "Run both suites"]);
    tm.command(&pane, "Inbox");
    tm.shows(&pane, "Inbox #0 []");
    tm.command(&pane, "Plug reload desk");
    tm.shows(&pane, "Inbox #1 []");
    tm.command(&pane, "Plug previews desk");
    tm.shows(&pane, "Allow conversation excerpts");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Excerpt: Run both suites");

    // The old save hook would include the excerpt. The successor rejects
    // any snapshot containing that field, so it must start clean instead.
    tm.command(&pane, "Plug reload desk");
    tm.shows(&pane, "Inbox #0 []");
    orb.run(&["rename-thread", "updated"]);
    tm.shows(&pane, "> updated");
    assert!(!tm.capture(&pane).contains("Run both suites"));
    tm.command(&pane, "Plug previews desk");
    tm.shows(&pane, "Allow conversation excerpts");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Inbox #0 []");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "git version");
    let health = tm.capture(&pane);
    assert!(
        !health.contains("Run both suites") && !health.contains("on_unload"),
        "{health}"
    );
}
