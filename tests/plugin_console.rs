//! Console input is local to the operator's client, even over an open prompt.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

fn dashboard() -> (Orb, Tmux, String) {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    (orb, tm, pane)
}

fn unchanged(orb: &Orb) {
    let status = orb.run(&["status"]);
    assert!(status["turns"].as_array().unwrap().is_empty(), "{status}");
    assert!(status["draft"].is_null(), "{status}");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn both_spellings_take_priority_and_complete_to_different_commands() {
    let mut orb = Orb::new();
    orb.start();
    fs::write(
        plug::config(&orb.dir).join("plugin/clash.lua"),
        r#"
        orb.command("lua", function() orb.log.error("lower ran") end)
        orb.command("Lua", function() orb.log.error("upper ran") end)
        "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug health");
    for name in ["lua", "Lua"] {
        tm.shows(
            &pane,
            &format!(":{name}: built-in takes priority over clash.lua"),
        );
    }
    tm.keys(&pane, &["q", ":lu", "Tab"]);
    tm.shows(&pane, ":lua");
    tm.keys(&pane, &[" =orb.api_version", "Enter"]);
    tm.shows(&pane, "Lua result");
    let result = tm.capture(&pane);
    assert!(result.lines().any(|line| line.trim() == "1"), "{result}");
    tm.keys(&pane, &[":Lu", "Tab"]);
    tm.shows(&pane, ":Lua");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Lua scratch");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Messages plugin=clash.lua");
    tm.shows(&pane, "No matching messages");
    unchanged(&orb);
}

#[test]
fn vim_evaluates_only_the_edited_line_or_visual_range_and_restores_the_composer() {
    let (orb, tm, pane) = dashboard();
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Enter open");
    tm.keys(&pane, &["Enter", "i", "private unsent prompt"]);
    tm.shows(&pane, "› private unsent prompt");
    tm.keys(&pane, &["C-o", "lua print(orb.draft.current())", "Enter"]);
    tm.shows(&pane, "Lua error");
    assert!(!tm.capture(&pane).contains("private unsent prompt"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "› private unsent prompt");
    tm.keys(&pane, &["C-o", "Lua", "Enter"]);
    tm.shows(&pane, "Lua scratch");
    assert!(!tm.capture(&pane).contains("private unsent prompt"));
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "INSERT");
    // Both sides of the intended Visual range are invalid Lua. A larger or
    // smaller selection fails to parse or produces a different result.
    let span = "total=(total or 0)+1;print('part-'..(answer+total))";
    let paste = format!(
        "\x1b[200~guard=true\r\nanswer=4;print('line-'..answer)\r[{span}]\r:ThreadNew\x1b[201~"
    );
    tm.run(&["send-keys", "-t", &pane, "-l", &paste]);
    tm.shows(&pane, ":ThreadNew");
    tm.shows(&pane, "guard=true");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["g", "g", "j", "0", "7", "l", "a", "2", "Escape"]);
    tm.shows(&pane, "answer=42;");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "line-42");
    tm.keys(
        &pane,
        &["j", "0", "l", "v", &(span.len() - 1).to_string(), "l"],
    );
    tm.shows(&pane, "VISUAL");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "part-43");
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "› private unsent prompt");
    tm.keys(
        &pane,
        &[
            "C-o",
            "lua print('proof-'..tostring(guard)..'-'..total)",
            "Enter",
        ],
    );
    tm.shows(&pane, "proof-nil-1");
    assert!(!tm.capture(&pane).contains("private unsent prompt"));
    tm.keys(&pane, &["q", "!"]);
    tm.shows(&pane, "› private unsent prompt!");
    unchanged(&orb);
}

#[test]
fn globals_and_result_history_are_client_local_and_reset_together() {
    let (orb, tm, pane) = dashboard();
    tm.command(&pane, "lua count=21;print('prior-'..count);return count*3");
    tm.shows(&pane, "prior-21");
    tm.shows(&pane, "63");
    tm.command(&pane, "lua =('latest-'..(count*2))");
    tm.shows(&pane, "latest-42");
    tm.command(&pane, "Lua");
    tm.shows(&pane, "Lua scratch");
    tm.keys(&pane, &["C-p"]);
    tm.shows(&pane, "History 1/2");
    tm.shows(&pane, "count=21");
    tm.shows(&pane, "prior-21");
    tm.keys(&pane, &["C-n"]);
    tm.shows(&pane, "latest-42");
    let other = tm.dashboard(&orb, &[]);
    tm.shows(&other, "[0] default");
    tm.command(&other, "lua =('second-'..tostring(count))");
    tm.shows(&other, "second-nil");
    tm.command(&other, "Lua");
    tm.shows(&other, "Lua scratch");
    tm.keys(&other, &["C-p"]);
    assert!(!tm.capture(&other).contains("prior-21"));
    tm.keys(&pane, &["i", "keep=17", "Escape"]);
    tm.shows(&pane, "keep=17");
    tm.shows(&pane, "NORMAL");
    tm.command(&pane, "Lua reset");
    tm.shows(&pane, "Lua reset");
    tm.shows(&pane, "keep=17");
    tm.keys(&pane, &["C-p"]);
    let after = tm.capture(&pane);
    assert!(
        !after.contains("prior-21") && !after.contains("latest-42"),
        "{after}"
    );
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "lua =('after-'..tostring(count))");
    tm.shows(&pane, "after-nil");
    unchanged(&orb);
}

#[test]
fn context_reports_current_windows_and_only_public_thread_metadata() {
    let (orb, tm, pane) = dashboard();
    tm.command(
        &pane,
        concat!(
            "lua local w,t=orb.context.windows(),orb.context.threads();",
            "assert(w[1].focused and w[1].width>0 and w[1].height>0);",
            "local r=assert(t[1]);",
            "assert(r.draft==nil and r.last_user_message==nil and r.last_agent_message==nil);",
            "print('visible-'..#w..'-'..r.execution_host..'/'..r.thread_id)"
        ),
    );
    tm.shows(&pane, "visible-1-devbox/default");
    tm.keys(&pane, &["q", "C-b", "%"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.command(&pane, "lua =('windows-'..#orb.context.windows())");
    tm.shows(&pane, "windows-2");
    unchanged(&orb);
}

#[test]
fn loops_and_denied_calls_leave_no_actions_or_messages_and_allow_the_next_expression() {
    let (orb, tm, pane) = dashboard();
    for source in [
        "orb.draft.current():submit()",
        "orb.dashboard.request('submit')",
        "orb.log.info('CONSOLE_MARKER')",
        "require('plug')",
        "error('CONSOLE_MARKER')",
        "while true do end",
        "print(string.rep('x', 5000))",
        "return string.rep(string.rep('x',4096),4096)",
    ] {
        tm.command(&pane, &format!("lua {source}"));
        tm.shows(&pane, "Lua error");
        tm.keys(&pane, &["Escape"]);
        tm.shows(&pane, "[0] default");
    }
    tm.command(&pane, "lua =('responsive-'..(7*9))");
    tm.shows(&pane, "responsive-63");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Messages");
    tm.shows(&pane, "Messages ·");
    for marker in [
        "CONSOLE_MARKER",
        "while true",
        "responsive-63",
        "orb.draft.current",
    ] {
        assert!(!tm.capture(&pane).contains(marker), "{marker}");
    }
    unchanged(&orb);
}

#[test]
fn help_and_the_shipped_scratch_example_work_in_a_clean_profile() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.all_threads(&orb, &["--clean"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "lua =orb.api_version");
    tm.shows(&pane, "Lua result");
    assert!(tm.capture(&pane).lines().any(|line| line.trim() == "1"));
    tm.command(&pane, "lua print('hello')");
    tm.shows(&pane, "hello");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "help console");
    tm.shows(&pane, ":lua =orb.api_version");
    tm.shows(&pane, ":Lua reset");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "orb.context.threads()");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Lua");
    tm.shows(&pane, "Lua scratch");
    let source = include_str!("../examples/console/context.lua").trim_end();
    let paste = format!("\x1b[200~{source}\x1b[201~");
    tm.run(&["send-keys", "-t", &pane, "-l", &paste]);
    tm.shows(&pane, "orb.context.threads()");
    tm.keys(&pane, &["g", "g", "0", "v", "G", "$", "Enter"]);
    tm.shows(&pane, "API 1");
    tm.shows(&pane, "Windows 1");
    tm.shows(&pane, "Threads 1");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    unchanged(&orb);
}

#[test]
fn command_paste_never_executes_a_flattened_or_truncated_chunk() {
    let (orb, tm, pane) = dashboard();
    for content in [
        "n=1\r\n--second line".to_owned(),
        format!("n=2 --{}", "z".repeat(1500)),
    ] {
        tm.keys(&pane, &[":lua "]);
        tm.run(&[
            "send-keys",
            "-t",
            &pane,
            "-l",
            &format!("\x1b[200~{content}\x1b[201~"),
        ]);
        tm.shows(&pane, "Use :Lua for");
        tm.keys(&pane, &["Escape"]);
        tm.shows(&pane, "[0] default");
    }
    tm.command(&pane, "lua =('untouched-'..tostring(n))");
    tm.shows(&pane, "untouched-nil");
    unchanged(&orb);
}
