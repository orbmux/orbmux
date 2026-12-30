use super::*;
use crate::plugins::{config, paths::Roots, store};
use anyhow::Result;
use serde_json::json;
use std::{fs, path::Path};

fn profile(home: &Path, name: &str, body: &str) -> Result<Declarations> {
    let roots = Roots {
        config: home.join(name),
        data: home.join("data"),
        state: home.join("state"),
    };
    fs::create_dir_all(roots.config.join("lua/plugins"))?;
    fs::write(
        roots.config.join("lua/plugins/board.lua"),
        format!("return {{{body}}}"),
    )?;
    config::read(&roots)
}

#[test]
fn source_conflicts_require_a_personal_choice_in_both_orders() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(
        dir.path(),
        "alice",
        r#"
        {"alice/kanban",resolve=true,opts={title="PRIVATE_OPTION"},cmd="Alice",
            dependencies={{"team/cards",pin=true,dependencies={"team/old"}}}}"#,
    )?;
    let bob = profile(
        dir.path(),
        "bob",
        r#"
        {"bob/kanban",opts={preview=true},dependencies={"team/new"}},
        {"team/other", dependencies={"team/cards"}}"#,
    )?;
    let mine = profile(
        dir.path(),
        "me",
        r#"{"bob/kanban",resolve=true,cmd="Mine"}"#,
    )?;
    for roots in [[&alice, &bob], [&bob, &alice]] {
        let blocked = compose(&Declarations::default(), &roots);
        let reason = blocked.get("kanban").unwrap().error.as_deref().unwrap();
        for part in [
            "alice/kanban",
            "bob/kanban",
            "alice/lua/plugins/board.lua",
            "bob/lua/plugins/board.lua",
            "resolve",
            "--clean",
        ] {
            assert!(reason.contains(part), "{reason}");
        }
        assert!(!reason.contains("PRIVATE_OPTION"));
        let selected = compose(&mine, &roots);
        assert!(
            selected.diagnostics.is_empty(),
            "{:?}",
            selected.diagnostics
        );
        let board = selected.get("kanban").unwrap();
        assert_eq!(
            board.source,
            Source::Git("https://github.com/bob/kanban.git".into())
        );
        assert_eq!(board.opts, Some(json!({"preview":true})));
        assert_eq!(board.cmd, ["Mine"]);
        assert_eq!(board.dependencies, ["new"]);
        assert!(!selected.get("cards").unwrap().pin);
        assert!(selected.get("old").is_none());
    }
    Ok(())
}

#[test]
fn incompatible_selectors_need_an_explicit_personal_ref() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(dir.path(), "alice", "{'team/board',tag='v1',cmd='Board'}")?;
    let bob = profile(
        dir.path(),
        "bob",
        "{'team/board',branch='main',opts={color='blue'}}",
    )?;
    let choose = profile(dir.path(), "me", "{'team/board',resolve=true,tag='v3'}")?;
    for roots in [[&alice, &bob], [&bob, &alice]] {
        for spec in ["", "{'team/board',resolve=true}", "{'team/board',tag='v1'}"] {
            let undecided = profile(dir.path(), "undecided", spec)?;
            let graph = compose(&undecided, &roots);
            let error = graph.get("board").unwrap().error.as_deref().unwrap();
            assert!(
                error.contains("tag:v1") && error.contains("branch:main"),
                "{error}"
            );
        }
        let graph = compose(&choose, &roots);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        let board = graph.get("board").unwrap();
        assert_eq!(board.requested, "tag:v3");
        assert_eq!(board.cmd, ["Board"]);
        assert_eq!(board.opts, Some(json!({"color":"blue"})));
    }
    Ok(())
}

#[test]
fn api_is_checked_before_activation_and_legacy_plugins_are_eligible() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mine = profile(
        dir.path(),
        "me",
        r#"
        {"team/board",api=99}, {"team/modern",api=1}, "team/legacy",
        {"team/a",api=0}, {"team/b",api="1"}, {"team/c",api=1.5},
        {"team/d",resolve="yes"}, {"team/e",dependencies={{"team/leaf",resolve=true}}}"#,
    )?;
    let graph = resolve(&mine);
    let error = graph.get("board").unwrap().error.as_deref().unwrap();
    for part in ["board", "API", "99", "1", "--clean"] {
        assert!(error.contains(part), "{error}");
    }
    for name in ["modern", "legacy"] {
        assert!(graph.get(name).unwrap().error.is_none(), "{name}");
    }
    for name in ["a", "b", "c", "d", "leaf"] {
        assert!(graph.selection_errors[name].contains("--clean"));
    }
    for name in ["a", "b", "c", "d", "e"] {
        assert!(graph.get(name).unwrap().error.is_some(), "{name}");
    }
    Ok(())
}

fn recommended(home: &Path, root: &str, digit: &str) -> Result<Declarations> {
    let mut input = profile(home, root, "'team/kanban'")?;
    let paths = Roots {
        config: home.join(root),
        data: home.join("data"),
        state: home.join("state"),
    };
    let mut lock = store::Lock::default();
    lock.plugins.insert(
        "kanban".into(),
        store::Entry {
            source: "https://github.com/team/kanban.git".into(),
            requested: "HEAD".into(),
            commit: digit.repeat(40),
        },
    );
    fs::write(
        paths.config.join("plug-lock.json"),
        serde_json::to_vec(&lock)?,
    )?;
    input.published = store::read(&paths)?
        .plugins
        .into_iter()
        .map(|(name, entry)| (name, vec![(input.root.clone(), entry)]))
        .collect();
    Ok(input)
}

#[test]
fn competing_tested_commits_are_advice_and_need_a_personal_version() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let alice = recommended(home, "alice", "a")?;
    let bob = recommended(home, "bob", "b")?;
    let same = recommended(home, "same", "a")?;
    let legacy = compose(&Declarations::default(), &[&alice, &same]);
    assert!(legacy.diagnostics.is_empty());
    assert_eq!(legacy.get("kanban").unwrap().requested, "HEAD");
    assert_eq!(legacy.recommendations["kanban"].commit, "a".repeat(40));
    let mine = profile(home, "me", "{'team/kanban',resolve=true,tag='stable'}")?;
    let missing = profile(home, "missing", "{'team/kanban',resolve=true}")?;
    for roots in [[&alice, &bob], [&bob, &alice]] {
        let graph = compose(&missing, &roots);
        let reason = graph.selection_error().unwrap();
        for part in [
            "alice/plug-lock.json",
            "bob/plug-lock.json",
            &"a".repeat(40),
            &"b".repeat(40),
        ] {
            assert!(reason.contains(part), "{reason}");
        }
        let graph = compose(&mine, &roots);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        assert_eq!(graph.get("kanban").unwrap().requested, "tag:stable");
        assert!(graph.recommendations.is_empty());
    }
    assert!(
        resolve(&alice).recommendations.is_empty(),
        "personal lock is installed state"
    );
    Ok(())
}

#[test]
fn incompatible_consumers_require_a_new_alias_or_edit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let alice = profile(
        home,
        "alice",
        r#"{"alice/cards",name="lib",opts={other=true}},
        {"team/board",dependencies={"alice/cards"}}"#,
    )?;
    let mine = profile(
        home,
        "me",
        r#"{"bob/cards",name="lib",resolve=true,tag="v2"}"#,
    )?;
    let fixed = profile(
        home,
        "fixed",
        r#"{"team/calendar",dependencies={{"bob/cards",name="lib",tag="v1"}}}"#,
    )?;
    for (consumer, inputs) in [("board", &alice), ("calendar", &fixed)] {
        let graph = compose(&mine, &[inputs]);
        let error = graph.selection_error().unwrap();
        for part in [consumer, "lib", "alias", "--clean"] {
            assert!(error.contains(part), "{error}");
        }
        assert!(graph.get(consumer).unwrap().error.is_some());
        assert!(graph.get("lib").unwrap().opts.is_none());
    }
    let replaced = profile(
        home,
        "replaced",
        r#"{"team/board",inherit=false},
        {"bob/cards",name="lib",resolve=true,tag="v2"}"#,
    )?;
    let graph = compose(&replaced, &[&alice]);
    assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
    assert!(graph.get("lib").unwrap().opts.is_none());
    Ok(())
}

#[test]
fn identical_fixed_refs_and_normalized_sources_coalesce() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(
        dir.path(),
        "alice",
        "{'team/kanban',commit=string.rep('a',40)}",
    )?;
    let bob = profile(
        dir.path(),
        "bob",
        "{url='https://github.com/team/kanban.git', commit=string.rep('A',40)}",
    )?;
    let me = profile(dir.path(), "me", "{'team/kanban',api=1}")?;
    let graph = compose(&me, &[&alice, &bob]);
    assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
    assert_eq!(graph.nodes.len(), 1);
    assert_eq!(
        graph.get("kanban").unwrap().requested,
        format!("commit:{}", "a".repeat(40))
    );
    Ok(())
}

#[test]
fn an_imported_reset_or_duplicate_resolution_cannot_choose_between_versions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let a = profile(home, "a", "{'team/lib',tag='v1'}")?;
    let b = profile(home, "b", "{'team/lib',tag='v2'}")?;
    let reset = profile(home, "reset", "{'team/lib',inherit=false}")?;
    for roots in [[&a, &reset, &b], [&b, &reset, &a]] {
        assert!(
            compose(&Declarations::default(), &roots)
                .selection_error()
                .is_some()
        );
    }
    let mine = profile(
        home,
        "me",
        "{'team/lib',resolve=true,tag='v1'}, {'team/lib',resolve=true,tag='v2'}",
    )?;
    assert!(resolve(&mine).selection_error().is_some());
    Ok(())
}

#[test]
fn published_revisions_must_match_the_selected_ref_and_surviving_owner() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let mut alice = recommended(home, "alice", "a")?;
    let reset = profile(home, "reset", "{'team/kanban',inherit=false}")?;
    assert!(compose(&reset, &[&alice]).recommendations.is_empty());
    let mine = profile(
        home,
        "me",
        "{'team/board',dependencies={{'team/kanban',tag='v2'}}}",
    )?;
    alice.published.get_mut("kanban").unwrap()[0].1.requested = "tag:v1".into();
    let selected = compose(&mine, &[&alice]);
    assert!(
        selected.diagnostics.is_empty(),
        "{:?}",
        selected.diagnostics
    );
    assert!(selected.recommendations.is_empty());
    let fixed = profile(
        home,
        "fixed",
        "{'team/board',dependencies={{'team/kanban',commit=string.rep('b',40)}}}",
    )?;
    alice.published.get_mut("kanban").unwrap()[0].1.requested = "HEAD".into();
    let disputed = compose(&fixed, &[&alice]);
    let reason = disputed.selection_error().unwrap();
    for part in [
        "alice/plug-lock.json",
        "fixed/lua/plugins/board.lua",
        "board",
        "kanban",
    ] {
        assert!(reason.contains(part), "{reason}");
    }
    Ok(())
}

#[test]
fn rejected_owners_do_not_make_a_surviving_alias_ambiguous() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let a = profile(home, "a", "{'team/lib',name='x'}")?;
    let b = profile(home, "b", "{'team/lib',name='shared',tag='v1'}")?;
    let c = profile(home, "c", "{'team/board',dependencies={'team/lib'}}")?;
    let mine = profile(home, "me", "{'other/lib',name='x',resolve=true}")?;
    for roots in [[&a, &b, &c], [&b, &c, &a]] {
        let graph = compose(&mine, &roots);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        assert_eq!(graph.get("board").unwrap().dependencies, ["shared"]);
        assert!(graph.get("lib").is_none());
    }
    Ok(())
}

#[test]
fn a_disabled_consumer_does_not_constrain_a_replacement() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let alice = profile(
        home,
        "alice",
        "{'team/board',dependencies={{'alice/cards',name='lib'}}}",
    )?;
    let mine = profile(
        home,
        "me",
        "{'team/board',enabled=false}, {'bob/cards',name='lib',resolve=true}",
    )?;
    let graph = compose(&mine, &[&alice]);
    assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
    assert!(!graph.get("board").unwrap().enabled);
    assert!(graph.get("board").unwrap().dependencies.is_empty());
    Ok(())
}

#[test]
fn existing_commit_spelling_remains_compatible_with_the_personal_lock() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let old = profile(dir.path(), "me", "{'team/board',commit=string.rep('A',40)}")?;
    assert_eq!(
        resolve(&old).get("board").unwrap().requested,
        format!("commit:{}", "A".repeat(40))
    );
    Ok(())
}

#[test]
fn matching_dependency_requirements_leave_owner_settings_in_place() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let owner = "{'team/lib',name='shared',tag='v1',cmd='Library'}";
    let consumer = "{'team/board',dependencies={{'team/lib',name='shared',api=1,tag='v1'}}}";
    for orders in [[owner, consumer], [consumer, owner]] {
        let graph = resolve(&profile(dir.path(), "me", &orders.join(","))?);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        assert_eq!(graph.get("shared").unwrap().cmd, ["Library"]);
        assert_eq!(graph.get("board").unwrap().dependencies, ["shared"]);
    }
    Ok(())
}

#[test]
fn long_paths_and_refs_still_leave_room_for_recovery() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let spec = |owner: &str| {
        format!(
            "{{url='https://git.example/{}/{owner}/kanban',name='{}',tag='{}'}}",
            "d".repeat(300),
            "n".repeat(120),
            "v".repeat(200)
        )
    };
    let alice = profile(dir.path(), "alice\n", &spec("alice"))?;
    let bob = profile(dir.path(), "bob", &spec("bob"))?;
    let graph = compose(&Declarations::default(), &[&alice, &bob]);
    let reason = graph.selection_error().unwrap();
    assert!(reason.chars().count() <= 512 && !reason.contains(char::is_control));
    for part in [
        "alice/kanban",
        "bob/kanban",
        "alice/lua/plugins/board.lua",
        "bob/lua/plugins/board.lua",
        "--clean",
    ] {
        assert!(reason.contains(part), "{reason}");
    }
    Ok(())
}

#[test]
fn a_stale_lock_is_not_revived_by_another_roots_matching_tag() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let mut stale = recommended(home, "stale", "a")?;
    stale.published.get_mut("kanban").unwrap()[0].1.requested = "tag:v1".into();
    let mut current = profile(home, "current", "{'team/kanban',tag='v1'}")?;
    let mut entry = stale.published["kanban"][0].1.clone();
    entry.commit = "b".repeat(40);
    current
        .published
        .insert("kanban".into(), vec![(current.root.clone(), entry)]);
    for order in [[&stale, &current], [&current, &stale]] {
        let selection = compose(&Declarations::default(), &order);
        assert!(
            selection.diagnostics.is_empty(),
            "{:?}",
            selection.diagnostics
        );
        assert_eq!(selection.recommendations["kanban"].commit, "b".repeat(40));
    }
    Ok(())
}

#[test]
fn nested_disabled_consumers_explain_the_disabled_edge_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let profile = profile(
        dir.path(),
        "me",
        r#"
        {"team/board", dependencies={{"team/calendar", enabled=false, dependencies={"alice/cards"}}}},
        {"bob/cards", resolve=true}"#,
    )?;
    let selection = resolve(&profile);
    assert!(
        selection.selection_error().is_none(),
        "{:?}",
        selection.diagnostics
    );
    assert!(
        selection
            .get("board")
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("calendar is disabled")
    );
    assert!(selection.get("cards").unwrap().error.is_none());
    Ok(())
}

#[test]
fn equivalent_publisher_locks_have_the_same_result_in_both_orders() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let a = recommended(dir.path(), "a", "a")?;
    let b = recommended(dir.path(), "b", "A")?;
    for roots in [[&a, &b], [&b, &a]] {
        let selection = compose(&Declarations::default(), &roots);
        assert!(
            selection.diagnostics.is_empty(),
            "{:?}",
            selection.diagnostics
        );
        assert_eq!(selection.recommendations["kanban"].commit, "a".repeat(40));
    }
    Ok(())
}
