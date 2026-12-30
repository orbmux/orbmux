//! Exercise the boundary between a configured dashboard and host decisions.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

fn dashboard(orb: &Orb) -> (Tmux, String) {
    let home = plug::config(&orb.dir);
    fs::write(
        home.join("init.lua"),
        r#"require("plug").dashboard({plugin="home.lua", view="home"})"#,
    )
    .unwrap();
    fs::write(
        home.join("plugin/home.lua"),
        r#"
        local function session()
          for _,s in ipairs(orb.dashboard.snapshot().sessions) do
            if s.session_id == "target" then return s end
          end
        end
        orb.command("Scope", function()
          for _,w in ipairs(orb.dashboard.snapshot().workspaces) do
            if w.name=="Studio" then orb.dashboard.request("workspace.select", w) end
          end
        end)
        orb.command("Browse", function() orb.dashboard.request("workspace.browse") end)
        orb.command("ComposeTarget", function()
          orb.dashboard.request("thread.create", session())
        end)
        orb.command("ArchiveTarget", function()
          orb.dashboard.request("session.archive", session())
        end)
        orb.command("DeleteTarget", function()
          orb.dashboard.request("session.delete", session())
        end)
        orb.ui.dashboard("home", function()
          local buf = orb.buf.get_or_create("home", {editable=false})
          orb.keymap.set("a", function()
            orb.dashboard.request("session.archive", session())
          end, {buffer=buf})
          return buf, {regions=function(c)
            local target = session()
            local scope = orb.dashboard.snapshot().workspace or "ALL"
            c:text(5,1,"Scope " .. scope)
            c:region("target", 1, 1, c.width, 1)
            c:text(1,1,"Explorer " .. (target and target.session_name or "missing"))
            for _,t in ipairs(orb.dashboard.snapshot().threads) do
              if t.session_id=="target" then
                assert(t.thread_name ~= "PRIVATE_TITLE_59")
                c:text(2,1,"Public " .. t.thread_name)
                c:title(t,3,1,7)
                c:title(t,4,1,30)
              end
            end
          end}
        end)
    "#,
    )
    .unwrap();
    let tm = plug::client(orb, &orb.dir);
    let pane = tm.dashboard(orb, &[]);
    tm.shows(&pane, "Explorer Target");
    (tm, pane)
}

#[tokio::test]
async fn operator_title_is_drawn_only_in_requested_cells_and_stale_review_cannot_archive() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/target", "Target"]);
    let cfg: serde_json::Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    reqwest::Client::builder().no_proxy().build().unwrap()
        .post(format!("http://{}/threads",cfg["listen"].as_str().unwrap()))
        .bearer_auth(cfg["control_token"].as_str().unwrap())
        .json(&serde_json::json!({"session":"devbox/target","name":"PRIVATE_TITLE_59","text":"PRIVATE_TITLE_59"}))
        .send().await.unwrap().error_for_status().unwrap();
    let (tm, pane) = dashboard(&orb);
    tm.shows(&pane, "PRIVATE_TITLE_59");
    let frame = tm.capture(&pane);
    assert_eq!(frame.matches("PRIVATE_TITLE_59").count(), 1, "{frame}");
    assert!(
        frame.lines().any(|line| line.trim() == "PRIVAT…"),
        "{frame}"
    );
    tm.keys(&pane, &["a"]);
    tm.shows(&pane, "Archive session");
    tm.shows(&pane, "devbox/target");
    orb.run(&["rename-session", "devbox/target", "Replaced"]);
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Explorer Replaced");
    assert!(!tm.capture(&pane).contains("n new thread"));
    tm.command(&pane, "ArchiveTarget");
    tm.shows(&pane, "Archive session");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Explorer Replaced");
}

#[test]
fn moving_a_session_out_of_scope_cancels_the_host_review() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/target", "Target"]);
    let (tm, pane) = dashboard(&orb);
    tm.command(&pane, "ArchiveTarget");
    tm.shows(&pane, "Archive session");
    fs::write(
        orb.dir.join("workspaces.json"),
        r#"{"Elsewhere":["devbox/target"]}"#,
    )
    .unwrap();
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Explorer Target");
    tm.shows(&pane, "Dashboard target changed");
}

#[test]
fn removing_a_workspace_drops_stale_data_but_keeps_host_navigation() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/target", "Target"]);
    let path = orb.dir.join("workspaces.json");
    fs::write(&path, r#"{"Studio":["devbox/target"]}"#).unwrap();
    let (tm, pane) = dashboard(&orb);
    tm.command(&pane, "Scope");
    tm.shows(&pane, "Switch workspace");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Scope Studio");
    fs::write(path, r#"{"Other":["devbox/target"]}"#).unwrap();
    tm.shows(&pane, "Explorer missing");
    assert!(!tm.capture(&pane).contains("Other"));
    tm.command(&pane, "Browse");
    tm.shows(&pane, "All sessions");
    tm.keys(&pane, &["Home", "Enter"]);
    tm.shows(&pane, "Scope ALL");
    tm.shows(&pane, "Explorer Target");
}

#[test]
fn moving_an_empty_session_while_composing_cannot_park_it_in_another_workspace() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/target", "Target"]);
    let (tm, pane) = dashboard(&orb);
    tm.command(&pane, "ComposeTarget");
    tm.shows(&pane, "New thread / Target");
    fs::write(
        orb.dir.join("workspaces.json"),
        r#"{"Elsewhere":["devbox/target"]}"#,
    )
    .unwrap();
    tm.keys(&pane, &["still private", "F5"]);
    tm.shows(&pane, "Dashboard target changed");
    tm.shows(&pane, "› still private");
    assert_eq!(orb.run(&["list"]).as_array().unwrap().len(), 1);
}

#[test]
fn chooser_cannot_switch_into_a_removed_destination() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/target", "Target"]);
    let path = orb.dir.join("workspaces.json");
    fs::write(&path, r#"{"Studio":[]}"#).unwrap();
    let (tm, pane) = dashboard(&orb);
    tm.command(&pane, "Browse");
    tm.shows(&pane, "Studio");
    fs::write(path, "{}").unwrap();
    tm.keys(&pane, &["Home", "Down", "Down", "Enter"]);
    tm.shows(&pane, "Workspace no longer exists");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Scope ALL");
    tm.shows(&pane, "Explorer Target");
}

#[test]
fn unfocused_dashboard_cannot_start_or_confirm_an_action() {
    let mut orb = Orb::new();
    orb.start();
    orb.run(&["create-session", "devbox/target", "Target"]);
    let (tm, pane) = dashboard(&orb);
    let focus_event = |event: &str| {
        tm.run(&["send-keys", "-t", &pane, "-l", event]);
    };
    focus_event("\x1b[O");
    tm.command(&pane, "ArchiveTarget");
    tm.keys(&pane, &["y"]);
    focus_event("\x1b[I");
    // Ordered input after focus returns also serves as a processing barrier.
    tm.command(&pane, "ArchiveTarget");
    tm.shows(&pane, "Archive session");
    focus_event("\x1b[O");
    tm.keys(&pane, &["y"]);
    focus_event("\x1b[I");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Explorer Target");
    assert!(
        orb.run(&["list-sessions"])
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["session_id"] == "target")
    );
}
