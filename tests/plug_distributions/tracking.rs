use super::*;

const ALICE: &str = "https://github.com/alice/setup.git";

fn board(s: &Sources, title: &str) -> String {
    s.kanban.commit(
        "plugin/kanban.lua",
        &KANBAN.replace("Reviewed board", title),
    )
}

fn recommend(s: &Sources, commit: &str) -> String {
    s.alice.commit(
        "plug-lock.json",
        &json!({
            "version":1,"plugins":{"kanban":entry("team/kanban",commit)}
        })
        .to_string(),
    )
}

fn setup() -> (Sources, String) {
    let s = Sources::new();
    let a = board(&s, "Board A");
    s.alice.commit("init.lua", PLAIN);
    recommend(&s, &a);
    (s, a)
}

fn bootstrap(s: &Sources, orb: &Orb) -> Tmux {
    let tm = s.client(orb);
    let pane = tm.cli(SHORTCUT);
    tm.fetch(&pane, "team/kanban");
    tm.shows(&pane, CONFIRM);
    tm.finish(&pane, "y", true);
    tm
}

fn review(tm: &Tmux, action: &str, expected: &[&str]) -> String {
    let pane = tm.cli(action);
    tm.shows(&pane, CONFIRM);
    for marker in expected {
        tm.shows(&pane, marker);
    }
    pane
}

fn accept(tm: &Tmux, action: &str, expected: &[&str]) {
    let pane = review(tm, action, expected);
    tm.finish(&pane, "y", true);
}

fn assert_mode(orb: &Orb, commit: &str, independent: bool) {
    let current = lock(orb);
    assert_eq!(current["plugins"]["kanban"], entry("team/kanban", commit));
    if independent {
        assert_eq!(current["version"], 3);
        assert_eq!(current["independent"], json!(["kanban"]));
    } else {
        assert_eq!(current["version"], 2);
        assert!(current.get("independent").is_none(), "{current}");
    }
}

#[test]
fn same_commit_tracking_change_survives_restart_and_general_updates() {
    let (s, a) = setup();
    let follower = Orb::new();
    let ordinary = bootstrap(&s, &follower);
    let mut orb = Orb::new();
    let tm = bootstrap(&s, &orb);
    let before = lock(&orb);
    let grants = fs::read(approvals(&orb)).unwrap();
    let pane = review(&tm, "update kanban", &["independent", &a]);
    tm.finish(&pane, "n", false);
    assert_eq!(lock(&orb), before);
    accept(&tm, "update kanban", &["independent", &a]);
    assert_mode(&orb, &a, true);
    assert!(s.run(&orb, "log kanban", true).contains("independent"));
    assert_eq!(lock(&orb)["distributions"], before["distributions"]);
    assert_eq!(fs::read(approvals(&orb)).unwrap(), grants);

    let b = board(&s, "Board B");
    let setup_b = recommend(&s, &b);
    let c = board(&s, "Board C");
    let trace = s.trace();
    orb.start();
    let client = tm.dashboard(&orb, &[]);
    tm.shows(&client, "[0] default");
    tm.command(&client, "Kanban");
    tm.shows(&client, "Board A");
    tm.keys(&client, &["Escape"]);
    tm.shows(&client, "[0] default");
    let explanation = s.run(&orb, "explain kanban", true);
    assert!(
        explanation.contains("independent") && explanation.contains(&a),
        "{explanation}"
    );
    assert_eq!(s.trace(), trace);

    let preview = s.run(&follower, "check", true);
    assert!(preview.contains(&b) && !preview.contains(&c), "{preview}");
    let independent = s.run(&orb, "check", true);
    for marker in [&b[..], &c, "independent"] {
        assert!(independent.contains(marker), "{independent}");
    }
    assert_mode(&follower, &a, false);
    assert_mode(&orb, &a, true);
    accept(&ordinary, "update", &[&b]);
    accept(&tm, "update", &[&b, &c, "independent"]);
    assert_mode(&follower, &b, false);
    assert_mode(&orb, &c, true);
    assert_eq!(lock(&orb)["distributions"][ALICE]["commit"], setup_b);
    assert_eq!(
        lock(&orb)["distributions"],
        lock(&follower)["distributions"]
    );
    let explanation = s.run(&orb, "explain kanban", true);
    for marker in [&b[..], &c, "independent"] {
        assert!(explanation.contains(marker), "{explanation}");
    }
}

#[test]
fn follow_downgrade_requires_fresh_approval_and_reloads_the_recommended_board() {
    let (s, a) = setup();
    let mut orb = Orb::new();
    let tm = bootstrap(&s, &orb);
    let b = board(&s, "Board B");
    accept(&tm, "update kanban", &["independent", &b]);
    let before = (lock(&orb), fs::read(approvals(&orb)).unwrap());
    for stale in [false, true] {
        let pane = review(&tm, "follow kanban", &["follow", "downgrade", &a, &b]);
        if stale {
            let mine = orb.dir.join("config/orbmux/lua/plugins/board.lua");
            fs::write(mine, "return {'team/kanban'}").unwrap();
            let text = tm.finish(&pane, "y", false);
            assert!(text.contains("stale"), "{text}");
        } else {
            tm.finish(&pane, "n", false);
        }
        assert_eq!((lock(&orb), fs::read(approvals(&orb)).unwrap()), before);
    }
    orb.start();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.run(&["resize-window", "-t", &pane, "-x", "140", "-y", "55"]);
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "Board B");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &[":Plug fo", "Tab", "Space", "kan", "Tab", "Enter"]);
    tm.shows(&pane, "downgrade");
    tm.shows(&pane, "Confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "Reloaded");
    assert_mode(&orb, &a, false);
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "Board A");
    let c = board(&s, "Board C");
    recommend(&s, &b);
    let preview = s.run(&orb, "check", true);
    assert!(preview.contains(&b) && !preview.contains(&c), "{preview}");
    accept(&tm, "update", &[&b]);
    assert_mode(&orb, &b, false);
}

#[test]
fn follow_without_a_recommendation_returns_to_ordinary_tracking() {
    let (s, _) = setup();
    let orb = Orb::new();
    let tm = bootstrap(&s, &orb);
    let b = board(&s, "Board B");
    accept(&tm, "update kanban", &["independent", &b]);
    let changed = s
        .alice
        .commit("plug-lock.json", r#"{"version":1,"plugins":{}}"#);
    accept(&tm, "update", &[&changed]);
    assert_mode(&orb, &b, true);
    accept(&tm, "follow kanban", &["follow", &b]);
    assert_mode(&orb, &b, false);
    let c = board(&s, "Board C");
    accept(&tm, "update", &[&c]);
    assert_mode(&orb, &c, false);
}

#[test]
fn personal_pin_commit_and_tag_block_named_updates() {
    let (s, a) = setup();
    s.kanban.git(&["tag", "stable"]);
    let mut profiles = vec![];
    for selector in [
        "pin=true".into(),
        format!("commit='{a}'"),
        "tag='stable'".into(),
    ] {
        let orb = Orb::new();
        let init = plug::config(&orb.dir).join("init.lua");
        fs::write(&init, format!("require('plug').setup({{{{distribution='alice/setup'}},{{'team/kanban',{selector}}}}})")).unwrap();
        let tm = s.client(&orb);
        accept(&tm, "install", &[&a]);
        profiles.push((orb, selector));
    }
    let b = board(&s, "Board B");
    s.kanban.git(&["tag", "-f", "stable"]);
    for (orb, selector) in profiles {
        let before = lock(&orb);
        let text = s.run(&orb, "update kanban", true);
        assert!(!text.contains(&b), "{text}");
        if selector == "pin=true" {
            assert!(text.contains("pin") && text.contains("init.lua"), "{text}");
        }
        assert_eq!(lock(&orb), before);
        assert_eq!(before["plugins"]["kanban"]["commit"], a);
        assert_eq!(before["version"], 2);
    }
}

#[test]
fn shared_plugin_review_names_consumers_and_rejects_conflicting_requirements() {
    let (s, a) = setup();
    let orb = Orb::new();
    let helper = s.bob.commit("plugin/helper.lua", "-- current");
    let init = plug::config(&orb.dir).join("init.lua");
    let personal = r#"require('plug').setup({
        {distribution='alice/setup'},
        {'bob/base',name='first',dependencies={'team/kanban'}},
        {'bob/base',name='second',dependencies={'team/kanban'}},
        {'bob/base',name='other'}
    })"#;
    fs::write(&init, personal).unwrap();
    let tm = s.client(&orb);
    accept(&tm, "install", &[&a]);
    let old = lock(&orb);
    let b = board(&s, "Board B");
    recommend(&s, &b);
    s.bob.commit("plugin/helper.lua", "-- new");
    let trace = s.trace().len();
    accept(
        &tm,
        "update kanban",
        &["independent", "first", "second", &b],
    );
    assert_eq!(&s.trace()[trace..], ["team/kanban"]);
    assert_mode(&orb, &b, true);
    let selected = lock(&orb);
    assert_eq!(selected["distributions"], old["distributions"]);
    for name in ["first", "second", "other"] {
        assert_eq!(selected["plugins"][name]["commit"], helper);
    }

    let conflict = personal
        .replacen(
            "dependencies={'team/kanban'}",
            "dependencies={{'team/kanban',branch='main'}}",
            1,
        )
        .replace(
            "dependencies={'team/kanban'}",
            "dependencies={{'team/kanban',branch='stable'}}",
        );
    fs::write(&init, conflict).unwrap();
    let requests = s.trace();
    let error = s.run(&orb, "update kanban", false);
    assert!(
        error.contains("incompatible") && error.contains("kanban"),
        "{error}"
    );
    assert_eq!(s.trace(), requests);
    assert_eq!(lock(&orb), selected);
}

#[test]
fn independent_choice_does_not_replace_a_declaration() {
    for copied in [false, true] {
        let (s, _) = setup();
        let mut orb = Orb::new();
        let tm = bootstrap(&s, &orb);
        let b = board(&s, "Board B");
        accept(&tm, "update kanban", &["independent", &b]);
        let mine = orb.dir.join("config/orbmux/lua/plugins/board.lua");
        let body = "return {'team/kanban'}";
        if copied {
            fs::write(&mine, body).unwrap();
        }
        let changed = s.alice.commit("init.lua", "require('plug').setup({})");
        let pane = review(&tm, "sync", &[&changed]);
        if !copied {
            tm.shows(&pane, "Removed kanban");
            tm.shows(&pane, "personal");
        }
        assert_mode(&orb, &b, true);
        tm.finish(&pane, "y", true);
        let current = lock(&orb);
        assert_eq!(current["distributions"][ALICE]["commit"], changed);
        let report = s.run(&orb, "explain kanban", true);
        if copied {
            assert_eq!(fs::read_to_string(mine).unwrap(), body);
            assert!(
                report.contains("personal/lua/plugins/board.lua") && report.contains(&b),
                "{report}"
            );
            assert_eq!(current["plugins"]["kanban"]["commit"], b);
        } else {
            assert!(report.contains("Unknown plugin"), "{report}");
            assert!(current["plugins"].get("kanban").is_none());
            assert!(current.get("independent").is_none());
            assert_eq!(current["version"], 2);
        }
        orb.start();
        let client = tm.dashboard(&orb, &[]);
        tm.shows(&client, "[0] default");
        tm.command(&client, "Kanban");
        tm.shows(
            &client,
            if copied {
                "Board B"
            } else {
                "Unknown command :Kanban"
            },
        );
    }
}

#[test]
fn publisher_independence_supplies_a_commit_but_not_the_recipients_mode() {
    let (s, a) = setup();
    s.alice.commit(
        "plug-lock.json",
        &json!({
            "version":3, "plugins":{"kanban":entry("team/kanban",&a)}, "independent":["kanban"]
        })
        .to_string(),
    );
    let orb = Orb::new();
    let tm = bootstrap(&s, &orb);
    assert_mode(&orb, &a, false);
    let b = board(&s, "Newer");
    let preview = s.run(&orb, "check", true);
    assert!(preview.contains(&a) && !preview.contains(&b), "{preview}");
    let missing = s.run(&orb, "follow", false);
    assert!(missing.contains("follow NAME"), "{missing}");
    accept(&tm, "update kanban", &[&b, "independent"]);
    let refusal = s.run(&orb, "follow kanban", false);
    assert!(refusal.contains("confirmation"), "{refusal}");
    assert_mode(&orb, &b, true);
}

#[test]
fn named_update_moves_only_a_required_dependency_and_explains_its_other_owner() {
    let (s, a) = setup();
    let library = s.bob.commit("plugin/helper.lua", "-- first library");
    let orb = Orb::new();
    let personal = plug::config(&orb.dir).join("init.lua");
    let config = |dependency: &str| {
        format!(
            r#"require('plug').setup({{
        {{distribution='alice/setup'}},
        {{'team/kanban',dependencies={{{dependency}}}}},
        {{'team/kanban',name='second',dependencies={{'bob/base'}}}}
    }})"#
        )
    };
    fs::write(&personal, config("'bob/base'")).unwrap();
    let tm = s.client(&orb);
    accept(&tm, "install", &[&a, &library]);
    let helper = s.bob.commit("plugin/helper.lua", "-- next library");
    let b = board(&s, "New board");
    accept(&tm, "update kanban", &[&b, &library, "second"]);
    assert_eq!(lock(&orb)["plugins"]["base"]["commit"], library);
    fs::write(
        &personal,
        config(&format!("{{'bob/base',commit='{helper}'}}")),
    )
    .unwrap();
    accept(
        &tm,
        "update kanban",
        &[&helper, "second", "Replacement pending"],
    );
    let current = lock(&orb);
    assert_eq!(current["plugins"]["second"]["commit"], a);
    assert_eq!(current["plugins"]["base"]["commit"], helper);
    assert_mode(&orb, &b, true);
}
