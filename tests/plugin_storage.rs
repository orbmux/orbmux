//! Exercise durable per-source preferences through independent terminal clients.
mod common;
#[allow(dead_code)]
#[path = "common/git.rs"]
mod git;
#[allow(dead_code)]
#[path = "common/native.rs"]
mod native;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::{fs, path::Path, process::Command};
use tmux::Tmux;

const CLIENT: &str = r#"
local function show(label)
  orb.ui.threads({title="Storage[" .. label .. "]", filter=function() return true end})
end
local function read(value, meta)
  assert(meta.fresh)
  return meta.status .. "/" .. meta.revision .. "/" .. tostring(value)
end
local function wrote(meta)
  assert(meta.fresh)
  show(meta.status .. "/" .. meta.revision)
end
orb.command("FetchTheme", function()
  show(read(orb.storage.get("theme")))
end)
orb.command("FalseTheme", function() wrote(orb.storage.set("theme", false)) end)
orb.command("NightTheme", function() wrote(orb.storage.set("theme", "night")) end)
orb.command("RemoveTheme", function() wrote(orb.storage.delete("theme")) end)
orb.command("ReplaceTwo", function() wrote(orb.storage.set("theme", "day", 2)) end)
"#;

fn checkout(dir: &Path, script: &str) {
    fs::create_dir_all(dir.join("plugin")).unwrap();
    fs::write(dir.join("plugin/client.lua"), script).unwrap();
}

fn declare(home: &Path, source: &str) {
    fs::write(
        plug::config(home).join("init.lua"),
        format!(r#"require("plug").setup({{ {{ {source}, name="prefs" }} }})"#),
    )
    .unwrap();
}

fn launch(tm: &Tmux, orb: &Orb) -> String {
    let pane = tm.dashboard(orb, &[]);
    tm.shows(&pane, "[0] default");
    pane
}

fn approve(tm: &Tmux, pane: &str, action: &str) {
    tm.command(pane, action);
    tm.shows(pane, "Confirm");
    tm.keys(pane, &["y"]);
    tm.shows(pane, "Reloaded");
}

fn setup(extra: &str) -> (Orb, Tmux, String) {
    let mut orb = Orb::new();
    orb.start();
    checkout(
        &plug::config(&orb.dir).join("one"),
        &format!("{CLIENT}{extra}"),
    );
    declare(&orb.dir, "dir='one'");
    let tm = plug::client(&orb, &orb.dir);
    let pane = launch(&tm, &orb);
    approve(&tm, &pane, "Plug install");
    (orb, tm, pane)
}

fn close(tm: &Tmux, pane: &str) {
    tm.keys(pane, &["q"]);
    tm.shows(pane, "Active sessions");
}

fn expect(tm: &Tmux, pane: &str, command: &str, expected: &str) {
    tm.command(pane, command);
    tm.shows(pane, &format!("Storage[{expected}]"));
    close(tm, pane);
}

// A command shows a snapshot. Reopen it until a worker notification arrives
// instead of depending on the storage polling interval or UI refresh timing.
fn observe(tm: &Tmux, pane: &str, command: &str, expected: &str) {
    let title = format!("Storage[{expected}]");
    native::until(
        || {
            tm.command(pane, command);
            tm.shows(pane, "Storage[");
            let frame = tm.capture(pane);
            close(tm, pane);
            frame
        },
        |frame| frame.contains(&title),
    );
}

#[test]
fn committed_false_and_deletion_survive_abrupt_exit_and_stale_clients() {
    let (orb, tm, first) = setup("");
    let second = launch(&tm, &orb);
    expect(&tm, &first, "FetchTheme", "missing/0/nil");
    tm.command(&first, "FalseTheme");
    tm.shows(&first, "Storage[committed/1]");
    tm.run(&["kill-pane", "-t", &first]);

    // Updating the worker's cache must never silently advance this VM's
    // observed revision. This client has not read the key yet.
    expect(&tm, &second, "NightTheme", "conflict/1");
    expect(&tm, &second, "RemoveTheme", "conflict/1");
    observe(&tm, &second, "FetchTheme", "present/1/false");
    let restarted = launch(&tm, &orb);
    expect(&tm, &restarted, "FetchTheme", "present/1/false");
    expect(&tm, &restarted, "NightTheme", "committed/2");
    expect(&tm, &second, "RemoveTheme", "conflict/2");
    observe(&tm, &second, "FetchTheme", "present/2/night");
    tm.command(&second, "RemoveTheme");
    tm.shows(&second, "Storage[committed/3]");
    tm.run(&["kill-pane", "-t", &second]);
    tm.run(&["kill-pane", "-t", &restarted]);

    let fresh = launch(&tm, &orb);
    expect(&tm, &fresh, "NightTheme", "conflict/3");
    expect(&tm, &fresh, "FetchTheme", "deleted/3/nil");
    expect(&tm, &fresh, "ReplaceTwo", "conflict/3");
    expect(&tm, &fresh, "NightTheme", "committed/4");
    expect(&tm, &fresh, "FetchTheme", "present/4/night");
}

#[test]
fn rejected_writes_preserve_saved_bytes_and_corruption_never_looks_missing() {
    let (orb, tm, pane) = setup(
        r#"
local function failure(meta)
  assert(not meta.fresh and type(meta.error) == "string" and #meta.error > 0)
  return meta.status
end
orb.command("TooLarge", function()
  show(failure(orb.storage.set("theme", string.rep("x", 16385))))
end)
orb.command("Damaged", function()
  local value, meta = orb.storage.get("theme")
  assert(value == nil)
  show(failure(meta) .. "/" .. failure(orb.storage.delete("theme")))
end)
"#,
    );
    expect(&tm, &pane, "FalseTheme", "committed/1");
    let file = fs::read_dir(orb.dir.join("data/orbmux/plugin-data"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join("records.json"))
        .find(|path| path.is_file())
        .unwrap();
    let saved = fs::read(&file).unwrap();
    expect(&tm, &pane, "TooLarge", "rejected");
    assert_eq!(fs::read(&file).unwrap(), saved);

    let truncated = &saved[..saved.len() / 2];
    fs::write(&file, truncated).unwrap();
    expect(&tm, &pane, "Damaged", "unavailable/rejected");
    assert_eq!(fs::read(&file).unwrap(), truncated);
    fs::write(&file, &saved).unwrap();
    expect(&tm, &pane, "FetchTheme", "present/1/false");
}

#[test]
fn racing_update_and_delete_publish_just_one_successor() {
    let (orb, tm, writer) = setup("");
    expect(&tm, &writer, "FalseTheme", "committed/1");
    let eraser = launch(&tm, &orb);
    for pane in [&writer, &eraser] {
        expect(&tm, pane, "FetchTheme", "present/1/false");
    }

    // Both clients have observed version 1. Dispatch the two commands in a
    // single tmux invocation without waiting for either operation to finish.
    tm.run(&[
        "send-keys",
        "-t",
        &writer,
        ":NightTheme",
        "Enter",
        ";",
        "send-keys",
        "-t",
        &eraser,
        ":RemoveTheme",
        "Enter",
    ]);
    tm.shows(&writer, "Storage[");
    tm.shows(&eraser, "Storage[");
    let update = tm.capture(&writer);
    let delete = tm.capture(&eraser);
    let expected = match (
        update.contains("Storage[committed/2]"),
        delete.contains("Storage[committed/2]"),
    ) {
        (true, false) if delete.contains("Storage[conflict/2]") => "present/2/night",
        (false, true) if update.contains("Storage[conflict/2]") => "deleted/2/nil",
        _ => panic!("update {update}\ndelete {delete}"),
    };
    expect(&tm, &launch(&tm, &orb), "FetchTheme", expected);
}

const WATCH: &str = r#"
local trace, witness = "", -1
local ready = false
local stop = assert(orb.storage.watch("theme", function(value, meta)
  assert(ready)
  assert(orb.storage.set("during-watch", true).status == "rejected")
  trace = trace .. read(value, meta) .. ";"
end))
-- A second subscription proves another revision was actually delivered after
-- cancelling the first. Keep a log marker for callbacks from superseded VMs.
assert(orb.storage.watch("theme", function(_, meta)
  witness = meta.revision
  orb.log.info("original-watch-" .. witness)
end))
ready = true
orb.command("ObservedTheme", function() show(trace .. witness) end)
orb.command("StopTheme", function()
  stop()
  stop()
  show("cancelled")
end)
"#;

#[test]
fn watchers_receive_an_initial_snapshot_and_ordered_revisions_until_cancel_or_reload() {
    let (orb, tm, writer) = setup(WATCH);
    let reader = launch(&tm, &orb);
    let observed = |text| observe(&tm, &reader, "ObservedTheme", text);
    observed("missing/0/nil;0");
    expect(&tm, &writer, "FalseTheme", "committed/1");
    observed("missing/0/nil;present/1/false;1");
    expect(&tm, &writer, "NightTheme", "committed/2");
    observed("missing/0/nil;present/1/false;present/2/night;2");
    expect(&tm, &reader, "StopTheme", "cancelled");
    expect(&tm, &writer, "RemoveTheme", "committed/3");
    observed("missing/0/nil;present/1/false;present/2/night;3");

    let new = WATCH.replace("original-watch-", "replacement-watch-");
    checkout(
        &plug::config(&orb.dir).join("one"),
        &format!("{CLIENT}{new}"),
    );
    tm.command(&reader, "Plug reload prefs");
    tm.shows(&reader, "Reloaded · prefs");
    observed("deleted/3/nil;3");
    expect(&tm, &writer, "NightTheme", "committed/4");
    observed("deleted/3/nil;present/4/night;4");
    tm.command(&reader, "Messages");
    tm.shows(&reader, "replacement-watch-4");
    let messages = tm.capture(&reader);
    assert!(
        messages.contains("original-watch-3") && !messages.contains("original-watch-4"),
        "{messages}"
    );
    assert_eq!(messages.matches("replacement-watch-4").count(), 1);
    // This VM has only seen version 4 through watch delivery.
    close(&tm, &reader);
    expect(&tm, &reader, "RemoveTheme", "committed/5");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn closing_a_view_retires_its_watch_but_keeps_the_plugin_subscription() {
    let (orb, tm, writer) = setup(
        r#"
local mounted, active = -1, -1
assert(orb.storage.watch("theme", function(_, meta) active = meta.revision end))
orb.view.define("monitor", function()
  assert(orb.storage.watch("theme", function(_, meta)
    mounted = meta.revision
    orb.log.info("mounted-watch-" .. mounted)
  end))
  return orb.buf.get_or_create("monitor", {editable=false, text="Watching this view"})
end)
orb.command("MountWatch", function() orb.view.show("monitor") end)
orb.command("WatchOwners", function() show(mounted .. "/" .. active) end)
"#,
    );
    expect(&tm, &writer, "FalseTheme", "committed/1");
    let reader = launch(&tm, &orb);
    tm.command(&reader, "MountWatch");
    tm.shows(&reader, "Watching this view");
    // Check an actual delivery while the view is alive, without assuming
    // a particular redraw or polling interval.
    native::until(
        || {
            tm.command(&reader, "Messages");
            tm.shows(&reader, "Messages ·");
            let frame = tm.capture(&reader);
            tm.keys(&reader, &["q"]);
            tm.shows(&reader, "Watching this view");
            frame
        },
        |frame| frame.contains("mounted-watch-1"),
    );
    close(&tm, &reader);
    expect(&tm, &writer, "NightTheme", "committed/2");
    observe(&tm, &reader, "WatchOwners", "1/2");
}

#[test]
fn a_reused_alias_and_a_separate_profile_cannot_inherit_the_first_checkout() {
    let (orb, tm, pane) = setup("");
    let config = plug::config(&orb.dir);
    expect(&tm, &pane, "NightTheme", "committed/1");

    checkout(&config.join("two"), CLIENT);
    declare(&orb.dir, "dir='two'");
    approve(&tm, &pane, "Plug install");
    expect(&tm, &pane, "FetchTheme", "missing/0/nil");
    expect(&tm, &pane, "FalseTheme", "committed/1");

    // A different spelling of the approved canonical path retains the data.
    std::os::unix::fs::symlink(config.join("one"), config.join("link")).unwrap();
    declare(&orb.dir, "dir='link'");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    expect(&tm, &pane, "FetchTheme", "present/1/night");

    // Sharing XDG_DATA_HOME alone must not grant access to another profile.
    let other = orb.dir.join("other");
    std::os::unix::fs::symlink(config.join("one"), plug::config(&other).join("one")).unwrap();
    declare(&other, "dir='one'");
    for (name, dir) in [("XDG_CONFIG_HOME", "config"), ("XDG_STATE_HOME", "state")] {
        tm.run(&[
            "set-environment",
            "-g",
            name,
            other.join(dir).to_str().unwrap(),
        ]);
    }
    let fresh = launch(&tm, &orb);
    approve(&tm, &fresh, "Plug install");
    expect(&tm, &fresh, "FetchTheme", "missing/0/nil");
}

#[test]
fn a_reviewed_git_upgrade_retains_preferences_but_another_repository_starts_empty() {
    let repo = git::Repo::new();
    repo.commit("plugin/client.lua", CLIENT);
    let mut orb = Orb::new();
    orb.start();
    declare(&orb.dir, "'alice/prefs'");
    let tm = plug::client(&orb, &orb.dir);
    let mut command = Command::new("git");
    repo.env(&mut command);
    for (name, value) in command.get_envs() {
        tm.run(&[
            "set-environment",
            "-g",
            name.to_str().unwrap(),
            value.unwrap().to_str().unwrap(),
        ]);
    }
    let pane = launch(&tm, &orb);
    approve(&tm, &pane, "Plug install");
    expect(&tm, &pane, "NightTheme", "committed/1");
    let next = repo.commit(
        "plugin/client.lua",
        &CLIENT.replace("FetchTheme", "ReadUpgrade"),
    );
    tm.command(&pane, "Plug update");
    tm.shows(&pane, "Confirm");
    tm.shows(&pane, &next);
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    expect(&tm, &pane, "ReadUpgrade", "present/1/night");

    // The local upload-pack fixture serves identical bytes and SHA to both URLs.
    declare(&orb.dir, "'bob/prefs'");
    approve(&tm, &pane, "Plug install");
    expect(&tm, &pane, "ReadUpgrade", "missing/0/nil");
}
