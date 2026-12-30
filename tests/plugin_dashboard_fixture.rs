//! Exercise the dashboard API without a daemon or configuration discovery.
use serde_json::{Value, json};
use std::process::{Command, Output};

fn fixture() -> Value {
    json!({"dashboard": {
        "workspace":"Work", "selected_session":"desktop/empty",
        "workspaces":[{"name":"Work"}],
        "hosts":[{"host":"desktop","online":true},{"host":"other","online":false}],
        "sessions":[
            {"session_host":"desktop","session_id":"empty","session_name":"Empty","online":true,"workspace_name":"Work"},
            {"session_host":"desktop","session_id":"shared","session_name":"Shared","online":true,"workspace_name":"Work"}
        ],
        "threads":[
            {"execution_host":"desktop","thread_id":"same","session_host":"desktop","session_id":"shared","workspace_name":"Work"},
            {"execution_host":"other","thread_id":"same","session_host":"desktop","session_id":"shared","workspace_name":"Work","online":false}
        ],
        "archived_sessions":[
            {"session_host":"desktop","session_id":"old","session_name":"Old","online":true,"workspace_name":"Work"}
        ],
        "archived_threads":[
            {"execution_host":"other","thread_id":"old","session_host":"desktop","session_id":"old","workspace_name":"Work"}
        ]
    }})
}

fn run(script: &str, data: Value, flags: &[&str]) -> Output {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("home.lua"), script).unwrap();
    std::fs::write(dir.path().join("data.json"), data.to_string()).unwrap();
    Command::new(env!("CARGO_BIN_EXE_orbmux"))
        .env_clear()
        .env("HOME", dir.path())
        .current_dir(dir.path())
        .args(["plug", "test", "home.lua", "--fixture", "data.json"])
        .args(flags)
        .output()
        .unwrap()
}

fn report(result: Output) -> Value {
    assert!(result.status.success(), "{result:?}");
    serde_json::from_slice(&result.stdout).unwrap()
}

fn denied(result: Output, why: &str) {
    assert!(
        !result.status.success() && result.stdout.is_empty(),
        "{result:?}"
    );
    assert!(
        String::from_utf8_lossy(&result.stderr).contains(why),
        "{result:?}"
    );
}

const DASHBOARD: &str = r#"
local retained
orb.ui.dashboard("home", function()
  local b = orb.buf.get_or_create("home", {editable=false})
  orb.keymap.set("s", function(view)
    local s = orb.dashboard.snapshot()
    assert(view.selected == "desktop/same")
    ACTION
  end, {buffer=b})
  return b, {threads=true, regions=function(c, rows)
    local s = orb.dashboard.snapshot("active")
    local a = orb.dashboard.snapshot("archived")
    assert(s.selected_session == "desktop/empty" and s.sessions[1].session_name == "Empty")
    assert(s.workspace == "Work" and #s.sessions == 2 and #s.threads == 2)
    assert(#a.sessions == 1 and a.sessions[1].archived and a.threads[1].thread_id == "old")
    assert(s.threads[1].workspace_name == "Work" and not s.threads[2].online)
    assert(not s.archived_threads and not s.threads[1].last_user_message)
    assert(#rows == 2 and rows[2].execution_host == "other")
    c:thread(1,1,1,20,1)
    retained = s.threads[1]
    c:title(retained,1,4,12,"Title")
  end}
end)
"#;

#[test]
fn scoped_snapshot_and_title_slot_never_return_operator_text() {
    let mut data = fixture();
    data["previews"] = json!(true);
    data["dashboard"]["threads"][0]["last_user_message"] = json!("EXCERPT");
    let result = report(run(
        &DASHBOARD.replace("ACTION", ""),
        data,
        &["--dashboard", "home"],
    ));
    assert_eq!(
        result["regions"]["titles"],
        json!([{
            "address":"desktop/same", "row":1, "column":4, "width":12, "highlight":"Title"
        }])
    );
    assert!(!result.to_string().contains("EXCERPT"));
}

#[test]
fn operator_title_slots_require_bound_threads_and_share_the_drawing_limit() {
    let template = DASHBOARD.replace("ACTION", "");
    for (drawing, message) in [
        ("c:title(s.sessions[1],1,1,1)", "expected a thread"),
        ("c:title(rows[1],1,1,1)", "original row"),
        ("c:title(retained,1,1,0)", "positive integer"),
        ("c:title(retained,1,65535,2)", "outside canvas"),
        (
            "c:text(1,1,'X') for i=1,256 do c:title(retained,i,1,1) end",
            "too many canvas drawings",
        ),
    ] {
        let script = template.replace(r#"c:title(retained,1,4,12,"Title")"#, drawing);
        denied(run(&script, fixture(), &["--dashboard", "home"]), message);
    }
}

#[test]
fn command_prefix_and_region_mapping_describe_one_bound_request() {
    let script = r#"
        orb.command("Open",function()
          local s = orb.dashboard.snapshot()
          assert(orb.dashboard.request("thread.create",s.sessions[1],s.hosts[1]))
        end)
        orb.keymap.set("<prefix>T", function()
          orb.dashboard.request("session.restore",orb.dashboard.snapshot("archived").sessions[1])
        end)
    "#;
    let cmd = report(run(script, fixture(), &["--command", "Open"]));
    assert_eq!(cmd["kind"], "dashboard_action");
    assert_eq!(cmd["action"], "thread_create");
    assert_eq!(cmd["target"][0]["session_id"], "empty");
    assert_eq!(cmd["target"][1]["host"], "desktop");
    let key = report(run(script, fixture(), &["--key", "<prefix>T"]));
    assert_eq!(key["action"], "session_restore");
    assert_eq!(key["target"]["session_id"], "old");
    let mut data = fixture();
    data["dashboard_key"] = json!("s");
    let action = report(run(
        &DASHBOARD.replace(
            "ACTION",
            r#"return orb.dashboard.request("thread.open",s.threads[1])"#,
        ),
        data,
        &["--dashboard", "home"],
    ));
    assert_eq!(action["action"], "thread_open");
    assert_eq!(action["target"]["execution_host"], "desktop");
}

#[test]
fn forged_changed_and_stale_rows_do_not_confer_authority() {
    let mut data = fixture();
    data["dashboard_key"] = json!("s");
    for action in [
        r#"orb.dashboard.request("thread.open",retained)"#,
        r#"local copy = {} for k,v in pairs(s.threads[1]) do copy[k]=v end orb.dashboard.request("thread.open",copy)"#,
        r#"s.threads[1].execution_host="other" orb.dashboard.request("thread.open",s.threads[1])"#,
        r#"orb.dashboard.request("session.delete",s.threads[1])"#,
        r#"orb.dashboard.request("session.restore",s.sessions[1])"#,
        r#"orb.dashboard.request("thread.archive",orb.dashboard.snapshot("archived").threads[1])"#,
        r#"orb.dashboard.request("session.create", "suggested name")"#,
        r#"orb.dashboard.request("thread.create",s.sessions[1],{host="desktop"})"#,
        r#"orb.dashboard.request("session.delete",s.sessions[1],true)"#,
        r#"orb.dashboard.request("session.create") orb.dashboard.request("workspace.create")"#,
    ] {
        denied(
            run(
                &DASHBOARD.replace("ACTION", action),
                data.clone(),
                &["--dashboard", "home"],
            ),
            "orb.dashboard.request",
        );
    }
}

#[test]
fn no_requests_from_renderers_events_or_mixed_commands() {
    let render = DASHBOARD.replace("ACTION", "").replace(
        "c:thread(1,1,1,20,1)",
        r#"orb.dashboard.request("session.create")"#,
    );
    denied(
        run(&render, fixture(), &["--dashboard", "home"]),
        "foreground",
    );
    let mut data = fixture();
    data["events"] = json!([{"name":"WindowFocused","tab":"main","window":"home"}]);
    let event = r#"orb.on("WindowFocused", function() orb.dashboard.request("session.create") end)
                   orb.command("Check",function() end)"#;
    denied(run(event, data, &["--command", "Check"]), "foreground");
    let mixed = r#"orb.command("Mix",function() orb.dashboard.request("session.create") orb.thread.compose() end)"#;
    denied(run(mixed, fixture(), &["--command", "Mix"]), "dashboard");
}

#[test]
fn invalid_synthetic_addresses_are_rejected_before_plugin_load() {
    let mut data = fixture();
    data["dashboard"]["threads"][1]["execution_host"] = json!("desktop");
    denied(
        run("error('plugin loaded')", data, &["--dashboard", "home"]),
        "duplicate",
    );
}

const PANELS: &str = r#"
orb.ui.dashboard("home", function()
  local b = orb.buf.get_or_create("inbox", {editable=false})
  return b, {panels=function(mode, archived)
    return {
      title = (archived and "Old " or "") .. mode,
      empty = "Nothing pending", empty_session = "Nothing here",
      keys = {x = "next"}, hints = {"x move", "@new"}, activity = false
    }
  end}
end)
"#;

#[test]
fn dashboard_panels_compile_each_page_without_row_payloads() {
    let result = report(run(PANELS, fixture(), &["--dashboard", "home"]));
    let pages = &result["panels"];
    assert_eq!(pages["members"]["active"]["title"], "members");
    assert_eq!(pages["sessions"]["archived"]["title"], "Old sessions");
    assert_eq!(pages["hosts"]["active"]["keys"]["x"], "next");
    assert!(!result.to_string().contains("desktop"));
}

#[test]
fn dashboard_panels_reject_hints_that_would_be_silently_truncated() {
    for hints in [
        r#"{[1]="first", [3]="last"}"#,
        r#"{"first", extra="hidden"}"#,
        r#"{[0]="hidden", [1]="first"}"#,
    ] {
        let script = PANELS.replace(r#"{"x move", "@new"}"#, hints);
        denied(run(&script, fixture(), &["--dashboard", "home"]), "dense");
    }
}

#[test]
fn dashboard_panels_bound_labels_and_mappings_before_copying_them() {
    let many_keys = ('A'..='Z')
        .chain('s'..='z')
        .map(|key| format!(r#"{key} = "next""#))
        .collect::<Vec<_>>()
        .join(", ");
    for (from, to, why) in [
        (r#"x = "next""#, many_keys.as_str(), "too many panel keys"),
        (
            r#"{"x move", "@new"}"#,
            r#"(function() local t = {} for i=1,25 do t[i]=false end return t end)()"#,
            "too many panel",
        ),
        (
            r#""x move""#,
            r#"string.rep("x",257)"#,
            "invalid panel text",
        ),
        (
            r#""Nothing pending""#,
            r#"string.rep("x",257)"#,
            "invalid panel text",
        ),
        (r#""next""#, r#"string.rep("x",257)"#, "invalid panel text"),
    ] {
        denied(
            run(
                &PANELS.replace(from, to),
                fixture(),
                &["--dashboard", "home"],
            ),
            why,
        );
    }
}

#[test]
fn dashboard_panels_cannot_rebind_destructive_keys_or_mix_renderers() {
    for (from, to, why) in [
        ("x =", "a =", "reserved panel key"),
        ("x =", "['1'] =", "reserved panel key"),
        ("x = \"next\"", "x = \"delete\"", "unknown variant"),
        ("Nothing here", "unsafe\\027[2J", "invalid panel text"),
        ("editable=false", "editable=true", "read-only"),
        (
            "{panels=",
            "{regions=function() end, panels=",
            "combine panels",
        ),
        (
            "mode, archived)",
            "mode, archived) if mode=='hosts' then error('bad page') end",
            "bad page",
        ),
    ] {
        denied(
            run(
                &PANELS.replace(from, to),
                fixture(),
                &["--dashboard", "home"],
            ),
            why,
        );
    }
}
