//! Thread-bound regions in a real client on a private tmux server.
mod common;
#[allow(dead_code)]
#[path = "common/hosts.rs"]
mod hosts;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

const LIVE: &str = r#"
local function draw(c, threads)
  local order = {}
  for i in ipairs(threads) do order[i] = i end
  table.sort(order, function(i, j)
    local a, b = threads[i], threads[j]
    if a.thread_name == b.thread_name then return a.execution_host > b.execution_host end
    return a.thread_name > b.thread_name
  end)

  c:text(1, 1, "Live threads " .. #threads)
  local row = 2
  for position, index in ipairs(order) do
    local t = threads[index]
    local active = c:thread(index, row, 1, c.width, 2, "Accent")
    local state = t.online and (t.pending_request or t.status) or "offline"
    c:text(row, 1, (active and "> " or "  ") .. position .. " " ..
      t.execution_host .. " " .. t.thread_name .. " " .. state)
    c:text(row + 1, 1, "Workspace " .. t.workspace_name)
    row = row + (c.width < 60 and 40 or 2)
  end
  local active = c:region("notes", row, 1, 12, 1)
  c:text(row, 1, active and "> Notes" or "  Notes")
end

orb.command("Live", function()
  local buf = orb.buf.get_or_create("live", { editable = false, text = "Live view notes" })
  orb.keymap.set("j", function(ctx)
    local next = 1
    for i, item in ipairs(ctx.regions) do
      if item.id == "notes" then
        assert(item.thread == nil)
      else
        local t = ctx.threads[item.thread]
        assert(item.id == t.execution_host .. "/" .. t.thread_id)
        assert(t.workspace_name ~= nil and t.draft == nil)
      end
      if item.id == ctx.selected then next = i % #ctx.regions + 1 end
    end
    return ctx.regions[next].id
  end, { buffer = buf })
  orb.view.open(buf, { regions = draw, threads = true })
end)
"#;

fn client(orb: &Orb, placement: &str) -> Tmux {
    let config = plug::config(&orb.dir);
    fs::write(config.join("plugin/live.lua"), LIVE).unwrap();
    fs::write(
        config.join("init.lua"),
        format!(r#"require("plug").place({{["live.lua"]="{placement}"}})"#),
    )
    .unwrap();
    plug::client(orb, &orb.dir)
}

#[test]
fn rename_reorders_the_selected_thread_and_enter_leaves_the_approval_and_reply_untouched() {
    let mut orb = hosts::orb("devbox", &[]);
    orb.start();
    fs::write(
        orb.dir.join("workspaces.json"),
        r#"{"Studio":["devbox/main"]}"#,
    )
    .unwrap();
    orb.run(&["say", "Message snapshots"]);
    let tm = client(&orb, "current");
    let pane = tm.dashboard(&orb, &["--thread", "devbox/main"]);
    tm.shows(&pane, "One more.");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");

    let other = orb.dir.join("work/other");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("step-approval"), "").unwrap();
    let row = orb.run(&[
        "park",
        "Run the callback check",
        "--name",
        "Alpha",
        "--session",
        "devbox/main",
        "--directory",
        other.to_str().unwrap(),
    ]);
    let key = format!("devbox/{}", row["thread_id"].as_str().unwrap());
    orb.run(&["--thread", &key, "send"]);
    tm.command(&pane, "Live");
    tm.shows(&pane, "> 1 devbox main");
    tm.shows(&pane, "Workspace Studio");
    tm.shows(&pane, "2 devbox Alpha approval");
    assert!(!tm.capture(&pane).contains("private reply"));
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> 2 devbox Alpha approval");

    // Both the snapshot index and the display position change, with identical totals.
    orb.run(&["--thread", &key, "rename-thread", "zulu"]);
    tm.shows(&pane, "> 1 devbox zulu approval");
    let before = orb.run(&["--thread", &key, "status"]);
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Permission requested");
    tm.shows(&pane, "Run the callback check");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> 1 devbox zulu approval");
    tm.keys(&pane, &["q", "i", " kept"]);
    tm.shows(&pane, "› private reply kept");
    let after = orb.run(&["--thread", &key, "status"]);
    assert_eq!(
        after["summary"]["pending_request"],
        before["summary"]["pending_request"]
    );
    assert_eq!(after["turns"], before["turns"]);
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn disappearing_or_offline_remote_never_opens_the_local_thread_with_the_same_id() {
    let mut laptop = hosts::orb("laptop", &[]);
    let mut dev = hosts::orb("devbox", &["laptop"]);
    hosts::link(&laptop, &dev);
    dev.start();
    laptop.start();
    dev.run(&["say", "Permission scope"]);
    let tm = client(&laptop, "current");
    let pane = tm.all_threads(&laptop, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Live");
    tm.shows(&pane, "> 1 laptop main");
    tm.shows(&pane, "2 devbox main question");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> 2 devbox main question");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Question on devbox");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> 2 devbox main question");

    dev.run(&["archive-thread"]);
    tm.shows(&pane, "Live threads 1");
    assert!(!tm.capture(&pane).contains("> "));
    tm.keys(&pane, &["Enter"]);
    dev.run(&["restore-thread"]);
    tm.shows(&pane, "2 devbox main question");
    assert!(!tm.capture(&pane).contains("> "));
    tm.keys(&pane, &["Enter", "j"]);
    tm.shows(&pane, "> 1 laptop main");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> 2 devbox main question");
    dev.stop();
    tm.shows(&pane, "> 2 devbox main offline");
    tm.keys(&pane, &["Enter", "j"]);
    tm.shows(&pane, "> Notes");
    tm.keys(&pane, &["Enter", "j"]);
    tm.shows(&pane, "> 1 laptop main");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
    assert_eq!(laptop.run(&["status"])["turns"], serde_json::json!([]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn focus_changes_and_disconnects_while_the_reader_is_loading_cancel_the_open() {
    use axum::{Json, Router, routing::get};
    use std::{future::ready, time::Duration};
    use tokio::{
        sync::{mpsc, oneshot, watch},
        time::timeout,
    };

    // Replay the real catalog and hold each reader response until the test releases it.
    let mut orb = Orb::new();
    orb.start();
    let (catalog, panels) = watch::channel(orb.run(&["hosts"]));
    let sessions = orb.run(&["list-sessions"]);
    let reader = orb.run(&["status"]);
    orb.stop();
    let (send, mut requests) = mpsc::unbounded_channel();
    let app = Router::new()
        .route("/sessions", get(move || ready(Json(sessions.clone()))))
        .route("/hosts", get(move || ready(Json(panels.borrow().clone()))))
        .route(
            "/status",
            get(move || {
                let (release, reply) = oneshot::channel::<()>();
                send.send(release).unwrap();
                let reader = reader.clone();
                async move {
                    let _ = reply.await;
                    Json(reader)
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind(hosts::config(&orb)["listen"].as_str().unwrap())
        .await
        .unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let tm = client(&orb, "split");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Live");
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "> 1 devbox");
    tm.keys(&pane, &["Enter"]);
    let stale = timeout(Duration::from_secs(5), requests.recv())
        .await
        .unwrap()
        .unwrap();
    tm.keys(&pane, &["C-b", "Up"]);
    tm.shows(&pane, "▶ Pane 1");
    let _ = stale.send(()); // The client may have closed this request already.
    tm.keys(&pane, &["C-b", "Down", "j"]);
    tm.shows(&pane, "> Notes");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> 1 devbox");
    // tmux can still deliver keys to a terminal that lost focus. A background
    // Enter must not even request the conversation, and j must not be replayed.
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[O\rj"]);
    assert!(
        timeout(Duration::from_millis(300), requests.recv())
            .await
            .is_err()
    );
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[I"]);
    tm.keys(&pane, &["Enter"]);
    let disconnected = timeout(Duration::from_secs(5), requests.recv())
        .await
        .unwrap()
        .unwrap();
    // The conversation succeeded, but the latest catalog no longer allows opening it.
    catalog.send_modify(|hosts| hosts[0]["online"] = false.into());
    let _ = disconnected.send(());
    tm.shows(&pane, "default offline");
    catalog.send_modify(|hosts| hosts[0]["online"] = true.into());
    tm.shows(&pane, "default parked");
    tm.keys(&pane, &["Enter"]);
    let fresh = timeout(Duration::from_secs(5), requests.recv())
        .await
        .unwrap()
        .unwrap();
    fresh.send(()).unwrap();
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> 1 devbox");
}

#[test]
fn backspace_restores_a_scrolled_split_or_popup_and_close_returns_to_the_original_reader() {
    for (placement, marker) in [("split", "▶ Pane 2"), ("popup", "┌")] {
        let mut orb = Orb::new();
        orb.start();
        orb.run(&["say", "Open command session"]);
        orb.run(&[
            "park",
            "Other thread body",
            "--name",
            "Alpha",
            "--session",
            "devbox/default",
        ]);
        let tm = client(&orb, placement);
        let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
        tm.shows(&pane, "Turn finished");
        tm.run(&["resize-window", "-t", &pane, "-x", "50", "-y", "32"]);
        tm.keys(&pane, &["i", "parked reply", "F5"]);
        tm.shows(&pane, "Local draft");
        tm.command(&pane, "Live");
        tm.shows(&pane, marker);
        tm.shows(&pane, "> 1 devbox default");
        tm.keys(&pane, &["j"]);
        tm.shows(&pane, "> 2 devbox Alpha");
        tm.keys(&pane, &["Enter"]);
        tm.shows(&pane, "Other thread body");
        tm.keys(&pane, &["BSpace"]);
        tm.shows(&pane, "> 2 devbox Alpha");
        tm.shows(&pane, marker);
        assert!(!tm.capture(&pane).contains("Live threads"));
        tm.keys(&pane, &["q", "i", " kept"]);
        tm.shows(&pane, "› parked reply kept");
        assert!(!tm.capture(&pane).contains(marker));
        assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn a_slow_zoom_chord_in_the_reader_preserves_the_original_sessions_tab() {
    let mut orb = Orb::new();
    orb.start();
    let tm = client(&orb, "current");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.keys(&pane, &["C-b", "\"", "s"]);
    tm.shows(&pane, "Active sessions");
    tm.command(&pane, "Live");
    tm.shows(&pane, "> 1 devbox default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Write a prompt");

    // Let the prefix show the session's members before completing the chord.
    tm.keys(&pane, &["C-b"]);
    tm.shows(&pane, "Esc sessions");
    tm.keys(&pane, &["z"]);
    tm.shows(&pane, "▶ Pane 2 · zoom");
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> 1 devbox default");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Active sessions");
}

#[test]
fn opening_the_underlying_reader_from_a_popup_keeps_backspace_in_an_active_reply() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["say", "Open command session"]);
    let tm = client(&orb, "popup");
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.command(&pane, "Live");
    tm.shows(&pane, "> 1 devbox default");
    tm.shows(&pane, "┌");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Open command session");
    assert!(!tm.capture(&pane).contains('┌'));
    tm.keys(&pane, &["i", "x", "BSpace", " edited"]);
    tm.shows(&pane, "› private reply edited");
    tm.keys(&pane, &["F5"]);
    tm.shows(&pane, "Local draft");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "> 1 devbox default");
    tm.shows(&pane, "┌");
    tm.keys(&pane, &["q", "i", " again"]);
    tm.shows(&pane, "› private reply edited again");
    assert!(!tm.capture(&pane).contains('┌'));
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn reload_in_the_reader_retires_the_suspended_view_but_keeps_its_document_and_close_path() {
    let mut orb = Orb::new();
    orb.start();
    let tm = client(&orb, "split");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Live");
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "> 1 devbox default");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Write a prompt");
    fs::write(
        plug::config(&orb.dir).join("plugin/live.lua"),
        LIVE.replace("Live threads", "Updated threads"),
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.shows(&pane, "Write a prompt");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Live view notes");
    let frame = tm.capture(&pane);
    assert!(
        !frame.contains("Live threads") && !frame.contains("Updated threads"),
        "{frame}"
    );
    tm.keys(&pane, &["q", "n", "back in dashboard"]);
    tm.shows(&pane, "back in dashboard");
    assert!(!tm.capture(&pane).contains("Pane 2"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Live");
    tm.shows(&pane, "Updated threads 1");
    assert!(!orb.dir.join("launches").exists());
}
