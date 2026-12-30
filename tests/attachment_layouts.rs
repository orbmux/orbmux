//! Presentation policy runs before the first frame in an ordinary terminal.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;

const INIT: &str = r#"
local plug = require("plug")
plug.dashboard({plugin="home.lua",view="ordinary"})
plug.attach({script="attach.lua", layouts={
  inbox={focus="requests",columns={
    {name="projects", plugin="home.lua", view="project"},
    {name="requests", plugin="home.lua", view="waiting"},
  },keys={["<prefix>H"]="focus projects"}},
  broken={name="report",plugin="home.lua",view="missing"},
}})
"#;

fn setup(decision: &str) -> (Orb, tmux::Tmux) {
    let mut orb = Orb::new();
    orb.start();
    let config = plug::config(&orb.dir);
    fs::write(config.join("init.lua"), INIT).unwrap();
    fs::write(
        config.join("plugin/attach.lua"),
        format!(
            r#"
       orb.on("OrbAttached",function(e)
         assert(e.reason=="initial" and not e.can_resume and e.waiting==0)
         {decision}
       end)
    "#
        ),
    )
    .unwrap();
    fs::write(
        config.join("plugin/home.lua"),
        r#"
        for _, name in ipairs({"ordinary","project","waiting"}) do
            orb.ui.dashboard(name, function()
              return orb.buf.get_or_create(name, {editable=false,text="Mounted "..name})
            end)
        end
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    (orb, tm)
}

#[test]
fn first_attachment_can_choose_a_named_split_and_its_own_bindings() {
    let (orb, tm) = setup("return {layout='inbox'}");
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Mounted waiting");
    tm.shows(&pane, "Mounted project");
    tm.shows(&pane, "▶ Pane 2 · requests");
    assert!(!tm.capture(&pane).contains("Mounted ordinary"));
    tm.keys(&pane, &["C-a", "H"]);
    tm.shows(&pane, "▶ Pane 1 · projects");
    tm.command(&pane, "Tab resume");
    tm.shows(&pane, "No suspended tab");
    tm.command(&pane, "Tab new work");
    tm.shows(&pane, "Mounted ordinary");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "▶ Pane 1 · projects");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.shows(&pane, "Mounted waiting");
}

#[test]
fn invalid_choices_and_failed_factories_leave_the_configured_home_usable() {
    for decision in [
        "return {layout='missing'}",
        "return {layout='broken'}",
        "error('sensitive value')",
        "while true do end",
    ] {
        let (orb, tm) = setup(decision);
        let pane = tm.dashboard(&orb, &[]);
        tm.shows(&pane, "Mounted ordinary");
        tm.shows(&pane, "OrbAttached");
        assert!(!tm.capture(&pane).contains("sensitive value"));
        tm.command(&pane, "Tab new another");
        tm.shows(&pane, "Tab 2 · another");
        tm.shows(&pane, "Mounted ordinary");
    }
}

#[test]
fn fallback_uses_only_a_still_valid_saved_session() {
    let (orb, tm) = setup("return {layout='missing'}");
    orb.run(&["create-session", "devbox/review", "Review"]);
    orb.run(&[
        "park",
        "Later",
        "--session",
        "devbox/review",
        "--name",
        "Selected task",
    ]);
    orb.run(&["rename-thread", "Outside review"]);
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        "require('plug').attach({script='attach.lua'})",
    )
    .unwrap();
    let saved = orb.dir.join("last-session.json");
    fs::write(&saved, r#""devbox/review""#).unwrap();
    let selected = tm.dashboard(&orb, &[]);
    tm.shows(&selected, "Active sessions");
    tm.shows(&selected, "OrbAttached");
    assert!(!tm.capture(&selected).contains("Selected task"));
    tm.keys(&selected, &["Enter"]);
    tm.shows(&selected, "Selected task");
    assert!(!tm.capture(&selected).contains("Outside review"));
    fs::write(&saved, r#""devbox/removed""#).unwrap();
    let stale = tm.dashboard(&orb, &[]);
    tm.shows(&stale, "Active sessions");
    tm.keys(&stale, &["Enter"]);
    tm.shows(&stale, "Outside review");
    assert!(!tm.capture(&stale).contains("Selected task"));
}

#[test]
fn reload_cannot_orphan_a_prompt_in_a_named_attachment_layout() {
    let (orb, tm) = setup("return {layout='inbox'}");
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("plugin/threads.lua"),
        r#"
        orb.ui.dashboard("waiting",function()
            local buf = orb.buf.get_or_create("inbox", {editable=false})
            return buf, {threads=true, regions=function(c, rows)
                if rows[1] then
                    c:thread(1,1,1,c.width,1)
                    c:text(1,1,"Inbox ready")
                end
            end}
        end)
    "#,
    )
    .unwrap();
    let init = INIT.replace(
        r#"plugin="home.lua", view="waiting""#,
        r#"plugin="threads.lua", view="waiting""#,
    );
    fs::write(config.join("init.lua"), &init).unwrap();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Inbox ready");
    tm.command(&pane, "ThreadNew");
    tm.shows(&pane, "New thread / default");
    tm.keys(&pane, &["private prompt", "C-a", "Left"]);
    tm.shows(&pane, "▶ Pane 1 · projects");
    fs::write(config.join("init.lua"), init.replace("requests", "alerts")).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reload failed");
    tm.shows(&pane, "drafts open");
    tm.keys(&pane, &["C-a", "Right", "!"]);
    tm.shows(&pane, "private prompt!");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}
