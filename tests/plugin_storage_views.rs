//! An operator reviews a concrete scope for one named view. Neither Lua
//! globals nor the ordinary profile's commands receive that scope.
#[allow(dead_code)]
mod common;
#[path = "plugin_storage_views/conflicts.rs"]
mod conflicts;
#[path = "plugin_storage_views/lifecycle.rs"]
mod lifecycle;
#[path = "plugin_storage_views/offline.rs"]
mod offline;
#[path = "common/plug.rs"]
mod plug;
#[path = "plugin_storage_views/policies.rs"]
mod policies;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use tmux::Tmux;

const PLUGIN: &str = r#"
local db=orb.storage.workspace
local retained
orb.command("PublicState",function()
  local data,meta=db.get("card")
  assert(data==nil and meta.status=="unavailable" and not retained)
  local v,m=orb.storage.get("export")
  assert(v==nil and m.status=="missing")
  orb.ui.threads({title="Private state absent",filter=function()return true end})
end)
orb.view.define("board",function()
  local value,meta=db.get("card")
  local _,other=orb.storage.daemon.get("card")
  assert(other.status=="unavailable")
  retained=retained or value or "blank"
  local buf=orb.buf.get_or_create("cards",{editable=false})
  local result="none"
  orb.keymap.set("s",function()
    local outcome=db.set("card","MARKER_76",meta.revision)
    result=outcome.status
    value,meta=db.get("card")
    retained=value or retained
    assert(orb.storage.set("export",retained).status=="rejected")
    orb.log.info(retained)
    return "card"
  end,{buffer=buf,desc="Save"})
  return buf,{regions=function(c)
    c:region("card",1,1,c.width,1)
    c:text(1,1,"Card "..retained.." r"..meta.revision.." "..result)
  end}
end)
"#;

fn source_id(orb: &Orb, name: &str) -> String {
    let output = plug::shell(orb)
        .args(["plug", "storage-id", name])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn profile(orb: &Orb, dir: &Path, source: &str, name: &str, write: bool) {
    grant_profile(orb, dir, source, name, write, "workspace:Board", false)
}

fn grant_profile(
    orb: &Orb,
    dir: &Path,
    source: &str,
    name: &str,
    write: bool,
    scope: &str,
    share: bool,
) {
    let mut args = vec![
        "integration",
        "grant",
        name,
        "--scope",
        scope,
        "--preset",
        "custom",
        "--allow",
        "plugin-data.read",
        "--source",
        source,
        "--namespace",
        "cards",
    ];
    if write {
        args.extend(["--allow", "plugin-data.write"]);
    }
    if share {
        args.push("--share");
    }
    let grant = orb.run(&args);
    let config: Value = serde_json::from_slice(&fs::read(&orb.config).unwrap()).unwrap();
    let file = dir.join(format!("{name}.grant"));
    fs::write(&file, grant.to_string()).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let profile = json!({
        "host":"devbox",
        "id":grant["plugin_data"]["daemon_id"],
        "address":config["listen"],
        "grant_file":file.file_name().unwrap().to_str().unwrap(),
    });
    fs::write(dir.join(format!("{name}.json")), profile.to_string()).unwrap();
}

fn open(tm: &Tmux, pane: &str, name: &str) {
    tm.command(pane, &format!("Plug storage cards.lua board {name}.json"));
    tm.shows(pane, "Allow shared storage?");
    tm.shows(pane, "Board");
    tm.shows(pane, "cards.lua");
    assert!(!tm.capture(pane).contains("orbint_"));
    tm.keys(pane, &["y"]);
}

fn daemon() -> Orb {
    let mut orb = Orb::new();
    fs::write(orb.dir.join("workspaces.json"), r#"{"Board":[]}"#).unwrap();
    orb.start();
    orb
}

#[test]
fn same_alias_in_different_profiles_has_independent_checkout_identity() {
    let first = Orb::new();
    let second = Orb::new();
    for orb in [&first, &second] {
        fs::write(plug::config(&orb.dir).join("plugin/cards.lua"), PLUGIN).unwrap();
    }
    let id = source_id(&first, "cards.lua");
    assert!(id.starts_with("personal:"));
    assert_eq!(id, source_id(&first, "cards.lua"));
    assert_ne!(id, source_id(&second, "cards.lua"));
}

#[test]
fn switching_same_named_workspaces_and_revoking_access_clears_the_old_vm() {
    let first = daemon();
    let second = daemon();
    let dir = plug::config(&first.dir);
    fs::write(dir.join("plugin/cards.lua"), PLUGIN).unwrap();
    let id = source_id(&first, "cards.lua");
    profile(&first, &dir, &id, "writer", true);
    profile(&second, &dir, &id, "reader", false);
    let tm = plug::client(&first, &first.dir);
    let pane = tm.dashboard(&first, &[]);
    tm.shows(&pane, "[0] default");
    open(&tm, &pane, "writer");
    tm.shows(&pane, "Card blank r0 none");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "Card MARKER_76 r1 committed");
    open(&tm, &pane, "reader");
    tm.shows(&pane, "Card blank r0 none");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "Card blank r0 rejected");
    assert!(!tm.capture(&pane).contains("MARKER_76"));
    open(&tm, &pane, "writer");
    tm.shows(&pane, "Card MARKER_76 r1 none");
    first.run(&["integration", "read-only", "writer"]);
    tm.shows(&pane, "read-only");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "Card MARKER_76 r1 rejected");
    first.run(&["integration", "revoke", "writer"]);
    tm.shows(&pane, "Storage access ended");
    assert!(!tm.capture(&pane).contains("MARKER_76"));
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "PublicState");
    tm.shows(&pane, "Private state absent");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Messages");
    tm.shows(&pane, "Messages");
    assert!(!tm.capture(&pane).contains("MARKER_76"));
}

#[test]
fn revoked_hidden_tab_cannot_replay_its_closure_or_disrupt_a_different_pin() {
    let first = daemon();
    let second = daemon();
    let dir = plug::config(&first.dir);
    fs::write(dir.join("plugin/cards.lua"), PLUGIN).unwrap();
    let id = source_id(&first, "cards.lua");
    profile(&first, &dir, &id, "writer", true);
    profile(&second, &dir, &id, "second", true);
    let tm = plug::client(&first, &first.dir);
    let pane = tm.dashboard(&first, &[]);
    tm.shows(&pane, "[0] default");
    open(&tm, &pane, "writer");
    tm.shows(&pane, "Card blank r0 none");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "Card MARKER_76 r1 committed");
    tm.command(&pane, "Tab new review");
    tm.shows(&pane, "Tab 2 · review");
    open(&tm, &pane, "second");
    tm.shows(&pane, "Card blank r0 none");
    first.run(&["integration", "revoke", "writer"]);
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Storage access ended");
    assert!(!tm.capture(&pane).contains("MARKER_76"));
    tm.command(&pane, "Tab next");
    tm.shows(&pane, "Card blank r0 none");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "Card MARKER_76 r1 committed");
    tm.command(&pane, "Plug unstorage");
    tm.shows(&pane, "[0] default");
    assert!(!tm.capture(&pane).contains("MARKER_76"));
}

#[test]
fn accepting_read_only_locally_cannot_silently_upgrade_or_follow_replaced_profiles() {
    let orb = daemon();
    let dir = plug::config(&orb.dir);
    fs::write(dir.join("plugin/cards.lua"), PLUGIN).unwrap();
    let id = source_id(&orb, "cards.lua");
    profile(&orb, &dir, &id, "writer", true);
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug storage cards.lua board writer.json");
    tm.shows(&pane, "Allow shared storage?");
    tm.keys(&pane, &["r"]);
    tm.shows(&pane, "Card blank r0 none");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "Card blank r0 rejected");
    fs::copy(dir.join("writer.json"), dir.join("new.json")).unwrap();
    fs::rename(dir.join("new.json"), dir.join("writer.json")).unwrap();
    tm.shows(&pane, "Storage access ended");
    open(&tm, &pane, "writer");
    tm.shows(&pane, "Card blank r0 none");
}

fn example(orb: &Orb, args: &[&str]) -> (PathBuf, String, Tmux, String) {
    let config = plug::config(&orb.dir);
    fs::copy(
        "examples/shared.orbmux/plugin/cards.lua",
        config.join("plugin/cards.lua"),
    )
    .unwrap();
    let id = source_id(orb, "cards.lua");
    let tm = plug::client(orb, &orb.dir);
    let pane = tm.dashboard(orb, args);
    tm.shows(
        &pane,
        if args.is_empty() {
            "[0] default"
        } else {
            "Turn finished"
        },
    );
    (config, id, tm, pane)
}

#[test]
fn watching_another_board_preserves_the_local_filter_selection_thread_and_draft() {
    let owner = daemon();
    let peer = daemon();
    peer.run(&["say", "Open command session"]);
    peer.run(&[
        "park",
        "Other thread",
        "--name",
        "Alpha",
        "--session",
        "devbox/default",
    ]);
    let (a, id, first, board) = example(&owner, &[]);
    let (b, other, second, mirror) = example(&peer, &["--thread", "devbox/default"]);
    profile(&owner, &a, &id, "local", true);
    grant_profile(&owner, &b, &other, "peer", false, "workspace:Board", true);
    second.keys(&mirror, &["i", "private reply", "F5"]);
    second.shows(&mirror, "Local draft");
    open(&first, &board, "local");
    first.shows(&board, "[ ] Review changes · r0");

    // Let the first edit race the reader's initial subscription.
    open(&second, &mirror, "peer");
    first.keys(&board, &["x"]);
    first.shows(&board, "[x] Review changes · r1");
    second.shows(&mirror, "[x] Review changes · r1");
    second.keys(&mirror, &["j"]);
    second.shows(&mirror, "> [ ] Run tests · r0");
    second.keys(&mirror, &["f"]);
    second.shows(&mirror, "Open only · 1/2");
    assert!(!second.capture(&mirror).contains("Review changes"));

    // A tombstone restores the row above the selected item. No reader input.
    first.keys(&board, &["d"]);
    first.shows(&board, "[ ] Review changes · r2");
    second.shows(&mirror, "[ ] Review changes · r2");
    let frame = second.capture(&mirror);
    assert!(frame.contains("> [ ] Run tests · r0"), "{frame}");
    assert!(frame.contains("Open only · 2/2"), "{frame}");
    assert!(!frame.contains("private reply"));
    first.keys(&board, &["x"]);
    second.shows(&mirror, "Open only · 1/2");
    assert!(second.capture(&mirror).contains("> [ ] Run tests · r0"));

    owner.run(&["integration", "revoke", "peer"]);
    second.shows(&mirror, "Storage access ended");
    assert!(!second.capture(&mirror).contains("Run tests"));
    second.keys(&mirror, &["q", "i", " kept"]);
    second.shows(&mirror, "› private reply kept");
    second.shows(&mirror, "Open command session");
    assert_eq!(peer.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn two_profiles_require_distinct_grants_for_one_shared_example_and_a_daemon_view() {
    let owner = daemon();
    let peer = daemon();
    let (a, id, first, board) = example(&owner, &[]);
    let (b, other, second, mirror) = example(&peer, &[]);
    assert_ne!(id, other);
    profile(&owner, &a, &id, "local", true);
    grant_profile(&owner, &b, &other, "peer", false, "workspace:Board", true);
    grant_profile(&owner, &a, &id, "calendar", true, "daemon", false);
    open(&first, &board, "local");
    first.shows(&board, "[ ] Review changes · r0");
    first.keys(&board, &["x"]);
    first.shows(&board, "[x] Review changes · r1");
    second.command(
        &mirror,
        &format!(
            "Plug storage cards.lua board {}",
            a.join("local.json").display()
        ),
    );
    second.shows(&mirror, "Storage source or destination changed");
    second.keys(&mirror, &["q"]);
    open(&second, &mirror, "peer");
    second.shows(&mirror, "[x] Review changes · r1");
    second.keys(&mirror, &["d"]);
    second.shows(&mirror, "Shared writes require");
    first.command(&board, "Plug storage cards.lua calendar calendar.json");
    first.shows(&board, "daemon-wide");
    first.keys(&board, &["y"]);
    first.shows(&board, "[ ] Show weekends · r0");
    first.keys(&board, &["x"]);
    first.shows(&board, "[x] Show weekends · r1");
    owner.run(&["integration", "revoke", "peer"]);
    second.shows(&mirror, "Storage access ended");
    second.keys(&mirror, &["q"]);
    grant_profile(&owner, &b, &other, "weekends", false, "daemon", true);
    second.command(&mirror, "Plug storage cards.lua calendar weekends.json");
    second.shows(&mirror, "daemon-wide");
    second.keys(&mirror, &["y"]);
    second.shows(&mirror, "[x] Show weekends · r1");
    first.keys(&board, &["d"]);
    first.shows(&board, "[ ] Show weekends · r2");
    second.shows(&mirror, "[ ] Show weekends · r2");
    open(&first, &board, "local");
    first.shows(&board, "[x] Review changes · r1");
}

#[test]
fn operator_must_review_again_after_approval_removal_or_reusing_a_local_name() {
    let orb = daemon();
    let config = plug::config(&orb.dir);
    for name in ["one", "two"] {
        fs::create_dir_all(config.join(name).join("plugin")).unwrap();
        fs::write(config.join(name).join("plugin/cards.lua"), PLUGIN).unwrap();
    }
    let use_plugin = |name: &str| {
        fs::write(
            config.join("init.lua"),
            format!(r#"require("plug").setup({{{{dir="{name}", name="cards"}}}})"#),
        )
        .unwrap()
    };
    use_plugin("one");
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    let approve = || {
        tm.command(&pane, "Plug install");
        tm.shows(&pane, "Confirm");
        tm.keys(&pane, &["y"]);
        tm.shows(&pane, "Reloaded");
    };
    approve();
    let id = source_id(&orb, "cards");
    profile(&orb, &config, &id, "writer", true);
    tm.command(&pane, "Plug storage cards board writer.json");
    tm.shows(&pane, "Allow shared storage?");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Card blank r0 none");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "Card MARKER_76 r1 committed");
    fs::write(orb.dir.join("state/orbmux/plug/approvals.json"), "[]").unwrap();
    tm.shows(&pane, "Storage access ended");
    assert!(!tm.capture(&pane).contains("MARKER_76"));
    tm.keys(&pane, &["q"]);
    use_plugin("two");
    approve();
    assert_ne!(id, source_id(&orb, "cards"));
    tm.command(&pane, "Plug storage cards board writer.json");
    tm.shows(&pane, "Storage source or destination changed");
    assert!(!tm.capture(&pane).contains("MARKER_76"));
}

#[test]
fn offline_help_and_lua_types_explain_both_isolated_handles() {
    let orb = daemon();
    let output = plug::shell(&orb)
        .args(["plug", "types", "orb"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let definitions = String::from_utf8(output.stdout).unwrap();
    for scope in ["workspace", "daemon"] {
        for method in ["get", "set", "delete", "watch"] {
            let prefix = format!("function orb.storage.{scope}.{method}(");
            assert!(definitions.contains(&prefix), "{prefix}");
        }
    }
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    for topic in [
        "orb.storage.workspace",
        "orb.storage.daemon",
        "Plug storage",
    ] {
        tm.command(&pane, &format!("help {topic}"));
        tm.shows(&pane, "examples/shared.orbmux/plugin/cards.lua");
        tm.shows(&pane, "storage-id");
        tm.keys(&pane, &["Escape"]);
    }
}

#[test]
fn live_debugging_and_named_reload_never_reach_the_shared_instance() {
    let orb = daemon();
    let dir = plug::config(&orb.dir);
    fs::create_dir_all(dir.join("board/plugin")).unwrap();
    let expose = r#"
orb.dev.expose({ recall = function() return retained or "EMPTY_ORDINARY_VM" end })
orb.lifecycle({
  on_save = function() return { version=1, saved=retained } end,
  on_restore = function(data) retained=data.saved end,
})
"#;
    fs::write(
        dir.join("board/plugin/local.lua"),
        format!("{PLUGIN}\n{expose}"),
    )
    .unwrap();
    fs::write(
        dir.join("init.lua"),
        r#"require("plug").setup({{dir="board", name="cards", dev=true}})"#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug install");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    let id = source_id(&orb, "cards");
    profile(&orb, &dir, &id, "writer", true);
    tm.command(&pane, "Plug storage cards board writer.json");
    tm.shows(&pane, "Allow shared storage?");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Card blank r0 none");
    tm.keys(&pane, &["s"]);
    tm.shows(&pane, "Card MARKER_76 r1 committed");
    tm.command(&pane, "Tab new tools");
    tm.shows(&pane, "Tab 2 · tools");
    tm.command(&pane, "Lua cards");
    tm.shows(&pane, "Lua live · cards");
    tm.command(&pane, "lua =recall()");
    tm.shows(&pane, "EMPTY_ORDINARY_VM");
    assert!(!tm.capture(&pane).contains("MARKER_76"));
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Plug reload cards");
    tm.shows(&pane, "Reloaded · cards");
    tm.command(&pane, "Tab prev");
    tm.shows(&pane, "Storage access ended");
    assert!(!tm.capture(&pane).contains("MARKER_76"));
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "PublicState");
    tm.shows(&pane, "Private state absent");
}
