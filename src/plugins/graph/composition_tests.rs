use super::*;
use crate::plugins::{config, paths::Roots};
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
        roots.config.join("init.lua"),
        "require('plug').setup({{import='plugins'}})",
    )?;
    fs::write(roots.config.join("lua/plugins/board.lua"), body)?;
    config::read(&roots)
}

#[test]
fn personal_import_wins_even_when_read_first() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let mine = profile(
        home,
        "me",
        r#"assert(not seen) seen = true
        return {{"team/kanban", pin=false, opts={preview=false}}}"#,
    )?;
    let alice = profile(
        home,
        "alice",
        r#"assert(not seen) seen = true
        return {{"team/kanban", pin=true, tag="v1", cmd="Board",
          opts={columns={"Todo","Done"}, preview=true, order="title"}}}"#,
    )?;
    let bob = profile(
        home,
        "bob",
        r#"assert(not seen) seen = true
        return {{url="https://github.com/team/kanban.git", main="board",
          opts={sort=true, order="age"}}}"#,
    )?;
    for (inputs, order) in [([&alice, &bob], "age"), ([&bob, &alice], "title")] {
        let graph = compose(&mine, &inputs);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        let board = graph.get("kanban").unwrap();
        assert_eq!(
            board.opts,
            Some(json!({
                "columns":["Todo","Done"], "preview":false, "order":order, "sort":true
            }))
        );
        assert!(!board.pin);
        assert_eq!(board.requested, "tag:v1");
        assert_eq!(board.cmd, ["Board"]);
        assert_eq!(board.main, "board");
    }
    Ok(())
}

#[test]
fn replace_lists_types_and_empty_tables_without_dropping_siblings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(
        dir.path(),
        "alice",
        r#"return {{"team/kanban",
        cmd={"Board","Old"}, event="ThreadEnter", keys={{"<prefix>K","<cmd>Board<cr>"}},
        opts={columns={"a","b","c"}, display={style="old", color="blue"},
              clear={a=1}, list={1,2}, changed={a=2}, scalar=false, ["display.style"]="literal"}
    }}"#,
    )?;
    let mine = profile(
        dir.path(),
        "me",
        r#"return {{"team/kanban",
        cmd="New", event={}, keys={}, opts={columns={"c","a"}, display={style="new"},
            clear={}, list={}, changed=42, scalar={k=true}}
    }}"#,
    )?;
    let graph = compose(&mine, &[&alice]);
    assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
    let node = graph.get("kanban").unwrap();
    assert_eq!(
        node.opts,
        Some(json!({
            "columns":["c","a"], "display":{"style":"new","color":"blue"},
            "clear":{}, "list":{}, "changed":42, "scalar":{"k":true}, "display.style":"literal"
        }))
    );
    assert_eq!(node.cmd, ["New"]);
    assert!(node.keys.is_empty() && node.event.is_empty());
    let mine = profile(dir.path(), "me", r#"return {{"team/kanban",opts={}}}"#)?;
    let graph = compose(&mine, &[&alice]);
    assert_eq!(graph.get("kanban").unwrap().opts, Some(json!({})));
    Ok(())
}

#[test]
fn taking_ownership_prunes_only_replaced_edges_through_updates() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let copied =
        r#"return {{"team/kanban", inherit=false, dependencies={"team/new"}, cmd="Mine"}}"#;
    let mine = profile(home, "me", copied)?;
    let bob = profile(
        home,
        "bob",
        r#"return {{"team/other", dependencies={"team/cards"}}}"#,
    )?;
    for title in ["first", "updated"] {
        let body = r#"return {{"team/kanban", main="old", branch="old", pin=true,
            enabled=false, keys={{"<prefix>K","<cmd>Old<cr>",desc="VALUE"}}, opts={title="VALUE"},
            dependencies={"team/VALUE", {"team/cards", opts={obsolete=true}, dependencies={"team/dead"}}}
        }}"#.replace("VALUE", title);
        let alice = profile(home, "alice", &body)?;
        let graph = compose(&mine, &[&alice, &bob]);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        let board = graph.get("kanban").unwrap();
        assert!(board.enabled && !board.pin && board.keys.is_empty() && board.opts.is_none());
        assert_eq!(board.main, "kanban");
        assert_eq!(board.requested, "HEAD");
        assert_eq!(board.cmd, ["Mine"]);
        assert_eq!(board.dependencies, ["new"]);
        let fields = &graph.origins["kanban"].children;
        for old in [
            &fields["opts"],
            &fields["keys"],
            &fields["dependencies"].children["cards"],
        ] {
            assert!(old.winner.is_none());
            assert_eq!(old.displaced[0].root, alice.root);
        }
        assert!(graph.get(title).is_none() && graph.get("dead").is_none());
        assert!(graph.get("cards").unwrap().opts.is_none());
        assert_eq!(graph.get("other").unwrap().dependencies, ["cards"]);
        assert_eq!(
            fs::read_to_string(home.join("me/lua/plugins/board.lua"))?,
            copied
        );
    }
    Ok(())
}

#[test]
fn shared_alias_and_first_seen_edges_load_once_before_consumers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(
        dir.path(),
        "alice",
        r#"return {
        {"team/kanban", dependencies={"team/z","team/lib"}},
        {"team/lib", name="shared", pin=true, opts={mode="fast"}}
    }"#,
    )?;
    let bob = profile(
        dir.path(),
        "bob",
        r#"return {
        {"team/kanban", dependencies={"team/lib","team/a","team/z"}},
        {"team/calendar", dependencies={"team/lib"}}
    }"#,
    )?;
    let graph = compose(&Declarations::default(), &[&alice, &bob]);
    assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
    assert_eq!(
        graph.get("kanban").unwrap().dependencies,
        ["z", "shared", "a"]
    );
    assert_eq!(graph.get("calendar").unwrap().dependencies, ["shared"]);
    assert!(graph.get("shared").unwrap().pin);
    assert_eq!(
        graph
            .nodes
            .iter()
            .map(|n| n.name.as_str())
            .collect::<Vec<_>>(),
        ["z", "shared", "a", "kanban", "calendar"]
    );
    Ok(())
}

#[test]
fn cycles_and_disabled_edges_leave_siblings_available() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(
        dir.path(),
        "alice",
        r#"return {
        {"team/a",dependencies={"team/b"}},
        {"team/kanban",dependencies={"team/cards"}}, "team/clock"
    }"#,
    )?;
    let bob = profile(
        dir.path(),
        "bob",
        r#"return {
        {"team/b",dependencies={"team/a"}}, {"team/cards",enabled=true}
    }"#,
    )?;
    let mine = profile(dir.path(), "me", r#"return {{"team/cards",enabled=false}}"#)?;
    let graph = compose(&mine, &[&alice, &bob]);
    assert!(
        graph
            .get("a")
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("a -> b -> a")
    );
    assert!(!graph.get("cards").unwrap().enabled);
    assert!(
        graph
            .get("kanban")
            .unwrap()
            .error
            .as_deref()
            .unwrap()
            .contains("cards is disabled")
    );
    assert!(graph.get("clock").unwrap().error.is_none());
    Ok(())
}

#[test]
fn an_update_keeps_personal_overrides_and_tracks_the_supplying_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let home = dir.path();
    let mine = profile(
        home,
        "me",
        r#"return {{"team/kanban",name="kanban",
        keys={}, opts={preview=false, display={style="mine"}, clear={}}}}"#,
    )?;
    let bob = profile(
        home,
        "bob",
        r#"return {{"team/kanban",
        dependencies={"team/cards","team/clock"},opts={preview=true, sort="date"}}}"#,
    )?;
    let mut previous = None;
    for columns in ["first", "updated"] {
        let alice = profile(
            home,
            "alice",
            &r#"return {{"team/kanban",
            keys={{"<prefix>K","<cmd>Board<cr>"}}, dependencies={"team/cards"},
            opts={preview=true, columns={"VALUE"}, display={style="alice",color="blue"},
                  ["display.style"]="literal", clear={old="PRIVATE_OPTION"}}}}"#
                .replace("VALUE", columns),
        )?;
        let graph = compose(&mine, &[&alice, &bob]);
        let node = graph.get("kanban").unwrap();
        let opts = node.opts.as_ref().unwrap();
        assert_eq!(opts["columns"], json!([columns]));
        assert_eq!(opts["preview"], false);
        assert!(node.keys.is_empty());
        let origins = &graph.origins["kanban"];
        assert!(!format!("{origins:?}").contains("PRIVATE_OPTION"));
        let fields = &origins.children;
        let options = &fields["opts"].children;
        for (history, root) in [
            (&fields["name"], "me"),
            (&fields["keys"], "me"),
            (&fields["dependencies"].children["cards"], "alice"),
            (&fields["dependencies"].children["clock"], "bob"),
            (&options["preview"], "me"),
            (&options["columns"], "alice"),
            (&options["sort"], "bob"),
            (&options["display.style"], "alice"),
            (&options["display"].children["style"], "me"),
            (&options["display"].children["color"], "alice"),
        ] {
            let from = history.winner.as_ref().unwrap();
            assert_eq!(from.root, home.join(root));
            assert_eq!(from.file, Path::new("lua/plugins/board.lua"));
        }
        let removed = &options["clear"].children["old"];
        assert!(removed.winner.is_none());
        assert_eq!(removed.displaced[0].root, home.join("alice"));
        assert_eq!(
            options["preview"]
                .displaced
                .iter()
                .map(|o| &o.root)
                .collect::<Vec<_>>(),
            [&home.join("alice"), &home.join("bob")]
        );
        if let Some(before) = previous.replace(graph.origins.clone()) {
            assert_eq!(before, graph.origins);
        }
    }
    Ok(())
}

#[test]
fn file_creation_order_does_not_change_results_or_mask_same_root_conflicts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("alice/lua/plugins");
    let mine = profile(dir.path(), "me", "return {{'team/kanban', pin=false}}")?;
    let mut previous = None;
    for order in [["z.lua", "a.lua"], ["a.lua", "z.lua"]] {
        fs::create_dir_all(&root)?;
        for name in order {
            let body = if name == "a.lua" {
                "return {{'team/kanban',dependencies={'team/lib'}},'team/second'}"
            } else {
                "return {{'team/lib',name='shared',pin=true}}"
            };
            fs::write(root.join(name), body)?;
        }
        let alice = profile(dir.path(), "alice", "return {'team/third'}")?;
        let graph = compose(&mine, &[&alice]);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        assert_eq!(graph.get("kanban").unwrap().dependencies, ["shared"]);
        assert_eq!(
            graph.origins["shared"].children["pin"]
                .winner
                .as_ref()
                .unwrap()
                .file,
            Path::new("lua/plugins/z.lua")
        );
        if let Some(before) = previous.replace((
            graph.nodes.clone(),
            graph.origins.clone(),
            graph.groups.clone(),
        )) {
            assert_eq!(before, (graph.nodes, graph.origins, graph.groups));
        }
        fs::remove_file(root.join("a.lua"))?;
        fs::remove_file(root.join("z.lua"))?;
    }
    fs::write(root.join("a.lua"), "return {{'team/kanban',pin=true}}")?;
    let conflict = profile(
        dir.path(),
        "alice",
        "return {{'team/kanban',inherit=false}}",
    )?;
    let graph = compose(&mine, &[&conflict]);
    let error = graph.get("kanban").unwrap().error.as_deref().unwrap();
    assert!(
        error.contains("a.lua") && error.contains("board.lua"),
        "{error}"
    );
    Ok(())
}

#[test]
fn settings_never_select_a_competing_source_or_ref() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(dir.path(), "alice", "return {{'team/board',tag='v1'}}")?;
    for spec in [
        "{'other/board',inherit=false}",
        "{'team/board',branch='main'}",
    ] {
        let bob = profile(dir.path(), "bob", &format!("return {{{spec}}}"))?;
        for inputs in [[&alice, &bob], [&bob, &alice]] {
            let graph = compose(&Declarations::default(), &inputs);
            let error = graph.get("board").unwrap().error.as_deref().unwrap();
            assert!(error.contains("alice") && error.contains("bob"), "{error}");
        }
    }
    Ok(())
}

#[test]
fn settings_do_not_grant_personal_script_trust_to_other_roots() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for name in ["alice", "me"] {
        let scripts = dir.path().join(name).join("plugin");
        fs::create_dir_all(&scripts)?;
        fs::write(
            scripts.join(format!("{name}.lua")),
            "error('not a declaration')",
        )?;
    }
    let alice = profile(dir.path(), "alice", "return {'team/kanban'}")?;
    let mine = profile(dir.path(), "me", "return {}")?;
    let graph = compose(&mine, &[&alice]);
    assert!(graph.get("alice.lua").is_none());
    assert!(graph.get("me.lua").is_some() && graph.get("kanban").is_some());
    Ok(())
}

#[test]
fn bad_inherit_and_oversized_merged_triggers_are_blocked() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(
        dir.path(),
        "alice",
        r#"
        local cmd = {}
        for i=1,256 do cmd[i]='Board' .. i end
        return {{'team/board',cmd=cmd}}
    "#,
    )?;
    let mine = profile(
        dir.path(),
        "me",
        r#"return {
        {"team/board",event="ThreadEnter"}, {"team/other",inherit="false"}
    }"#,
    )?;
    let graph = compose(&mine, &[&alice]);
    for (name, reason) in [
        ("board", "too many plugin triggers"),
        ("other", "inherit must be a boolean"),
    ] {
        assert!(
            graph
                .get(name)
                .unwrap()
                .error
                .as_deref()
                .unwrap()
                .contains(reason)
        );
    }
    Ok(())
}

#[test]
fn another_roots_alias_cannot_retarget_an_existing_consumer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(
        dir.path(),
        "alice",
        r#"return {
        {"team/lib",name="shared",pin=true}, {"team/board",dependencies={"team/lib"}}
    }"#,
    )?;
    let bob = profile(
        dir.path(),
        "bob",
        r#"return {
        {"team/lib",name="other"}, {"team/calendar",dependencies={"team/lib"}}
    }"#,
    )?;
    for roots in [[&alice, &bob], [&bob, &alice]] {
        let graph = compose(&Declarations::default(), &roots);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        assert_eq!(graph.get("board").unwrap().dependencies, ["shared"]);
        assert_eq!(graph.get("calendar").unwrap().dependencies, ["other"]);
        assert!(graph.get("shared").unwrap().pin);
        assert!(graph.get("lib").is_none());
    }
    Ok(())
}

#[test]
fn replacing_settings_cannot_drop_a_retained_consumers_revision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let alice = profile(
        dir.path(),
        "alice",
        r#"return {
        {"team/board",dependencies={{"team/lib",tag="v1"}}}
    }"#,
    )?;
    for (selector, conflict) in [("", false), (",tag='v2'", true)] {
        let bob = profile(
            dir.path(),
            "bob",
            &format!("return {{{{'team/lib',inherit=false{selector}}}}}"),
        )?;
        for roots in [[&alice, &bob], [&bob, &alice]] {
            let graph = compose(&Declarations::default(), &roots);
            let lib = graph.get("lib").unwrap();
            assert_eq!(lib.error.is_some(), conflict);
            assert_eq!(graph.get("board").unwrap().error.is_some(), conflict);
            if !conflict {
                assert_eq!(lib.requested, "tag:v1");
                assert_eq!(
                    graph.origins["lib"].children["requested"]
                        .winner
                        .as_ref()
                        .unwrap()
                        .root,
                    alice.root
                );
            }
        }
    }
    Ok(())
}

#[test]
fn a_bare_dependency_does_not_hide_the_conflicting_owner_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let config = dir.path().join("me/lua/plugins");
    fs::create_dir_all(&config)?;
    fs::write(
        config.join("a.lua"),
        "return {{'team/board',dependencies={'team/lib'}}}",
    )?;
    fs::write(config.join("b.lua"), "return {{'team/lib',pin=true}}")?;
    fs::write(config.join("c.lua"), "return {'other/lib'}")?;
    let graph = resolve(&profile(dir.path(), "me", "return {}")?);
    let error = graph.get("lib").unwrap().error.as_deref().unwrap();
    assert!(
        error.contains("b.lua") && error.contains("c.lua"),
        "{error}"
    );
    Ok(())
}
