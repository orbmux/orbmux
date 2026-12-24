//! Replay the same offline session in a real terminal and in CI.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use serde_json::{Value, json};
use std::{
    fs,
    process::{Command, Output},
};
use tmux::Tmux;

const KANBAN: &str = include_str!("../examples/kanban.orbmux/plugin/kanban.lua");
const ARGS: &[&str] = &[
    "plug",
    "playground",
    "board",
    "--command",
    "Kanban",
    "--fixture",
    "pane.json",
];
const SCENARIO: &str = r#"
    assert(io == nil and os == nil and dofile == nil and require == nil)
    local addr = 'devbox/main'
    return {
        {action='agent.start', target=addr, after_ms=150, expect={status='working', online=true}},
        {action='agent.question', target=addr, after_ms=400, expect={pending='question'}},
        {action='host.disconnect', target=addr, after_ms=400, expect={status='waiting_for_you', online=false}},
        {action='host.reconnect', target=addr, after_ms=400, expect={pending='question', online=true}},
        {action='agent.finish', target=addr, after_ms=400, expect={status='turn_finished', pending='none'}},
    }
"#;

fn setup(scenario: &str) -> Orb {
    let orb = Orb::new();
    let plugin = orb.dir.join("board/plugin");
    fs::create_dir_all(&plugin).unwrap();
    fs::write(plugin.join("kanban.lua"), KANBAN).unwrap();
    fs::write(orb.dir.join("events.lua"), scenario).unwrap();
    let input = json!({"previews": true, "threads": [
        {"execution_host":"laptop", "thread_id":"main", "thread_name":"Build", "status":"parked"},
        {"execution_host":"devbox", "thread_id":"main", "thread_name":"Release", "status":"parked",
         "last_user_message":"hidden user text", "last_agent_message":"hidden agent text"}
    ]});
    fs::write(orb.dir.join("pane.json"), input.to_string()).unwrap();
    orb
}

fn replay(orb: &Orb, width: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_orbmux"))
        .env_clear()
        .env("HOME", &orb.dir)
        .env("PATH", orb.dir.join("no-programs"))
        .current_dir(&orb.dir)
        .args(ARGS)
        .args([
            "--scenario",
            "events.lua",
            "--headless",
            "--width",
            width,
            "--height",
            "24",
        ])
        .output()
        .unwrap()
}

fn run(orb: &Orb, tm: &Tmux, scenario: bool) -> String {
    let mut args = vec![
        "new-window",
        "-c",
        orb.dir.to_str().unwrap(),
        "-P",
        "-F",
        "#{pane_id}",
        "/bin/sh",
        "-c",
        r#""$@"; echo exit=$?; exec /bin/cat"#,
        "test",
        env!("CARGO_BIN_EXE_orbmux"),
    ];
    args.extend_from_slice(ARGS);
    if scenario {
        args.extend_from_slice(&["--scenario", "events.lua"]);
    }
    let pane = tm.run(&args);
    tm.shows(&pane, "Playground");
    pane
}

fn exit(tm: &Tmux, pane: &str) {
    tm.keys(pane, &["C-c"]);
    tm.shows(pane, "exit=0");
}

#[test]
fn checkpoints_match_on_repeated_runs_at_both_widths_and_in_the_terminal() {
    let orb = setup(SCENARIO);
    let expected = [
        (150, "agent.start", "working", true, None, "working"),
        (
            550,
            "agent.question",
            "waiting_for_you",
            true,
            Some("question"),
            "question",
        ),
        (
            950,
            "host.disconnect",
            "waiting_for_you",
            false,
            Some("question"),
            "offline",
        ),
        (
            1350,
            "host.reconnect",
            "waiting_for_you",
            true,
            Some("question"),
            "question",
        ),
        (
            1750,
            "agent.finish",
            "turn_finished",
            true,
            None,
            "finished",
        ),
    ];
    let mut first = None;
    for width in ["50", "120"] {
        for _ in 0..2 {
            let output = replay(&orb, width);
            assert!(
                output.status.success() && output.stderr.is_empty(),
                "{output:?}"
            );
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert!(!report.to_string().contains("hidden"), "{report}");
            assert_eq!(report["width"], width.parse::<u64>().unwrap());
            assert_eq!(report["height"], 24);
            let checkpoints = report["checkpoints"].as_array().unwrap();
            assert_eq!(checkpoints.len(), expected.len());
            for (i, (time, action, status, online, pending, _)) in expected.iter().enumerate() {
                let point = &checkpoints[i];
                assert_eq!(point["step"], i + 1);
                assert_eq!(point["at_ms"], *time);
                assert_eq!(point["action"], *action);
                assert_eq!(point["target"], "devbox/main");
                assert_eq!(point["status"], *status);
                assert_eq!(point["online"], *online);
                assert_eq!(point["pending"], json!(pending));
            }
            assert_eq!(
                first.get_or_insert_with(|| checkpoints.clone()),
                checkpoints
            );
        }
    }

    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "default-size", "120x24"]);
    let pane = run(&orb, &tm, true);
    for (i, (_, _, status, online, _, label)) in expected.iter().enumerate() {
        let host = if *online { "online" } else { "offline" };
        tm.shows(
            &pane,
            &format!("Step {} · devbox/main · {status} · {host}", i + 1),
        );
        tm.shows_row(&pane, &format!("{label} devbox/main"));
        tm.shows_row(&pane, "parked laptop/main");
    }
    exit(&tm, &pane);
}

#[test]
fn each_agent_step_reaches_the_plugin_before_the_next_draw() {
    let orb = setup(SCENARIO);
    let plugin = r#"
        local events = {}
        orb.on("ThreadStatusChanged", function(row)
            table.insert(events, row.execution_host .. "/" .. row.thread_id .. " " .. row.status)
        end)
        orb.command("Kanban", function()
            local buf = orb.buf.get_or_create("events", {editable=false})
            orb.view.open(buf, {threads=true, regions=function(canvas, threads)
                local counts = { parked=0, working=1, waiting_for_you=2, turn_finished=3 }
                assert(threads[1].status == "parked" and threads[1].online)
                local expected = counts[threads[2].status]
                assert(#events == expected)
                if expected > 0 then assert(events[expected] == "devbox/main " .. threads[2].status) end
                canvas:text(1,1,"Observed " .. expected)
            end})
        end)
    "#;
    let script = orb.dir.join("board/plugin/kanban.lua");
    fs::write(&script, plugin).unwrap();
    let output = replay(&orb, "50");
    assert!(output.status.success(), "{output:?}");

    // A CI job must fail on an actual draw error, even if all state assertions pass.
    fs::write(
        script,
        plugin.replace(
            "assert(#events == expected)",
            "if #events == 2 then error('hidden callback text') end",
        ),
    )
    .unwrap();
    let output = replay(&orb, "50");
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "{output:?}"
    );
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(
        error.contains("Scenario step 2") && !error.contains("hidden"),
        "{error}"
    );
}

#[test]
fn manual_commands_follow_the_highlight_across_disconnection_and_reset() {
    let orb = setup(SCENARIO);
    let tm = plug::client(&orb, &orb.dir);
    let pane = run(&orb, &tm, false);
    tm.shows(&pane, "> Build");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Release");
    tm.command(&pane, "Play agent question");
    tm.shows(&pane, "illegal transition");
    for (action, label) in [
        ("agent start", "working"),
        ("agent question", "question"),
        ("host disconnect", "offline"),
        ("host reconnect", "question"),
        ("agent finish", "finished"),
    ] {
        tm.command(&pane, &format!("Play {action}"));
        tm.shows_row(&pane, &format!("{label} devbox/main"));
        tm.shows(&pane, "> Release");
        tm.shows_row(&pane, "parked laptop/main");
    }
    tm.keys(&pane, &["C-r"]);
    tm.shows(&pane, "Playground reset");
    tm.shows(&pane, "> Build");
    tm.command(&pane, "Play agent start");
    tm.shows_row(&pane, "working laptop/main");
    tm.shows_row(&pane, "parked devbox/main");
    tm.keys(&pane, &["/missing", "Enter"]);
    tm.shows(&pane, "No matches");
    tm.command(&pane, "Play agent finish");
    tm.shows(&pane, "Select a synthetic thread first");
    exit(&tm, &pane);
}

#[test]
fn reset_cancels_the_delayed_question_but_keeps_watching_the_source() {
    let orb = setup(
        r#"
        return {
          {action='agent.start', target='devbox/main'},
          {action='agent.question', target='devbox/main', after_ms=900},
        }
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = run(&orb, &tm, true);
    tm.shows(&pane, "Step 1 · devbox/main");
    tm.command(&pane, "Play reset");
    tm.shows(&pane, "Playground reset");
    tm.shows_row(&pane, "parked devbox/main");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Release");
    tm.command(&pane, "Play agent start");
    tm.shows_row(&pane, "working devbox/main");

    // This later run reaches the same deadline after the old callback was due.
    let control = run(&orb, &tm, true);
    tm.shows(&control, "Step 2 · devbox/main");
    tm.shows_row(&control, "question devbox/main");
    fs::write(
        orb.dir.join("board/plugin/kanban.lua"),
        KANBAN.replace("Kanban  ", "Updated board  "),
    )
    .unwrap();
    tm.shows(&pane, "Updated board");
    tm.shows_row(&pane, "working devbox/main");
    tm.shows(&pane, "> Release");
    exit(&tm, &control);
    exit(&tm, &pane);
}

#[test]
fn failed_assertion_stops_interactive_replay_and_allows_a_reset() {
    let orb = setup(
        r#"
        return {
          {action='agent.start', target='devbox/main'},
          {action='agent.question', target='devbox/main', expect={status='parked'}},
          {action='agent.finish', target='devbox/main'},
        }
    "#,
    );
    let tm = plug::client(&orb, &orb.dir);
    let pane = run(&orb, &tm, true);
    tm.shows(&pane, "Scenario step 2");
    tm.shows(&pane, "expected status parked, observed waiting_for_you");
    tm.shows_row(&pane, "working devbox/main");
    tm.command(&pane, "Play reset");
    tm.shows(&pane, "Playground reset");
    tm.shows_row(&pane, "parked devbox/main");
    exit(&tm, &pane);
}

#[test]
fn invalid_steps_are_bounded_repeatable_and_do_not_leak_fixture_text() {
    for (script, reason) in [
        (
            "return {{action='agent.start',target='devbox/main'}, {action='agent.start',target='devbox/main'}}",
            "Scenario step 2",
        ),
        (
            "return {{action='agent.question',target='devbox/main'}}",
            "illegal transition",
        ),
        (
            "return {{action='agent.start',target='main'}}",
            "target must be host/thread",
        ),
        (
            "return {{action='agent.start',target='devbox/main',expect={status='parked'}}}",
            "expected status parked, observed working",
        ),
        (
            "local t={} for n=1,257 do t[n]={action='agent.start',target='devbox/main'} end return t",
            "Scenario step 257",
        ),
        ("while true do end", "Lua execution exceeded 100 ms"),
    ] {
        let orb = setup(script);
        let output = replay(&orb, "50");
        assert!(
            !output.status.success() && output.stdout.is_empty(),
            "{output:?}"
        );
        let message = String::from_utf8(output.stderr).unwrap();
        assert!(
            message.contains(reason) && !message.contains("hidden"),
            "{message}"
        );
        let retry = replay(&orb, "120");
        assert!(
            !retry.status.success() && retry.stdout.is_empty(),
            "{retry:?}"
        );
        assert_eq!(message.as_bytes(), retry.stderr);
    }
}

#[test]
fn ordinary_clients_do_not_register_scenario_commands() {
    let mut orb = Orb::new();
    orb.start();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Play");
    tm.shows(&pane, "Unknown command");
    tm.command(&pane, "Play agent start");
    tm.shows(&pane, "Commands do not take arguments");
    assert_eq!(orb.run(&["status"])["turns"], json!([]));
}
