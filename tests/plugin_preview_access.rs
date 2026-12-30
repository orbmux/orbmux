//! Two isolated clients, two scripts and real operator reads, all on private tmux.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;

const SCRIPT: &str = r#"
local remembered
local function matches(text, query)
  for i = 1, #text - #query + 1 do
    if text:sub(i, i + #query - 1) == query then return true end
  end
  return false
end
local function label(t)
  assert(t.draft == nil)
  if t.last_user_message then remembered = t.last_user_message end
  return (t.last_user_message or "metadata only") .. "|" .. (t.last_agent_message or "none")
end
orb.command("Board", function()
  local b = orb.buf.get_or_create("view", {editable=false, text="Detached document"})
  orb.view.open(b, {threads=true, filter=true, regions=function(c, threads, query)
    local text = label(threads[1])
    if query == "fail" then error(remembered) end
    if matches(text, query) then
      local selected = c:thread(1,1,1,c.width,1)
      c:text(1,1,"Board " .. text)
      c:text(2,1,threads[1].thread_name .. (selected and " selected" or " idle"))
    else c:text(1,1,"No match") end
  end})
end)
orb.command("Search", function()
  orb.ui.thread_picker({title="Search", items=function(threads, query)
    local text = label(threads[1])
    if matches(text, query) then return {{index=1,label="Picker " .. text}} end
    return {}
  end})
end)
"#;

fn setup() -> (Orb, tmux::Tmux) {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Run both suites"]);
    let config = plug::config(&orb.dir);
    fs::write(config.join("plugin/one.lua"), SCRIPT).unwrap();
    fs::write(
        config.join("plugin/two.lua"),
        SCRIPT.replace("Board", "Other").replace("Search", "Find"),
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    (orb, tm)
}

fn grant(tm: &tmux::Tmux, pane: &str) {
    tm.command(pane, "Plug previews one.lua");
    tm.shows(pane, "Allow conversation excerpts");
    tm.shows(pane, "all workspaces");
    tm.shows(pane, "remember");
    tm.keys(pane, &["y"]);
}

#[test]
fn preview_permission_is_scoped_to_one_instance_and_one_client() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Board");
    tm.shows(&pane, "Board metadata only|none");
    tm.command(&pane, "Plug previews one.lua");
    tm.shows(&pane, "Allow conversation excerpts");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Board metadata only|none");
    grant(&tm, &pane);
    tm.shows(&pane, "Board Run both suites|Now checking integration.");
    tm.keys(&pane, &["/", "suites", "Enter"]);
    tm.shows(&pane, "/suites");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Tab 2 · review");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Tab 1 · main");
    tm.shows(&pane, "/suites");
    orb.run(&["rename-thread", "Renamed"]);
    tm.shows(&pane, "Renamed selected");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Renamed selected");
    tm.shows(&pane, "/suites");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Other");
    tm.shows(&pane, "Other metadata only|none");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Search");
    tm.shows(&pane, "Picker Run both suites|Now checking integration.");
    tm.keys(&pane, &["Escape"]);
    tm.command(&pane, "Find");
    tm.shows(&pane, "Picker metadata only|none");
    let other = tm.all_threads(&orb, &[]);
    tm.shows(&other, "n new thread");
    tm.command(&other, "Board");
    tm.shows(&other, "Board metadata only|none");
}

#[test]
fn revoke_retires_the_live_view_and_reload_does_not_restore_access_or_diagnostics() {
    let (orb, tm) = setup();
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Now checking integration.");
    tm.keys(&pane, &["i", "private-reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.command(&pane, "Board");
    tm.shows(&pane, "Board metadata only|none");
    grant(&tm, &pane);
    tm.shows(&pane, "Board Run both suites|Now checking integration.");
    tm.keys(&pane, &["/", "fail", "Enter"]);
    tm.shows(&pane, "details hidden");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "details hidden");
    let health = tm.capture(&pane);
    assert!(
        !health.contains("Run both suites") && !health.contains("private-reply"),
        "{health}"
    );
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Plug revoke one.lua");
    tm.shows(&pane, "Detached document");
    assert!(!tm.capture(&pane).contains("Run both suites"));
    tm.keys(&pane, &["q", "i", " kept"]);
    tm.shows(&pane, "private-reply kept");
    tm.keys(&pane, &["F5"]);
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.command(&pane, "Board");
    tm.shows(&pane, "Board metadata only|none");
    grant(&tm, &pane);
    tm.shows(&pane, "Board Run both suites|Now checking integration.");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.shows(&pane, "Detached document");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Search");
    tm.shows(&pane, "Picker metadata only|none");
}

#[test]
fn revoking_a_plugin_clears_its_picker_in_another_pane() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    grant(&tm, &pane);
    tm.keys(&pane, &["C-b", "\""]);
    tm.shows(&pane, "▶ Pane 2");
    tm.command(&pane, "Search");
    tm.shows(&pane, "Picker Run both suites");
    tm.keys(&pane, &["C-b", "Up"]);
    tm.shows(&pane, "▶ Pane 1");
    tm.command(&pane, "Plug revoke one.lua");
    tm.shows(&pane, "Revoked");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains("Run both suites") && !frame.contains("Picker "),
        "{frame}"
    );
    tm.keys(&pane, &["C-b", "Down"]);
    tm.command(&pane, "Other");
    tm.shows(&pane, "Other metadata only|none");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_session_and_late_excerpt_cannot_replace_the_visible_snapshot() {
    use axum::{Json, Router, routing::get};
    use serde_json::{Value, json};
    use std::{future::ready, time::Duration};
    use tokio::{
        sync::{mpsc, oneshot},
        time::timeout,
    };

    let (mut orb, tm) = setup();
    let panels = orb.run(&["hosts"]);
    let sessions = orb.run(&["list-sessions"]);
    let config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    orb.stop();
    let (send, mut requests) = mpsc::unbounded_channel();
    let app = Router::new()
        .route("/sessions", get(move || ready(Json(sessions.clone()))))
        .route("/hosts", get(move || ready(Json(panels.clone()))))
        .route(
            "/plugin-excerpts",
            get(move || {
                let (release, rx) = oneshot::channel::<Value>();
                let _ = send.send(release);
                async move { Json(rx.await.unwrap_or_default()) }
            }),
        );
    let socket = tokio::net::TcpListener::bind(config["listen"].as_str().unwrap())
        .await
        .unwrap();
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });

    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Board");
    tm.shows(&pane, "Board metadata only|none");
    assert!(requests.try_recv().is_err());
    grant(&tm, &pane);
    let response = |session: &str, message: &str| {
        json!({
            "execution_host": "devbox", "thread_id": "default",
            "session_host": "devbox", "session_id": session, "last_user_message": message,
        })
    };
    let wait = Duration::from_secs(5);
    let first = timeout(wait, requests.recv()).await.unwrap().unwrap();
    first.send(response("other", "private")).unwrap();
    let second = timeout(wait, requests.recv()).await.unwrap().unwrap();
    assert!(tm.capture(&pane).contains("Board metadata only|none"));
    second.send(response("default", "first turn")).unwrap();
    tm.shows(&pane, "Board first turn|none");
    // All summary fields are identical when the next turn finishes.
    let third = timeout(wait, requests.recv()).await.unwrap().unwrap();
    third.send(response("default", "second turn")).unwrap();
    tm.shows(&pane, "Board second turn|none");
    let late = timeout(wait, requests.recv()).await.unwrap().unwrap();
    tm.command(&pane, "Plug revoke one.lua");
    tm.shows(&pane, "Detached document");
    let _ = late.send(response("default", "late turn"));
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Board");
    tm.shows(&pane, "Board metadata only|none");
    assert!(
        timeout(Duration::from_millis(650), requests.recv())
            .await
            .is_err()
    );
    assert!(!tm.capture(&pane).contains("late turn"));
}
