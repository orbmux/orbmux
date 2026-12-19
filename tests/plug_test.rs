//! Exercise the CLI with synthetic input in a fresh home, without a daemon.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(format!("{name}.orbmux"))
}

fn run(home: &Path, plugin: &Path, input: &Value, action: &[&str]) -> Output {
    fs::write(home.join("sample.json"), input.to_string()).unwrap();
    Command::new(env!("CARGO_BIN_EXE_orbmux"))
        .env_clear()
        .env("HOME", home)
        .env("PATH", home.join("empty-bin"))
        .current_dir(home)
        .args(["plug", "test"])
        .arg(plugin)
        .args(["--fixture", "sample.json"])
        .args(action)
        .output()
        .unwrap()
}

fn report(output: Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

fn error(output: Output) -> String {
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "{output:?}"
    );
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn canvas_fixture_clips_to_cells_and_reports_only_drawing_data() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("notes.lua");
    fs::write(
        &script,
        r#"
        orb.command("Notes", function()
          local notes = orb.buf.get_or_create("notes", {text="body"})
          orb.view.open(notes, {render=function(c, counts)
            assert(c.width == 9 and c.height == 23 and counts.working == 1)
            c:text(1,1,"A\27\n界é", "Title")
            c:text(1,8,"a界")
            c:text(24,1,"outside")
            c:buffer(2,2,500,500)
          end})
        end)
    "#,
    )
    .unwrap();
    let result = report(run(
        home.path(),
        &script,
        &json!({"width":9,"threads":[{"execution_host":"a","thread_id":"x","status":"working"}]}),
        &["--command", "Notes"],
    ));
    assert_eq!(result["text"], "body");
    assert_eq!(
        result["canvas"],
        json!({
            "width":9, "height":23, "buffer":{"row":2,"column":2,"width":8,"height":22},
            "drawings":[
              {"row":1,"column":1,"text":"A  界é","highlight":"Title"},
              {"row":1,"column":8,"text":"a","highlight":"Normal"}
            ]
        })
    );
}

#[test]
fn canvas_rejects_bad_regions_highlights_and_unbounded_work() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("invalid.lua");
    for (drawing, expected) in [
        ("", "buffer region"),
        ("c:buffer(1,1,1,1) c:buffer(1,1,1,1)", "one buffer"),
        ("c:buffer(99,1,1,1)", "outside"),
        ("c:buffer(1,1,0,1)", "positive integer"),
        ("c:text(1,0.5,'x')", "positive integer"),
        ("c:text('1',1,'x')", "positive integer"),
        ("c:text(1,1,'x','Unknown')", "highlight"),
        ("c:text(1,1,123)", "string"),
        ("for i=1,257 do c:text(99,1,'') end", "too many"),
        (
            "for i=1,2 do c:text(1,1,string.rep('x',33000)) end",
            "too large",
        ),
        ("orb.thread.compose()", "only commands"),
        ("orb.buf.get_or_create('other')", "only commands"),
    ] {
        fs::write(
            &script,
            format!(
                r#"
          orb.command("Bad", function()
            local b = orb.buf.get_or_create("n")
            orb.view.open(b, {{render=function(c) {drawing} end}})
          end)
        "#
            ),
        )
        .unwrap();
        let message = error(run(home.path(), &script, &json!({}), &["--command", "Bad"]));
        assert!(
            message.contains("render") && message.contains(expected),
            "{drawing}: {message}"
        );
    }
}

#[test]
fn worklog_canvas_uses_the_fixture_height_and_responsive_layout() {
    let home = tempfile::tempdir().unwrap();
    let plugin = example("worklog");
    let fixture = json!({"width":50,"height":10,"threads":[
        {"execution_host":"a","thread_id":"x","status":"working"},
        {"execution_host":"a","thread_id":"z","status":"waiting_for_you","online":false}
    ]});
    let narrow = report(run(
        home.path(),
        &plugin,
        &fixture,
        &["--command", "Worklog"],
    ));
    assert_eq!(narrow["mappings"]["!"], "Flag line");
    assert_eq!(
        narrow["canvas"]["buffer"],
        json!({"row":2,"column":1,"width":50,"height":8})
    );
    assert_eq!(narrow["canvas"]["drawings"][1]["text"], "1 working");
    assert_eq!(narrow["canvas"]["drawings"][2]["text"], "0 waiting");
    let wide = report(run(
        home.path(),
        &plugin,
        &fixture,
        &["--command", "Worklog", "--width", "120"],
    ));
    assert_eq!(wide["canvas"]["buffer"]["width"], 102);
    assert_eq!(wide["canvas"]["drawings"][1]["text"], "Agents");
    let tiny = report(run(
        home.path(),
        &plugin,
        &json!({"width":1,"height":1}),
        &["--command", "Worklog"],
    ));
    assert_eq!(
        tiny["canvas"]["buffer"],
        json!({"row":1,"column":1,"width":1,"height":1})
    );
}

#[test]
fn agent_board_reports_online_counts_and_fits_the_available_cells() {
    let home = tempfile::tempdir().unwrap();
    let sample = include_str!("../examples/fixtures/pane.json");
    let fixture: Value = serde_json::from_str(sample).unwrap();
    let draw = |input: &Value, width: &str| {
        report(run(
            home.path(),
            &example("board"),
            input,
            &["--command", "AgentBoard", "--width", width],
        ))
    };
    for width in ["50", "120"] {
        let result = draw(&fixture, width);
        assert_eq!(result["editable"], false);
        assert_eq!(result["text"], "Agent board");
        assert_eq!(result["mappings"], json!({}));
        let canvas = &result["canvas"];
        let drawings = canvas["drawings"].as_array().unwrap();
        let find = |expected: &str| {
            drawings
                .iter()
                .find(|op| {
                    op["text"]
                        .as_str()
                        .unwrap()
                        .split_whitespace()
                        .eq(expected.split_whitespace())
                })
                .unwrap_or_else(|| panic!("missing {expected} in {canvas}"))
        };
        assert_eq!(find("3 online")["row"], 1);
        let waiting = find("Waiting 1");
        let working = find("Working 2");
        assert_eq!(waiting["highlight"], "Warning");
        assert_eq!(working["highlight"], "Accent");
        assert_eq!(find("Failed 0")["highlight"], "Comment");
        assert_eq!(waiting["row"] == working["row"], width == "120");
        assert_eq!(waiting["column"] == working["column"], width == "50");
    }
    let narrow = draw(&json!({"height":8}), "24");
    assert!(
        narrow["canvas"]["drawings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| op["text"] == "0 online")
    );
    let tiny = draw(&json!({"height":1}), "1");
    assert_eq!(
        tiny["canvas"]["buffer"],
        json!({"row":1, "column":1, "width":1, "height":1})
    );
    assert_eq!(tiny["canvas"]["drawings"], json!([]));
}

#[test]
fn agent_board_counts_each_status_once_in_a_short_split() {
    let home = tempfile::tempdir().unwrap();
    let states = [
        ("waiting_for_you", "Waiting"),
        ("working", "Working"),
        ("ready_for_review", "Review"),
        ("turn_finished", "Finished"),
        ("failed", "Failed"),
        ("done", "Done"),
        ("interrupted", "Interrupted"),
        ("parked", "Parked"),
    ];
    let mut threads = vec![];
    for (i, (status, _)) in states.iter().enumerate() {
        for j in 0..=i {
            threads.push(
                json!({"execution_host":"test","thread_id":format!("t{i}-{j}"),"status":status}),
            );
        }
    }
    let result = report(run(
        home.path(),
        &example("board"),
        &json!({"height":6, "width":50, "threads":threads}),
        &["--command", "AgentBoard"],
    ));
    let drawings = result["canvas"]["drawings"].as_array().unwrap();
    assert!(drawings.iter().any(|op| op["text"] == "36 online"));
    for (i, (_, label)) in states.iter().enumerate() {
        let text = format!("{label:<11} {}", i + 1);
        assert!(drawings.iter().any(|op| op["text"] == text), "{text}");
    }
}

#[test]
fn scratch_declares_a_named_editable_buffer_and_local_mapping() {
    let home = tempfile::tempdir().unwrap();
    let buffer = report(run(
        home.path(),
        &example("scratch"),
        &json!({}),
        &["--command", "Scratch"],
    ));
    assert_eq!(
        buffer,
        json!({
            "kind":"buffer", "name":"notes", "editable":true, "text":"",
            "mappings":{"t":"Toggle task"}
        })
    );
}

#[test]
fn test_is_still_a_valid_plugin_name_after_a_manager_action() {
    let home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_orbmux"))
        .env_clear()
        .env("HOME", home.path())
        .env("PATH", home.path().join("empty-bin"))
        .args(["plug", "check", "test"])
        .output()
        .unwrap();
    let message = error(output);
    assert!(message.contains("unknown plugin test"), "{message}");
}

#[test]
fn finder_matches_literal_text_and_resolves_the_original_host_and_thread() {
    let home = tempfile::tempdir().unwrap();
    let input = json!({
        "width": 50,
        "query": "V1.2",
        "threads": [
            {"execution_host":"local", "thread_id":"same", "thread_name":"Review v1X2"},
            {"execution_host":"devbox", "thread_id":"same", "thread_name":"Review v1.2",
             "session_name":"Release", "status":"waiting_for_you"}
        ],
    });
    let result = report(run(
        home.path(),
        &example("finder"),
        &input,
        &["--command", "Find"],
    ));
    assert_eq!(result["kind"], "picker");
    assert_eq!(result["title"], "Find threads");
    assert_eq!(
        result["rows"],
        json!([{
            "address":"devbox/same", "label":"Review v1.2 · devbox", "highlights":[],
            "preview":["Release · waiting_for_you", "devbox/same"]
        }])
    );
}

#[test]
fn statusline_uses_fixture_width_and_counts_only_online_threads() {
    let home = tempfile::tempdir().unwrap();
    let mut input = json!({"threads":[
        {"execution_host":"a","thread_id":"one","status":"working"},
        {"execution_host":"a","thread_id":"two","status":"working","online":true},
        {"execution_host":"b","thread_id":"one","status":"waiting_for_you"},
        {"execution_host":"c","thread_id":"one","status":"waiting_for_you","online":false}
    ]});
    for (width, expected) in [(16, "W2 ?1"), (50, "2 working · 1 waiting")] {
        input["width"] = json!(width);
        let result = report(run(
            home.path(),
            &example("statusline"),
            &input,
            &["--statusline"],
        ));
        assert_eq!(result["kind"], "statusline");
        assert_eq!(result["text"], expected);
    }
}

#[test]
fn team_command_and_mapping_only_return_a_proposal_in_an_empty_home() {
    let home = tempfile::tempdir().unwrap();
    let input = json!({"threads":[], "width":50});
    let preview = |action: &[&str]| report(run(home.path(), &example("teams"), &input, action));
    let result = preview(&["--command", "Teams"]);
    assert_eq!(result, preview(&["--key", "<prefix>T"]));
    assert_eq!(result["kind"], "team_preview");
    assert_eq!(
        result["developer"]["work"],
        "Fix the retry bug and add a regression test."
    );
    assert_eq!(
        result["reviewer"]["work"],
        "Check that retrying the same request creates only one thread."
    );
    // The sample is the only file created. No plugin approvals, lock or session state.
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
}

#[test]
fn selected_script_uses_restricted_lua_and_reports_the_failing_callback_line() {
    let home = tempfile::tempdir().unwrap();
    let scripts = home.path().join(".config/orbmux/plugin");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(
        scripts.parent().unwrap().join("init.lua"),
        "error('ambient config')",
    )
    .unwrap();
    fs::write(scripts.join("other.lua"), "error('ambient plugin')").unwrap();
    let selected = scripts.join("bad.lua");
    fs::write(
        &selected,
        r#"assert(os == nil and io == nil and string.find == nil)
orb.command("Broken", function()
    orb.ui.thread_picker({ title="Broken", items=function(_, query)
        error("picker failed " .. query)
    end })
end)"#,
    )
    .unwrap();
    let input = json!({"threads":[], "query":"private phrase", "width":50});
    let message = error(run(
        home.path(),
        &selected,
        &input,
        &["--command", "Broken"],
    ));
    for part in ["bad.lua:4", "thread_picker.items", "picker failed"] {
        assert!(message.contains(part), "{message}");
    }
    assert!(
        !message.contains("private phrase") && !message.contains("ambient"),
        "{message}"
    );
}

#[test]
fn required_modules_stay_inside_the_selected_plugin() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path().join("counts.orbmux");
    fs::create_dir_all(root.join("plugin")).unwrap();
    fs::create_dir(root.join("lua")).unwrap();
    fs::write(
        root.join("plugin/main.lua"),
        "orb.ui.statusline(require('format'))",
    )
    .unwrap();
    let module = root.join("lua/format.lua");
    fs::write(&module, "return function() return 'local module' end").unwrap();
    let input = json!({"threads":[], "width":50});
    let render = || run(home.path(), &root, &input, &["--statusline"]);
    assert_eq!(report(render())["text"], "local module");
    let outside = home.path().join("outside.lua");
    fs::rename(&module, &outside).unwrap();
    std::os::unix::fs::symlink(outside, module).unwrap();
    let message = error(render());
    assert!(message.contains("escapes plugin root"), "{message}");
}

#[test]
fn incomplete_thread_addresses_fail_instead_of_rendering_a_result() {
    let home = tempfile::tempdir().unwrap();
    let input = json!({"threads":[{"execution_host":"devbox"}], "width":50});
    let message = error(run(
        home.path(),
        &example("statusline"),
        &input,
        &["--statusline"],
    ));
    assert!(message.contains("thread_id"), "{message}");
}

#[test]
fn published_fixture_runs_without_home_config_or_a_daemon() {
    let check = |name: &str, action: &[&str]| {
        report(
            Command::new(env!("CARGO_BIN_EXE_orbmux"))
                .env_clear()
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .args(["-c", "missing-config.json", "plug", "test"])
                .arg(example(name))
                .args(["--fixture", "examples/fixtures/pane.json"])
                .args(action)
                .output()
                .unwrap(),
        )
    };
    let picker = check("finder", &["--command", ":Find"]);
    assert_eq!(picker["rows"].as_array().unwrap().len(), 1);
    assert_eq!(picker["rows"][0]["address"], "devbox/review");
    assert_eq!(
        check("statusline", &["--statusline"])["text"],
        "2 working · 1 waiting"
    );
    assert_eq!(
        check("statusline", &["--statusline", "--width", "16"])["text"],
        "W2 ?1"
    );
    assert_eq!(
        check("waiting", &["--command", "Waiting"])["rows"],
        json!(["devbox/review"])
    );
    assert_eq!(
        check("review", &["--key", "<prefix>R"]),
        json!({"kind":"next_thread","status":"ready_for_review"})
    );
    assert_eq!(
        check("compose", &["--command", "Draft"]),
        json!({"kind":"compose"})
    );
    assert_eq!(
        check("teams", &["--command", "Teams"])["kind"],
        "team_preview"
    );
}

#[test]
fn plugin_root_can_be_selected_from_the_script_directory() {
    let output = Command::new(env!("CARGO_BIN_EXE_orbmux"))
        .env_clear()
        .current_dir(example("finder").join("plugin"))
        .args([
            "plug",
            "test",
            "..",
            "--fixture",
            "../../fixtures/pane.json",
            "--command",
            "Find",
        ])
        .output()
        .unwrap();
    assert_eq!(report(output)["rows"][0]["address"], "devbox/review");
}

#[test]
fn explicit_script_uses_picker_defaults_and_reports_its_real_path_on_failure() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("solo.lua");
    fs::write(
        &script,
        r#"orb.keymap.set("<prefix>K", function()
  orb.ui.thread_picker({title="Pick", query="initial", items=function(rows, q)
    if q == "fail" then error("broken") end
    return {{index=1, label=rows[1].workspace_name .. q}}
  end})
end)"#,
    )
    .unwrap();
    let pick = |query: Option<&str>, flags: &[&str]| {
        let input = json!({"threads":[{"execution_host":"a","thread_id":"one","workspace_name":"Studio/"}],"query":query});
        run(
            home.path(),
            &script,
            &input,
            &[&["--key", "<prefix>K"][..], flags].concat(),
        )
    };
    assert_eq!(
        report(pick(None, &[]))["rows"][0]["label"],
        "Studio/initial"
    );
    assert_eq!(
        report(pick(Some("sample"), &["--query", "override"]))["rows"][0]["label"],
        "Studio/override"
    );
    let message = error(pick(Some("fail"), &[]));
    assert!(
        message.contains("solo.lua:3: broken") && !message.contains("plugin/solo.lua"),
        "{message}"
    );
}

#[test]
fn invalid_fixtures_are_rejected_before_loading_the_plugin() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("bad.lua");
    fs::write(&script, "error('ran plugin')").unwrap();
    let row = json!({"execution_host":"a","thread_id":"x"});
    for (input, reason) in [
        (json!([]), "object"),
        (
            json!({"threads":[["a","id","a","id","test","test","","working",null,null,true]]}),
            "object",
        ),
        (json!({"width":0}), "width"),
        (json!({"height":0}), "height"),
        (json!({"threads":[row,row]}), "duplicate"),
        (
            json!({"threads":[{"execution_host":"a","thread_id":"x","status":"fake"}]}),
            "status",
        ),
        (
            json!({"threads":[{"execution_host":"a","thread_id":"x","draft":"private"}]}),
            "unknown field",
        ),
    ] {
        let message = error(run(home.path(), &script, &input, &["--statusline"]));
        assert!(
            message.contains(reason) && !message.contains("ran plugin"),
            "{message}"
        );
    }
}

#[test]
fn selected_entry_cannot_redirect_loading_outside_the_plugin() {
    let home = tempfile::tempdir().unwrap();
    let plugin = home.path().join("test.orbmux/plugin");
    fs::create_dir_all(&plugin).unwrap();
    let outside = home.path().join("unselected.lua");
    fs::write(&outside, "error('executed outside the root')").unwrap();
    let selected = plugin.join("script.lua");
    std::os::unix::fs::symlink(outside, &selected).unwrap();
    let message = error(run(home.path(), &selected, &json!({}), &["--statusline"]));
    assert!(
        message.contains("escapes plugin root") && !message.contains("executed outside"),
        "{message}"
    );
}
