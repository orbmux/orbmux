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
fn region_fixture_selects_the_first_declaration_and_never_invokes_mappings() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("board.lua");
    fs::write(
        &script,
        r#"
        orb.command("Board", function()
          local b = orb.buf.get_or_create("board", {editable=false, text="fallback"})
          orb.keymap.set("j", function() error("mapping ran") end, {buffer=b, desc="Next"})
          orb.view.open(b, {regions=function(c, ...)
            assert(c.width == 12 and c.height == 3 and select('#', ...) == 0)
            assert(c.thread == nil)
            assert(c.line == nil and c.draft == nil)
            c:text(1,1,"Heading", "Title")
            assert(c:region("遠",65534,65533,3,2))
            c:text(65534,65533,"A界B", "Accent")
            assert(c:region("near/1",2,1,6,2,"Warning") == false)
            c:text(2,1,"B\27\n")
          end})
        end)
        orb.command("Empty", function()
          local b = orb.buf.get_or_create("empty", {editable=false})
          orb.view.open(b, {regions=function(c) end})
        end)
    "#,
    )
    .unwrap();
    let fixture =
        json!({"width":80, "height":4, "threads":[{"execution_host":"a","thread_id":"x"}]});
    let result = report(run(
        home.path(),
        &script,
        &fixture,
        &["--command", "Board", "--width", "12"],
    ));
    assert_eq!(
        result,
        json!({
            "kind":"buffer", "name":"board", "editable":false, "text":"fallback",
            "mappings":{"j":"Next"},
            "regions":{
                "width":12, "height":3, "selected":"遠",
                "regions":[
                    {"id":"遠","row":65534,"column":65533,"width":3,"height":2,"highlight":"Visual"},
                    {"id":"near/1","row":2,"column":1,"width":6,"height":2,"highlight":"Warning"}
                ],
                "drawings":[
                    {"row":1,"column":1,"text":"Heading","highlight":"Title"},
                    {"row":65534,"column":65533,"text":"A界","highlight":"Accent"},
                    {"row":2,"column":1,"text":"B  ","highlight":"Normal"}
                ]
            }
        })
    );
    let empty = report(run(home.path(), &script, &fixture, &["--command", "Empty"]));
    assert_eq!(
        empty["regions"],
        json!({"width":80,"height":3,"selected":null,"regions":[],"drawings":[]})
    );
}

#[test]
fn live_region_fixture_reports_original_thread_indices_and_full_addresses() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("live.lua");
    fs::write(
        &script,
        r#"
        orb.command("Live", function()
          local b = orb.buf.get_or_create("board", {editable=false})
          orb.keymap.set("j", function() error("mapping ran") end, {buffer=b})
          orb.view.open(b, {threads=true, regions=function(c, threads)
            if #threads == 0 then return end
            assert(threads[2].workspace_name == "Work" and not threads[2].online)
            threads[2].execution_host = "changed"
            threads[1], threads[2] = threads[2], threads[1]
            assert(c:thread(2,1,1,4,2,"Warning"))
            assert(not c:thread(1,1,5,4,2))
            assert(not c:region("other",3,1,8,1))
          end})
        end)
    "#,
    )
    .unwrap();
    let draw = |input: &Value| report(run(home.path(), &script, input, &["--command", "Live"]));
    let host = "a".repeat(100);
    let id = "b".repeat(100);
    let result = draw(&json!({"threads":[
        {"execution_host":"laptop","thread_id":id},
        {"execution_host":host,"thread_id":id,"workspace_name":"Work","online":false}
    ]}));
    assert_eq!(result["kind"], "buffer");
    assert_eq!(result["regions"]["selected"], format!("{host}/{id}"));
    assert_eq!(
        result["regions"]["regions"],
        json!([
            {"id":format!("{host}/{id}"),"thread":2,"row":1,"column":1,"width":4,"height":2,"highlight":"Warning"},
            {"id":format!("laptop/{id}"),"thread":1,"row":1,"column":5,"width":4,"height":2,"highlight":"Visual"},
            {"id":"other","row":3,"column":1,"width":8,"height":1,"highlight":"Visual"}
        ])
    );
    assert_eq!(draw(&json!({}))["regions"]["regions"], json!([]));
}

#[test]
fn dashboard_fixture_selects_the_named_factory_and_validates_its_view() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("home.lua");
    fs::write(
        &script,
        r#"
        orb.command("home", function() error("command ran") end)
        orb.ui.dashboard("home", function()
          return orb.buf.get_or_create("home", {text="Start here"})
        end)
        orb.ui.dashboard("broken", function()
          return orb.buf.get_or_create("bad"), {threads=true}
        end)
    "#,
    )
    .unwrap();
    let invoke = |args: &[&str]| run(home.path(), &script, &json!({}), args);
    let result = report(invoke(&["--dashboard", "home"]));
    assert_eq!(
        result,
        json!({"kind":"buffer", "name":"home", "editable":true, "text":"Start here", "mappings":{}})
    );
    assert!(error(invoke(&["--dashboard", "broken"])).contains("threads require regions"));
    assert!(error(invoke(&["--dashboard", "missing"])).contains("missing"));
    assert!(
        error(invoke(&["--dashboard", "home", "--statusline"])).contains("cannot be used with")
    );
}

#[test]
fn reader_fixture_checks_only_the_named_layout_without_history_or_grants() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("reader.lua");
    fs::write(
        &script,
        r#"
        orb.command("Reader", function() error("command ran") end)
        orb.on("ThreadEnter", function(row) error(row.thread_name) end)
        orb.ui.reader("other", function() error("other reader ran") end)
        orb.ui.reader("reader", function(view)
          assert(view.address == "fixture/thread" and view.following)
          assert(view.width == 80 and view.height == 24)
          assert(not view.anchor and not view.pending and not view.review)
          assert(#view.entries == 0 and view.text("unknown") == nil)
          return {"header", {text="private annotation"}, "transcript", "status"}
        end)
        "#,
    )
    .unwrap();
    let input = json!({
        "previews": true,
        "threads": [{
            "execution_host": "private", "thread_id": "id",
            "thread_name": "private title", "last_user_message": "private preview"
        }],
        "events": [{"name": "ThreadEnter", "index": 1}]
    });
    let output = run(home.path(), &script, &input, &["--reader", "reader"]);
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(report(output), json!({"kind": "reader"}));
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 2);
}

#[test]
fn reader_fixture_rejects_bad_layouts_and_never_echoes_callback_output() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("reader.lua");
    fs::write(
        &script,
        r#"
        orb.ui.reader("broken", function() error("private error") end)
        orb.ui.reader("unsafe", function() return {"transcript", "private output"} end)
        orb.ui.reader("empty", function() return {} end)
        orb.ui.reader("twice", function() return {"transcript", "transcript"} end)
        orb.ui.reader("sparse", function() return {[2]="transcript"} end)
        orb.ui.reader("large", function()
          local rows = {"transcript"}
          for i = 2, 13 do rows[i] = {text="row"} end
          return rows
        end)
        "#,
    )
    .unwrap();
    let invoke = |args: &[&str]| run(home.path(), &script, &json!({}), args);
    for name in [
        "missing", "broken", "unsafe", "empty", "twice", "sparse", "large",
    ] {
        let message = error(invoke(&["--reader", name]));
        assert!(
            message.contains("reader") && !message.contains("private"),
            "{message}"
        );
    }
    let conflict = error(invoke(&["--reader", "broken", "--dashboard", "home"]));
    assert!(conflict.contains("cannot be used with"), "{conflict}");
    let malformed =
        json!({"threads":[{"execution_host":"a","thread_id":"x","status":"private history"}]});
    let message = error(run(
        home.path(),
        &script,
        &malformed,
        &["--reader", "broken"],
    ));
    assert!(
        message.contains("fixture") && !message.contains("private"),
        "{message}"
    );
}

#[test]
fn published_interface_providers_work_independently_without_a_daemon() {
    let home = tempfile::tempdir().unwrap();
    let fixture = Path::new("examples/interfaces/pane.json");
    assert!(fixture.is_file(), "missing public interface fixture");
    let input = serde_json::from_slice(&fs::read(fixture).unwrap()).unwrap();
    for width in ["50", "120"] {
        let check = |plugin: &str, action: &str, view: &str| {
            report(run(
                home.path(),
                &example(plugin),
                &input,
                &[action, view, "--width", width],
            ))
        };
        let inbox = check("dashboard", "--dashboard", "home");
        assert_eq!(inbox["regions"]["selected"], "devbox/main");
        assert_eq!(inbox["regions"]["regions"][0]["thread"], 2);
        assert!(
            inbox["regions"]["drawings"]
                .to_string()
                .contains("question")
        );
        assert_eq!(
            check("reading", "--reader", "live"),
            json!({"kind":"reader"})
        );
        assert_eq!(
            check("reply", "--composer", "draft"),
            json!({"kind":"composer"})
        );
    }
}

#[test]
fn dashboard_example_filters_by_title_or_address_and_keeps_original_bindings() {
    let home = tempfile::tempdir().unwrap();
    let input = serde_json::from_str(include_str!("../examples/fixtures/pane.json")).unwrap();
    let draw = |flags: &[&str]| {
        let args = [&["--dashboard", "home"][..], flags].concat();
        report(run(home.path(), &example("dashboard"), &input, &args))
    };
    let dashboard = draw(&[]);
    assert_eq!(dashboard["kind"], "buffer");
    assert_eq!(dashboard["editable"], false);
    assert_eq!(dashboard["mappings"], json!({"j":"next", "k":"previous"}));
    let layout = &dashboard["regions"];
    assert_eq!(layout["selected"], "devbox/review");
    assert_eq!(layout["regions"].as_array().unwrap().len(), 1);
    assert_eq!(layout["regions"][0]["thread"], 2);
    assert!(layout["drawings"].to_string().contains("approval"));
    let all = draw(&["--query", "", "--width", "120"]);
    assert_eq!(all["regions"]["regions"].as_array().unwrap().len(), 4);
    assert_eq!(all["regions"]["regions"][3]["width"], 120);
    assert!(all["regions"]["drawings"].to_string().contains("offline"));
    let local = draw(&["--query", "LAPTOP/review"]);
    assert_eq!(local["regions"]["selected"], "laptop/review");
    let empty = draw(&["--query", "nothing"]);
    assert_eq!(empty["regions"]["regions"], json!([]));
    assert!(empty["regions"]["selected"].is_null());
}

#[test]
fn region_fixture_accepts_a_query_and_only_exposes_opted_in_synthetic_excerpts() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("filter.lua");
    fs::write(
        &script,
        r#"
        local function check(rows)
          assert(not rows[2].last_user_message and not rows[2].last_agent_message)
          if rows[1].last_user_message then
            assert(rows[1].last_user_message == string.rep("界",255))
            assert(rows[1].last_agent_message == "reply tail")
          else
            assert(not rows[1].last_agent_message)
          end
        end
        orb.command("Board", function()
          local b = orb.buf.get_or_create("board", {editable=false})
          orb.view.open(b, {threads=true, filter=true, regions=function(c, rows, q)
            check(rows)
            c:text(1,1,"filter=" .. q)
            local row = 2
            for i, t in ipairs(rows) do
              local text = table.concat({t.workspace_name,t.session_name,t.provider,
                t.last_user_message or "",t.last_agent_message or ""}, " ")
              for pos = 1, #text - #q + 1 do
                if text:sub(pos,pos+#q-1) == q then
                  c:thread(i,row,1,10,1)
                  row = row + 1
                  break
                end
              end
            end
          end})
        end)
        orb.command("Picker", function()
          orb.ui.thread_picker({title="Pick",items=function(rows)
            check(rows)
            return {{index=1, label=rows[1].last_agent_message or "metadata"}}
          end})
        end)
        orb.command("Threads", function()
          orb.ui.threads({title="Static",filter=function(row)
            assert(not row.last_user_message and not row.last_agent_message)
            return true
          end})
        end)
        orb.command("Broken", function()
          local b = orb.buf.get_or_create("broken", {editable=false})
          orb.view.open(b, {threads=true, regions=function(_, rows)
            error(rows[1].last_agent_message)
          end})
        end)
    "#,
    )
    .unwrap();
    let mut input = json!({"query":"reply", "threads":[
        {"execution_host":"a","thread_id":"review","provider":"codex","workspace_name":"Studio",
         "last_user_message":"e\u{301}".to_owned()+&"界".repeat(255),"last_agent_message":"reply\ntail"},
        {"execution_host":"b","thread_id":"review","provider":"other","online":false,
         "last_user_message":"offline prompt","last_agent_message":"offline reply"}
    ]});
    let board = |input: &Value, flags: &[&str]| {
        let args = [&["--command", "Board"][..], flags].concat();
        report(run(home.path(), &script, input, &args))["regions"].take()
    };
    let picker = |input: &Value| report(run(home.path(), &script, input, &["--command", "Picker"]));
    assert_eq!(board(&input, &[])["regions"], json!([]));
    assert_eq!(picker(&input)["rows"][0]["label"], "metadata");
    assert_eq!(board(&input, &["--query", "other"])["selected"], "b/review");
    assert_eq!(
        board(&input, &["--query", "Studio"])["selected"],
        "a/review"
    );
    input["previews"] = json!(true);
    let layout = board(&input, &[]);
    assert_eq!(layout["selected"], "a/review");
    assert_eq!(layout["drawings"][0]["text"], "filter=reply");
    assert_eq!(picker(&input)["rows"][0]["label"], "reply tail");
    let threads = report(run(home.path(), &script, &input, &["--command", "Threads"]));
    assert_eq!(threads["rows"], json!(["a/review", "b/review"]));
    let message = error(run(home.path(), &script, &input, &["--command", "Broken"]));
    assert!(!message.contains("reply tail"), "{message}");
    input["query"] = Value::Null;
    assert_eq!(board(&input, &[])["regions"].as_array().unwrap().len(), 2);
}

#[test]
fn live_region_fixture_rejects_invalid_bindings_and_reserved_ids() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("invalid.lua");
    let fixture = json!({"threads":[{"execution_host":"a","thread_id":"x"}]});
    for (drawing, expected) in [
        ("c:thread(0,1,1,1,1)", "positive integer"),
        ("c:thread(1.5,1,1,1,1)", "positive integer"),
        ("c:thread('1',1,1,1,1)", "positive integer"),
        ("c:thread(2,1,1,1,1)", "out of bounds"),
        ("c:thread(1,1,1,1,1) c:thread(1,2,1,1,1)", "duplicate"),
        ("c:thread(1,1,1,1,1) c:region('other',1,1,1,1)", "overlap"),
        ("c:thread(1,1,1,1,0)", "positive integer"),
        ("c:thread(1,1,1,1,1,'Unknown')", "highlight"),
        ("c:region('absent/target',1,1,1,1)", "ID"),
        ("orb.thread.compose()", "only commands"),
    ] {
        fs::write(
            &script,
            format!(
                r#"
                orb.command("Bad", function()
                  local b = orb.buf.get_or_create("n", {{editable=false}})
                  orb.view.open(b, {{threads=true, regions=function(c) {drawing} end}})
                end)
                "#
            ),
        )
        .unwrap();
        let message = error(run(home.path(), &script, &fixture, &["--command", "Bad"]));
        assert!(
            message.contains("regions") && message.contains(expected),
            "{drawing}: {message}"
        );
    }
}

#[test]
fn region_fixture_rejects_bad_ids_extents_overlaps_and_excess_work() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("bad.lua");
    for (drawing, expected) in [
        ("c:region('a',1,1,1,1) c:region('a',2,1,1,1)", "duplicate"),
        ("c:region('a',1,2,4,2) c:region('b',2,1,2,2)", "overlap"),
        ("c:region('a',1,2,4,2) c:region('b',2,3,1,1)", "overlap"),
        ("c:region('  ',1,1,1,1)", "ID"),
        (r"c:region('a\27',1,1,1,1)", "ID"),
        ("c:region(string.rep('é',65),1,1,1,1)", "ID"),
        ("c:region(string.char(255),1,1,1,1)", "utf-8"),
        ("c:region(12,1,1,1,1)", "string"),
        ("c:region('a',0,1,1,1)", "positive integer"),
        ("c:region('a',1,1.5,1,1)", "positive integer"),
        ("c:region('a',1,1,1,0)", "positive integer"),
        ("c:region('a',1,65535,2,1)", "65535"),
        ("c:region('a',65535,1,1,2)", "65535"),
        ("c:region('a',1,1,1,1,'Unknown')", "highlight"),
        ("c:text(65536,1,'x')", "65535"),
        ("c:buffer(1,1,1,1)", "buffer"),
        ("orb.thread.compose()", "only commands"),
        ("orb.buf.get_or_create('n')", "only commands"),
        (
            "for i=1,257 do c:region(tostring(i),i,1,1,1) end",
            "too many",
        ),
        ("for i=1,257 do c:text(100,1,'') end", "too many"),
        (
            "for i=1,2 do c:text(1,1,string.rep('x',33000)) end",
            "too large",
        ),
    ] {
        fs::write(
            &script,
            format!(
                r#"
          orb.command("Bad", function()
            local b = orb.buf.get_or_create("n", {{editable=false}})
            orb.view.open(b, {{regions=function(c) {drawing} end}})
          end)
        "#
            ),
        )
        .unwrap();
        let message = error(run(home.path(), &script, &json!({}), &["--command", "Bad"]));
        assert!(
            message.contains("regions") && message.contains(expected),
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

#[test]
fn kanban_binds_two_line_cards_across_layouts_and_searches_only_available_fields() {
    let home = tempfile::tempdir().unwrap();
    let mut fixture: Value =
        serde_json::from_str(include_str!("../examples/fixtures/kanban.json")).unwrap();
    let draw = |input: &Value, width: &str, query: &str| {
        report(run(
            home.path(),
            &example("kanban"),
            input,
            &["--command", "Kanban", "--width", width, "--query", query],
        ))
    };
    for width in ["50", "120"] {
        let board = draw(&fixture, width, "");
        assert_eq!(board["editable"], false);
        assert_eq!(board["mappings"].as_object().unwrap().len(), 4);
        let layout = &board["regions"];
        let cards = layout["regions"].as_array().unwrap();
        assert_eq!(layout["selected"], "devbox/review");
        assert_eq!(cards.len(), 8);
        assert_eq!(cards[0]["thread"], 2);
        assert_eq!(cards[1]["id"], "laptop/review");
        assert_eq!(cards[1]["thread"], 1);
        assert_eq!(cards.last().unwrap()["id"], "relay/deploy");
        assert!(cards.iter().all(|card| card["height"] == 2));
        if width == "50" {
            assert!(cards.iter().all(|card| card["column"] == 1));
            assert!(cards[1]["row"].as_u64() > cards[0]["row"].as_u64());
        } else {
            assert_eq!(cards[0]["row"], cards[1]["row"]);
            assert!(cards[1]["column"].as_u64() > cards[0]["column"].as_u64());
        }
        let text = layout["drawings"].to_string();
        for word in [
            "Waiting", "Working", "Review", "Other", "approval", "offline", "東京",
        ] {
            assert!(text.contains(word), "{word} in {text}");
        }
        assert!(!text.contains("redirect") && !text.contains("staging"));
    }
    let pane = serde_json::from_str(include_str!("../examples/fixtures/pane.json")).unwrap();
    assert_eq!(
        draw(&pane, "50", "v1.2")["regions"]["selected"],
        "devbox/review"
    );
    for (query, selected) in [
        ("studio", "devbox/review"),
        ("Launch", "devbox/review"),
        ("DEPLOY", "relay/deploy"),
        ("pi", "builder/linux"),
        ("東京", "devbox/locales"),
        ("laptop/review", "laptop/review"),
        ("redirect", "devbox/review"),
        ("STAGING", "devbox/review"),
    ] {
        assert_eq!(
            draw(&fixture, "120", query)["regions"]["selected"],
            selected,
            "{query}"
        );
    }
    fixture["previews"] = json!(false);
    for query in ["redirect", "staging"] {
        let empty = draw(&fixture, "50", query);
        assert!(empty["regions"]["selected"].is_null());
        assert_eq!(empty["regions"]["regions"], json!([]));
        assert!(
            empty["regions"]["drawings"]
                .to_string()
                .contains("No matches")
        );
    }
}

#[test]
fn kanban_bounds_drawings_and_can_filter_to_cards_beyond_the_limit() {
    let home = tempfile::tempdir().unwrap();
    let threads: Vec<_> = (0..100)
        .map(|i| {
            json!({
                "execution_host":"a".repeat(100),
                "thread_id":format!("{}thread-{i}", "b".repeat(91)),
                "thread_name":"界".repeat(85),
                "status":"working",
            })
        })
        .collect();
    let pane = json!({"threads":threads});
    for width in ["1", "50", "120"] {
        let draw = |query: &str| {
            report(run(
                home.path(),
                &example("kanban"),
                &pane,
                &["--command", "Kanban", "--query", query, "--width", width],
            ))
        };
        let result = draw("");
        assert_eq!(result["regions"]["regions"].as_array().unwrap().len(), 60);
        assert!(
            result["regions"]["drawings"]
                .to_string()
                .contains("60 of 100")
        );
        assert_eq!(draw("thread-99")["regions"]["regions"][0]["thread"], 100);
    }
}

#[test]
fn scoped_fixture_replays_safe_identity_events_and_preserves_thread_enter() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("links.lua");
    fs::write(
        &script,
        r#"
        local log = ""
        orb.on("WindowFocused", function(e) log = e.tab .. "/" .. e.window end)
        orb.on("ThreadSelected", function(e)
          assert(not e.thread.last_user_message)
          log = log .. " " .. e.thread.execution_host
          orb.emit("links.lua:Pick", {id=e.thread.thread_id})
        end)
        orb.on("links.lua:Pick", function(e) log = log .. "/" .. e.data.id end)
        orb.on("BufferChanged", function(e)
          assert(not e.text)
          log = log .. " " .. e.buffer .. "@" .. e.revision
        end)
        orb.on("ThreadEnter", function(row)
          assert(not row.thread and not row.last_user_message)
          log = log .. " opened " .. row.execution_host .. "/" .. row.thread_id
        end)
        orb.ui.statusline(function() return log end)
    "#,
    )
    .unwrap();
    let mut fixture = json!({"previews":true, "threads":[
        {"execution_host":"a","thread_id":"x"},
        {"execution_host":"b","thread_id":"x","last_user_message":"secret"}
    ], "events":[
        {"name":"WindowFocused","tab":"review","window":"source"},
        {"name":"ThreadSelected","window":"source","index":2},
        {"name":"BufferChanged","window":"notes","buffer":"Todo","revision":4},
        {"name":"ThreadEnter","index":2}
    ]});
    let action = &["--statusline"];
    let result = report(run(home.path(), &script, &fixture, action));
    assert_eq!(result["text"], "review/source b/x Todo@4 opened b/x");
    fixture["events"][1]["index"] = json!(3);
    assert!(error(run(home.path(), &script, &fixture, action)).contains("index"));
}

#[test]
fn scoped_callbacks_reject_host_event_forgery_impersonation_and_navigation() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("links.lua");
    let fixture = json!({"events":[{"name":"WindowFocused","window":"notes"}]});
    for (body, expected) in [
        ("orb.emit('ThreadSelected', {})", "namespace"),
        ("orb.emit('other.lua:Pick', {})", "namespace"),
        ("orb.thread.compose()", "commands and keys"),
        ("orb.emit('links.lua:Loop', {})", "cycle"),
    ] {
        fs::write(
            &script,
            format!(
                r#"
            orb.on("WindowFocused", function() {body} end)
            orb.on("links.lua:Loop", function() orb.emit("links.lua:Loop", {{}}) end)
            orb.ui.statusline(function() return "done" end)
        "#
            ),
        )
        .unwrap();
        let message = error(run(home.path(), &script, &fixture, &["--statusline"]));
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn a_wide_or_deep_fanout_is_bounded_even_without_a_cycle() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("links.lua");
    let fixture = json!({"events":[{"name":"WindowFocused","window":"notes"}]});
    for (body, expected) in [
        (
            "orb.on('WindowFocused',function() for i=1,33 do orb.emit('links.lua:Change',i) end end)",
            "queue",
        ),
        (
            r#"
            orb.on('WindowFocused',function() orb.emit('links.lua:Go1') end)
            for i=1,12 do
              local nextEvent = 'links.lua:Go'..(i+1)
              orb.on('links.lua:Go'..i, function() orb.emit(nextEvent) end)
            end
        "#,
            "depth",
        ),
    ] {
        fs::write(
            &script,
            format!("{body}\norb.ui.statusline(function() return 'done' end)"),
        )
        .unwrap();
        let message = error(run(home.path(), &script, &fixture, &["--statusline"]));
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn composer_fixture_checks_all_editor_contexts_without_inputs_or_events() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("composer.lua");
    fs::write(&script,r#"
        orb.on("ThreadEnter", function() error("private event") end)
        orb.ui.composer("safe", function(v)
            for k in pairs(v) do assert(k=="kind" or k=="width" or k=="height") end
            assert(v.width == 42 and v.height == 12)
            assert(v.kind and not v.text and not v.key and not v.registers)
            return {vim=true,rows={{text="private row"}, "editor", {control="external"}, "controls"}}
        end)
        orb.ui.composer("fail",function(v)
            if v.kind == "answer" then error("private message") end
            return {rows={"editor"}}
        end)
        orb.ui.composer("missing",function() return {rows={"controls"}} end)
        orb.ui.composer("duplicate",function() return {rows={"editor","editor"}} end)
        orb.ui.composer("sparse",function() return {rows={[2]="editor"}} end)
        orb.ui.composer("badmode",function() return {vim=1,rows={"editor"}} end)
        orb.ui.composer("sends",function() return {rows={"editor"},send=true} end)
        orb.ui.composer("key",function() return {rows={"editor",{key="F3"}}} end)
        orb.ui.composer("unsafe",function() return {rows={"editor",{control="private"}}} end)
    "#).unwrap();
    let fixture = json!({"width":42,"height":12,"previews":true,"threads":[{"execution_host":"dev","thread_id":"a"}],"events":[{"name":"ThreadEnter","index":1}]});
    let check = |name| run(home.path(), &script, &fixture, &["--composer", name]);
    assert_eq!(report(check("safe")), json!({"kind":"composer"}));
    for name in [
        "fail",
        "missing",
        "duplicate",
        "sparse",
        "badmode",
        "sends",
        "key",
        "unsafe",
        "unknown",
    ] {
        let message = error(check(name));
        assert!(
            message.contains("composer") && !message.contains("private"),
            "{message}"
        );
    }
}

#[test]
fn playground_accepts_one_optional_entry_point_and_never_opens_a_profile_for_help() {
    let home = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_orbmux"))
            .env_clear()
            .env("HOME", home.path())
            .current_dir(home.path())
            .args(["plug", "playground"])
            .args(args)
            .output()
            .unwrap()
    };
    let help = run(&["--help"]);
    let text = String::from_utf8(help.stdout).unwrap();
    assert!(
        help.status.success()
            && text.contains("--fixture")
            && text.contains("--dashboard")
            && text.contains("--dependency"),
        "{text}"
    );
    assert!(
        error(run(&[".", "--command", "Open", "--composer", "edit"]))
            .contains("cannot be used with")
    );
    let missing = run(&[".", "--fixture", "missing.json"]);
    assert!(error(missing).contains("fixture"));
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}
