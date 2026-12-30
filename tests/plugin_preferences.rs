//! The published example runs in a real profile and a disposable playground.
#[allow(dead_code)]
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

#[test]
fn installed_types_and_author_guide_cover_each_storage_operation() {
    let orb = Orb::new();
    let output = plug::shell(&orb)
        .args(["plug", "types", "orb"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let definitions = String::from_utf8(output.stdout).unwrap();
    let guide = include_str!("../docs/plugins.md");
    for operation in ["get", "set", "delete", "watch"] {
        let name = format!("orb.storage.{operation}");
        assert!(definitions.contains(&format!("function {name}(")), "{name}");
        assert!(guide.contains(&name), "{name}");
    }
}

fn launch(tm: &Tmux, orb: &Orb) -> String {
    let pane = tm.dashboard(orb, &[]);
    tm.shows(&pane, "[0] default");
    pane
}

fn install(orb: &mut Orb) -> (Tmux, String) {
    let config = plug::config(&orb.dir);
    let checkout = config.join("preferences.orbmux");
    fs::create_dir_all(checkout.join("plugin")).unwrap();
    fs::copy(
        "examples/preferences.orbmux/plugin/preferences.lua",
        checkout.join("plugin/preferences.lua"),
    )
    .unwrap();
    fs::write(
        config.join("init.lua"),
        r#"require("plug").setup({{dir="preferences.orbmux", name="preferences"}})"#,
    )
    .unwrap();
    orb.start();
    let tm = plug::client(orb, &orb.dir);
    let first = launch(&tm, orb);
    tm.command(&first, "Plug install");
    tm.shows(&first, "Confirm");
    tm.keys(&first, &["y"]);
    tm.shows(&first, "Reloaded");
    (tm, first)
}

#[test]
fn preferences_survive_two_restarts_and_stay_out_of_the_playground() {
    let mut orb = Orb::new();
    let (tm, first) = install(&mut orb);
    tm.command(&first, "help orb.storage.watch");
    tm.shows(&first, "preferences.orbmux/plugin/preferences.lua");
    tm.keys(&first, &["e"]);
    tm.shows(&first, "orb.storage.watch(");
    tm.keys(&first, &["Escape"]);
    tm.command(&first, "Preferences");
    tm.shows(&first, "Details on · missing · r0");
    tm.keys(&first, &["t"]);
    tm.shows(&first, "Details off · present · r1");
    tm.run(&["kill-pane", "-t", &first]);

    let second = launch(&tm, &orb);
    tm.command(&second, "Preferences");
    tm.shows(&second, "Details off · present · r1");
    // Same physical source and profile. Only the playground sees this change.
    let checkout = plug::config(&orb.dir).join("preferences.orbmux");
    let play = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        env!("CARGO_BIN_EXE_orbmux"),
        "plug",
        "playground",
        checkout.to_str().unwrap(),
        "--command",
        "Preferences",
    ]);
    tm.shows(&play, "Details on · missing · r0");
    tm.keys(&play, &["t"]);
    tm.shows(&play, "Details off · present · r1");
    tm.keys(&play, &["t"]);
    tm.shows(&play, "Details on · present · r2");
    tm.keys(&play, &["C-r"]);
    tm.shows(&play, "Details on · missing · r0");
    tm.keys(&play, &["C-c"]);
    tm.keys(&second, &["d"]);
    tm.shows(&second, "Details on · deleted · r2");
    tm.run(&["kill-pane", "-t", &second]);

    let third = launch(&tm, &orb);
    tm.command(&third, "Preferences");
    tm.shows(&third, "Details on · deleted · r2");
    tm.keys(&third, &["t"]);
    tm.shows(&third, "Details off · present · r3");
}

#[test]
fn preferences_follow_another_client_and_protect_a_stopped_view_from_stale_edits() {
    let mut orb = Orb::new();
    let (tm, first) = install(&mut orb);
    tm.command(&first, "Preferences");
    tm.shows(&first, "Details on · missing · r0");
    tm.shows(&first, "s stop watching");
    tm.keys(&first, &["t"]);
    tm.shows(&first, "Details off · present · r1");

    // The paused view still displays revision 1 while its peer advances.
    tm.keys(&first, &["s"]);
    tm.shows(&first, "Watch stopped");
    let peer = launch(&tm, &orb);
    tm.command(&peer, "Preferences");
    tm.shows(&peer, "Details off · present · r1");
    tm.keys(&peer, &["d"]);
    tm.shows(&peer, "Details on · deleted · r2");
    tm.keys(&first, &["t"]);
    tm.shows(&first, "Changed elsewhere");
    tm.shows(&first, "Details on · deleted · r2");
    tm.keys(&peer, &["t"]);
    tm.shows(&peer, "Details off · present · r3");
    tm.keys(&first, &["r"]);
    tm.shows(&first, "Details off · present · r3");

    tm.keys(&first, &["q"]);
    tm.shows(&first, "[0] default");
    tm.command(&first, "Preferences");
    tm.shows(&first, "s stop watching");
    tm.keys(&peer, &["d"]);
    tm.shows(&peer, "Details on · deleted · r4");
    tm.shows(&first, "Details on · deleted · r4");
    tm.keys(&peer, &["t"]);
    tm.shows(&peer, "Details off · present · r5");
    tm.shows(&first, "Details off · present · r5");
}

#[test]
fn fixture_watchers_see_fresh_in_memory_changes_on_each_run() {
    let orb = Orb::new();
    let script = orb.dir.join("watch.lua");
    let fixture = orb.dir.join("pane.json");
    fs::write(&fixture, "{}").unwrap();
    fs::write(
        &script,
        r#"
local current
local db=orb.storage
assert(db.watch("details", function(_, meta) current=meta.status end))
orb.view.define("example",function()
  local buf=orb.buf.get_or_create("test",{editable=false})
  return buf,{regions=function(canvas)
    canvas:region("test",1,1,canvas.width,1)
    canvas:text(1,1,"watch-" .. current)
  end}
end)
orb.command("Test",function()
  assert(current=="missing" and db.set("details",false).status=="committed")
  orb.view.show("example")
end)
"#,
    )
    .unwrap();
    for _ in 0..2 {
        let result = plug::shell(&orb)
            .args(["plug", "test"])
            .arg(&script)
            .arg("--fixture")
            .arg(&fixture)
            .args(["--command", "Test"])
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let report = String::from_utf8(result.stdout).unwrap();
        assert!(report.contains("watch-present"), "{report}");
    }
    assert!(!orb.dir.join("data/orbmux/plugin-data").exists());
}
