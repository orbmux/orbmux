use super::*;

#[test]
fn refresh_requires_a_combined_review_for_membership_and_respects_consent() {
    let orb = Orb::new();
    let (sources, tm, first) = installed(&orb);
    let lib = sources.bob.commit("plugin/lib.lua", "-- helper");
    let new = sources
        .alice
        .commit("init.lua", "require('plug').setup({'bob/base'}) -- revised");
    let before = (lock(&orb), fs::read(approvals(&orb)).unwrap());
    let preview = sources.run(&orb, "check", false);
    assert!(
        preview.contains("Fetch")
            && preview.contains("bob/base")
            && preview.contains("Removed kanban"),
        "{preview}"
    );
    assert!(!sources.trace().contains(&"bob/base".to_owned()));
    let pane = tm.cli("check");
    tm.fetch(&pane, "bob/base");
    tm.shows(&pane, "exit=0");
    let report = tm.capture(&pane);
    for marker in [
        &first[..],
        &new,
        &lib,
        "Added base",
        "Removed kanban",
        "sync",
    ] {
        assert!(report.contains(marker), "{report}");
    }
    let report = sources.run(&orb, "update", false);
    assert!(
        report.contains("sync") && report.contains("Removed kanban"),
        "{report}"
    );
    for answer in ["n", "y"] {
        let pane = tm.cli("sync");
        tm.fetch(&pane, "bob/base");
        tm.shows(&pane, CONFIRM);
        tm.shows(&pane, "Removed kanban");
        tm.shows(&pane, &lib);
        tm.keys(&pane, &["d", "Enter"]);
        tm.shows(&pane, "-require('plug').setup({'team/kanban'})");
        tm.shows(&pane, "revised");
        assert_eq!(before, (lock(&orb), fs::read(approvals(&orb)).unwrap()));
        tm.finish(&pane, answer, answer == "y");
    }
    let after = lock(&orb);
    assert_eq!(after["plugins"], json!({"base":entry("bob/base",&lib)}));
    assert_eq!(
        after["distributions"]["https://github.com/alice/setup.git"]["commit"],
        new
    );
}

#[test]
fn review_rejects_stale_profile_lock_and_approvals() {
    let orb = Orb::new();
    let (sources, tm, _) = installed(&orb);
    let root = orb.dir.join("config/orbmux");
    let init = root.join("init.lua");
    let lockfile = root.join("plug-lock.json");
    let new = sources
        .alice
        .commit("init.lua", &format!("{PLAIN} -- revision"));
    for (path, replacement) in [
        (&init, "-- stale"),
        (&lockfile, r#"{"version":1,"plugins":{}}"#),
        (&approvals(&orb), "[]"),
    ] {
        let prior = fs::read(path).unwrap();
        let pane = tm.cli("update");
        tm.shows(&pane, CONFIRM);
        tm.shows(&pane, &new);
        fs::write(path, replacement).unwrap();
        let msg = tm.finish(&pane, "y", false);
        assert!(msg.contains("stale plan"), "{msg}");
        assert_eq!(fs::read_to_string(path).unwrap(), replacement);
        fs::write(path, prior).unwrap();
    }
    let pane = tm.cli("update");
    tm.shows(&pane, CONFIRM);
    tm.finish(&pane, "y", true);
    assert_eq!(
        lock(&orb)["distributions"]["https://github.com/alice/setup.git"]["commit"],
        new
    );
    let report = sources.run(&orb, "update", true);
    assert!(!report.contains("confirmation"), "{report}");
}

#[test]
fn keyboard_sync_keeps_personal_overrides_and_shared_dependencies() {
    let mut orb = Orb::new();
    let sources = Sources::new();
    sources.bob.commit("plugin/lib.lua", "-- library");
    sources.kanban.commit(
        "lua/kanban.lua",
        "return {setup=function(opts) assert(opts.title=='PERSONAL_VALUE') end}",
    );
    let setup = |body: &str| {
        format!(r#"require('plug').setup({{{{"team/kanban",opts={{title="{body}"}}}}}})"#)
    };
    sources.alice.commit("init.lua", "require('plug').setup({{'team/kanban',opts={title='OLD_VALUE'}}, {'bob/base',name='old'}, 'bob/base'})");
    let root = plug::config(&orb.dir);
    let local = "require('plug').setup({{distribution='alice/setup'},{'team/kanban',opts={title='PERSONAL_VALUE'},dependencies={'bob/base'}}})";
    fs::write(root.join("init.lua"), local).unwrap();
    orb.start();
    let tm = sources.client(&orb);
    let install = tm.cli("install");
    tm.shows(&install, CONFIRM);
    tm.finish(&install, "y", true);
    let initial = lock(&orb);
    let id = sources.alice.commit(
        "init.lua",
        &format!("{} -- NEW_CODE\x1b[2J", setup("NEW_VALUE")),
    );
    let summary = sources.run(&orb, "check", true);
    for marker in [
        "Personal override kept",
        "opts.title",
        "Removed old",
        "Kept base",
        &id,
    ] {
        assert!(summary.contains(marker), "{summary}");
    }
    for secret in ["PERSONAL_VALUE", "NEW_VALUE", "OLD_VALUE", "\x1b"] {
        assert!(!summary.contains(secret), "{summary}");
    }
    let changes = sources.run(&orb, "check --diff", true);
    assert!(
        changes.contains("NEW_CODE") && !changes.contains('\x1b'),
        "{changes}"
    );
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "60"]);
    tm.command(&pane, "Plug update");
    tm.shows(&pane, "Membership changes");
    tm.keys(&pane, &["y", "q"]);
    tm.shows(&pane, "[0] default");
    assert_eq!(lock(&orb), initial);
    tm.command(&pane, "Plug sync");
    tm.shows(&pane, "Personal override kept");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    let selection = lock(&orb);
    assert!(selection["plugins"].get("old").is_none());
    assert_eq!(selection["plugins"]["base"], initial["plugins"]["base"]);
    assert_eq!(
        selection["distributions"]["https://github.com/alice/setup.git"]["commit"],
        id
    );
    assert_eq!(fs::read_to_string(root.join("init.lua")).unwrap(), local);
}
