use super::*;
use std::path::PathBuf;

const ALICE: &str = "https://github.com/alice/setup.git";

fn review(tm: &Tmux, action: &str, revisions: &[&str]) -> String {
    let pane = tm.cli(action);
    tm.shows(&pane, CONFIRM);
    for id in revisions {
        tm.shows(&pane, id);
    }
    pane
}

fn accept(tm: &Tmux, action: &str, revisions: &[&str]) {
    let pane = review(tm, action, revisions);
    tm.finish(&pane, "y", true);
}

fn proposal(s: &Sources, body: &str) -> (String, String) {
    let a = s.kanban.commit("plugin/kanban.lua", KANBAN);
    s.alice.commit("init.lua", body);
    let release = s.alice.commit(
        "plug-lock.json",
        &json!({
            "version":1,"plugins":{"kanban":entry("team/kanban",&a)}
        })
        .to_string(),
    );
    (a, release)
}

// These records belong to the machine. Only init.lua and plug-lock.json travel.
fn local_records(orb: &Orb, marker: &str) -> [PathBuf; 2] {
    let paths = [
        orb.dir.join("data/orbmux/plugin-data/private.json"),
        orb.dir.join("config/orbmux/workspace.grant"),
    ];
    for path in &paths {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, marker).unwrap();
    }
    paths
}

#[test]
fn fresh_restore_reviews_the_locked_graph_and_mode_then_runs_offline() {
    let s = Sources::new();
    let author = Orb::new();
    let library = s.bob.commit("lua/helper.lua", "return {ok=true}");
    let (a, release) = proposal(
        &s,
        r#"require('plug').setup({{'team/kanban',dependencies={'bob/base'}}})"#,
    );
    let author_root = plug::config(&author.dir);
    fs::write(
        author_root.join("init.lua"),
        r#"require('plug').setup({
        {distribution='alice/setup'}, 'bob/base', {'team/kanban',cmd='Kanban'}
    })"#,
    )
    .unwrap();
    let tm = s.client(&author);
    local_records(&author, "PRIVATE_AUTHOR");
    accept(&tm, "install", &[&a, &release, &library]);
    let b = s.kanban.commit(
        "plugin/kanban.lua",
        &format!(
            "assert(require('helper').ok)\n{}",
            KANBAN.replace("Reviewed board", "Restored board")
        ),
    );
    accept(&tm, "update kanban", &[&b]);
    let expected = json!({
        "version":3,
        "distributions":{(ALICE):entry("alice/setup",&release)},
        "plugins":{"base":entry("bob/base",&library),"kanban":entry("team/kanban",&b)},
        "independent":["kanban"]
    });
    assert_eq!(lock(&author), expected);

    let mut recipient = Orb::new();
    let root = plug::config(&recipient.dir);
    for path in ["init.lua", "plug-lock.json"] {
        fs::copy(author_root.join(path), root.join(path)).unwrap();
    }
    let private = local_records(&recipient, "PRIVATE_RECIPIENT");
    let tm = s.client(&recipient);
    let tips = [
        s.alice.commit("init.lua", "error('moved profile')"),
        s.bob.commit("lua/helper.lua", "error('moved library')"),
        s.kanban.commit("plugin/kanban.lua", "error('moved board')"),
    ];
    for answer in ["n", "y"] {
        let start = s.trace().len();
        let pane = review(&tm, "restore", &[&release, &library, &b]);
        let text = tm.capture(&pane);
        assert!(
            tips.iter().all(|tip| !text.contains(tip)) && !text.contains("PRIVATE_"),
            "{text}"
        );
        assert_eq!(
            &s.trace()[start..],
            ["alice/setup", "bob/base", "team/kanban"]
        );
        assert!(!approvals(&recipient).exists());
        tm.finish(&pane, answer, answer == "y");
        assert_eq!(approvals(&recipient).exists(), answer == "y");
        assert_eq!(lock(&recipient), expected);
    }
    let ids: Vec<Value> =
        serde_json::from_slice(&fs::read(approvals(&recipient)).unwrap()).unwrap();
    assert_eq!(ids.len(), 3);
    assert!(!ids.iter().any(|id| id["Git"]["commit"] == a));
    let before = s.trace();
    fs::write(
        s.alice.ssh_command(),
        "#!/bin/sh\necho offline >> \"$(dirname \"$0\")/fetches\"\nexit 1\n",
    )
    .unwrap();
    s.run(&recipient, "restore", true);
    let report = s.run(&recipient, "explain kanban", true);
    assert!(
        report.contains("independent") && report.contains(&b),
        "{report}"
    );
    recipient.start();
    let pane = tm.dashboard(&recipient, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "Restored board");
    assert_eq!(before, s.trace());
    for path in private {
        assert_eq!(fs::read_to_string(path).unwrap(), "PRIVATE_RECIPIENT");
    }
    assert_eq!(
        fs::read(root.join("init.lua")).unwrap(),
        fs::read(author_root.join("init.lua")).unwrap()
    );
}

#[test]
fn restore_rejects_missing_objects_damaged_snapshots_and_mismatched_declarations() {
    let orb = Orb::new();
    let (s, _tm, release) = installed(&orb);
    let root = plug::config(&orb.dir);
    let init = root.join("init.lua");
    let file = root.join("plug-lock.json");
    let before = fs::read(&init).unwrap();
    let grants = fs::read(approvals(&orb)).unwrap();
    let selected = lock(&orb);
    let board = selected["plugins"]["kanban"]["commit"].as_str().unwrap();
    let tip = s.alice.commit("init.lua", "error('new configuration')");
    let mut absent = selected.clone();
    let missing = "a".repeat(40);
    absent["distributions"][ALICE]["commit"] = json!(missing);
    fs::write(&file, absent.to_string()).unwrap();
    let report = s.run(&orb, "restore", false);
    assert!(
        report.contains("alice/setup") && report.contains(&missing) && !report.contains(&tip),
        "{report}"
    );
    assert_eq!(lock(&orb), absent);
    fs::write(&file, selected.to_string()).unwrap();

    let requests = s.trace();
    for (id, path, name) in [
        (release.as_str(), "tree/init.lua", "alice/setup"),
        (board, "tree/plugin/kanban.lua", "kanban"),
    ] {
        let cached = snapshot(&orb, id).join(path);
        let saved = fs::read(&cached).unwrap();
        fs::write(&cached, "error('PRIVATE_TAMPERED')").unwrap();
        let report = s.run(&orb, "restore", false);
        assert!(
            report.contains(name)
                && report.contains("snapshot")
                && !report.contains("PRIVATE_TAMPERED"),
            "{report}"
        );
        assert_eq!(lock(&orb), selected);
        assert_eq!(fs::read(&init).unwrap(), before);
        fs::write(cached, saved).unwrap();
    }
    let mine = root.join("lua/plugins/board.lua");
    let conflict = "return {{'team/kanban',branch='other'}}";
    fs::write(&mine, conflict).unwrap();
    let report = s.run(&orb, "restore", false);
    assert!(report.contains("kanban"), "{report}");
    assert_eq!(fs::read_to_string(mine).unwrap(), conflict);
    assert_eq!(s.trace(), requests);
    assert_eq!(lock(&orb), selected);
    assert_eq!(fs::read(approvals(&orb)).unwrap(), grants);
}

#[test]
fn rollback_uses_previous_membership_and_mode_but_current_files_and_permissions() {
    let mut orb = Orb::new();
    let s = Sources::new();
    let (_, release) = proposal(&s, PLAIN);
    let tm = s.client(&orb);
    let install = tm.cli(SHORTCUT);
    tm.fetch(&install, "team/kanban");
    tm.shows(&install, CONFIRM);
    tm.finish(&install, "y", true);
    let board = s.kanban.commit(
        "plugin/kanban.lua",
        &KANBAN.replace("Reviewed board", "Recovered board"),
    );
    accept(&tm, "update kanban", &[&board]);
    let previous = lock(&orb);
    assert_eq!(previous["independent"], json!(["kanban"]));

    let helper = s.bob.commit("plugin/helper.lua", "-- replacement");
    let replacement = s
        .alice
        .commit("init.lua", "require('plug').setup({'bob/base'})");
    let sync = tm.cli("sync");
    tm.fetch(&sync, "bob/base");
    tm.shows(&sync, CONFIRM);
    tm.finish(&sync, "y", true);
    let current = lock(&orb);
    assert_eq!(current["distributions"][ALICE]["commit"], replacement);
    assert_eq!(
        current["plugins"],
        json!({"base":entry("bob/base",&helper)})
    );
    let backup = orb.dir.join("state/orbmux/plug/previous.json");
    let saved = fs::read(&backup).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&saved).unwrap(), previous);
    let private = local_records(&orb, "PRIVATE_ROLLBACK");
    let personal = orb.dir.join("config/orbmux/lua/plugins/choice.lua");
    let conflict = "return {{'team/kanban',branch='incompatible'}}";
    fs::write(&personal, conflict).unwrap();
    let error = s.run(&orb, "rollback", false);
    assert!(
        error.contains("choice.lua") && error.contains("kanban"),
        "{error}"
    );
    assert_eq!(fs::read_to_string(&personal).unwrap(), conflict);
    assert_eq!(lock(&orb), current);

    let compatible = "return {} -- my compatible edit";
    fs::write(&personal, compatible).unwrap();
    let approvals = approvals(&orb);
    let mut ids: Vec<Value> = serde_json::from_slice(&fs::read(&approvals).unwrap()).unwrap();
    let count = ids.len();
    ids.retain(|id| id["Git"]["commit"] != board);
    assert_eq!(ids.len() + 1, count);
    let revoked = serde_json::to_vec(&ids).unwrap();
    let requests = s.trace();
    for (path, bytes) in [
        (&backup, current.to_string().into_bytes()),
        (&personal, b"return {} -- edited during rollback".to_vec()),
        (&approvals, revoked.clone()),
    ] {
        let pane = review(&tm, "rollback", &[&board, &release]);
        fs::write(path, &bytes).unwrap();
        let report = tm.finish(&pane, "y", false);
        assert!(report.contains("stale"), "{report}");
        assert_eq!(fs::read(path).unwrap(), bytes);
        assert_eq!(lock(&orb), current);
        fs::write(&backup, &saved).unwrap();
        fs::write(&personal, compatible).unwrap();
    }
    // A previous lock conveys no approval. Refuse once, then inspect the
    // previously revoked code and explicitly approve that same revision.
    for answer in ["n", "y"] {
        let pane = review(&tm, "rollback", &[&board, &release]);
        tm.keys(&pane, &["d", "Enter"]);
        tm.shows(&pane, "Recovered board");
        assert_eq!(fs::read(&approvals).unwrap(), revoked);
        tm.finish(&pane, answer, answer == "y");
        if answer == "n" {
            assert_eq!(lock(&orb), current);
            assert_eq!(fs::read(&approvals).unwrap(), revoked);
        }
    }
    assert_eq!(s.trace(), requests);
    assert_eq!(lock(&orb), previous);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(backup).unwrap()).unwrap(),
        current
    );
    assert_eq!(fs::read_to_string(personal).unwrap(), compatible);
    for path in private {
        assert_eq!(fs::read_to_string(path).unwrap(), "PRIVATE_ROLLBACK");
    }
    orb.start();
    let client = tm.dashboard(&orb, &[]);
    tm.shows(&client, "[0] default");
    tm.command(&client, "Kanban");
    tm.shows(&client, "Recovered board");
}

#[test]
fn clean_waits_for_both_clients_and_preserves_previous_distribution() {
    let mut orb = Orb::new();
    let (s, tm, first) = installed(&orb);
    let old = snapshot(&orb, &first);
    let old_board = snapshot(
        &orb,
        lock(&orb)["plugins"]["kanban"]["commit"].as_str().unwrap(),
    );
    orb.start();
    let clients = [tm.dashboard(&orb, &[]), tm.dashboard(&orb, &[])];
    for pane in &clients {
        tm.shows(pane, "[0] default");
    }
    let mut retained = vec![];
    for label in ["second", "third"] {
        let release = s.alice.commit("init.lua", &format!("{PLAIN} -- {label}"));
        let board = s.kanban.commit(
            "plugin/kanban.lua",
            &KANBAN.replace("Reviewed board", label),
        );
        accept(&tm, "update", &[&release, &board]);
        retained.push(snapshot(&orb, &release));
        retained.push(snapshot(&orb, &board));
    }
    for pane in &clients {
        accept(&tm, "clean", &[]);
        assert!(old.is_dir() && old_board.is_dir());
        tm.command(pane, "Kanban");
        tm.shows(pane, "Reviewed board");
        tm.keys(pane, &["Escape"]);
        tm.shows(pane, "[0] default");
        tm.command(pane, "Plug reload");
        tm.shows(pane, "Reloaded");
    }
    accept(&tm, "clean", &[]);
    assert!(!old.exists() && !old_board.exists());
    assert!(retained.iter().all(|dir| dir.is_dir()));
}

#[test]
fn exact_restore_preserves_lock_spelling_and_refuses_unselected_distributions() {
    let source = Orb::new();
    let (s, _, _) = installed(&source);
    let next = Orb::new();
    let root = plug::config(&next.dir);
    let init = "require('plug').setup({{distribution='alice/setup'}, 'team/kanban'})";
    fs::write(root.join("init.lua"), init).unwrap();
    let mut portable = lock(&source);
    for group in ["plugins", "distributions"] {
        for entry in portable[group].as_object_mut().unwrap().values_mut() {
            entry["commit"] = json!(entry["commit"].as_str().unwrap().to_uppercase());
        }
    }
    let file = root.join("plug-lock.json");
    let bytes = portable.to_string();
    fs::write(&file, &bytes).unwrap();
    let tm = s.client(&next);
    accept(&tm, "restore", &["kanban"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), bytes);
    let requests = s.trace();
    s.run(&next, "restore", true);
    fs::write(root.join("init.lua"), PLAIN).unwrap();
    let mismatch = s.run(&next, "restore", false);
    assert!(
        mismatch.contains("distribution lock mismatch"),
        "{mismatch}"
    );
    assert_eq!(s.trace(), requests);
    assert_eq!(fs::read_to_string(file).unwrap(), bytes);
}

#[test]
fn named_rollback_restores_a_mode_but_never_mixes_distribution_snapshots() {
    let orb = Orb::new();
    let (s, tm, _) = installed(&orb);
    let first = lock(&orb);
    accept(&tm, "update kanban", &["independent"]);
    let second = lock(&orb);
    assert_eq!(second["plugins"], first["plugins"]);
    accept(&tm, "rollback kanban", &["follow"]);
    assert_eq!(lock(&orb), first);
    accept(&tm, "rollback", &["independent"]);
    assert_eq!(lock(&orb), second);
    let revision = s
        .alice
        .commit("init.lua", &format!("{PLAIN} -- new release"));
    accept(&tm, "update", &[&revision]);
    let current = lock(&orb);
    let msg = s.run(&orb, "rollback kanban", false);
    assert!(msg.contains("complete selection"), "{msg}");
    assert_eq!(lock(&orb), current);
}

#[test]
fn rollback_honors_a_new_personal_pin_and_discloses_inactive_entries() {
    let orb = Orb::new();
    let (s, tm, _) = installed(&orb);
    let initial = lock(&orb);
    let first = initial["plugins"]["kanban"]["commit"].as_str().unwrap();
    let b = s
        .kanban
        .commit("plugin/kanban.lua", &format!("{KANBAN} -- B"));
    accept(&tm, "update kanban", &[&b]);
    let current = lock(&orb);
    let mine = plug::config(&orb.dir).join("lua/plugins/mine.lua");
    fs::write(&mine, "return {{'team/kanban',pin=true}}").unwrap();
    let blocked = s.run(&orb, "rollback", false);
    assert!(
        blocked.contains("pinned") && blocked.contains("mine.lua"),
        "{blocked}"
    );
    fs::write(&mine, "return {{'team/kanban',enabled=false}}").unwrap();
    let trace = s.trace();
    let preview = s.run(&orb, "rollback", false);
    assert!(
        preview.contains(first) && preview.contains("inactive"),
        "{preview}"
    );
    assert_eq!(lock(&orb), current);
    assert_eq!(s.trace(), trace);
}
