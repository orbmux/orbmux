use super::*;

pub(in crate::plugins::runtime) fn snapshot(
    roots: &Roots,
    source: &str,
    file: &str,
    text: &str,
) -> Result<store::Entry> {
    let repo = git_fixture::Repo::new();
    let commit = repo.commit(file, text);
    crate::plugins::git::export(repo.path(), &commit, &repo.path().join("tree"))?;
    let entry = store::Entry {
        source: config::git_source(source)?,
        requested: "HEAD".into(),
        commit,
    };
    store::materialize(roots, &entry, repo.path())?;
    Ok(entry)
}

#[test]
fn failed_reload_checks_the_distribution_behind_the_live_registrations() -> Result<()> {
    for (named, replaced) in [(false, false), (true, false), (false, true)] {
        let (_home, roots) = fixture()?;
        let init = roots.config.join("init.lua");
        let body = "require('plug').setup({{distribution='alice/config'}, {dir='consumer',dependencies={'team/cards'}}})";
        fs::write(&init, body)?;
        fs::create_dir_all(roots.config.join("consumer/plugin"))?;
        fs::write(
            roots.config.join("consumer/plugin/main.lua"),
            "orb.command('Board',function() end)",
        )?;
        fs::write(
            roots.config.join("plugin/mine.lua"),
            "orb.command('Mine',function() end)",
        )?;

        let dist = {
            let _guard = store::writer(&roots)?;
            let dist = snapshot(
                &roots,
                "alice/config",
                "init.lua",
                "require('plug').setup({'team/cards'})",
            )?;
            let git = snapshot(
                &roots,
                "team/cards",
                "plugin/cards.lua",
                "orb.command('Cards',function() end)",
            )?;
            let tree = store::snapshot(&roots, &dist)?;
            let mut lock = store::Lock::default();
            lock.set_distributions(BTreeMap::from([(dist.source.clone(), dist.clone())]));
            lock.plugins.insert("cards".into(), git.clone());
            let grants = [
                Identity::Distribution {
                    source: dist.source,
                    commit: dist.commit,
                    hash: store::distribution_files(&tree)?.0,
                },
                Identity::Git {
                    source: git.source,
                    commit: git.commit,
                },
                Identity::Local(roots.config.join("consumer").canonicalize()?),
            ];
            store::publish_review(&roots, &store::Lock::default(), &lock, &grants, None)?;
            tree
        };

        let rt = Runtime::start(roots.clone(), false);
        let before = rt.initial()?;
        assert!(
            before.commands.contains_key("Board"),
            "{:?}",
            before.diagnostics
        );
        // An unreviewed addition alone must not unbind the live command.
        fs::write(
            &init,
            body.replace("{dir=", "{distribution='bob/config'},{dir="),
        )?;
        rt.submit(Job::Reload)?;
        let held = registry(&rt);
        assert!(held.commands.contains_key("Cards"));
        assert!(held.commands.contains_key("Board"));
        // The plugin itself is unchanged. Approval of replacement publisher
        // bytes cannot authorize callbacks from the earlier configuration.
        if replaced {
            fs::write(
                dist.join("init.lua"),
                "require('plug').setup({'team/cards'}) -- changed",
            )?;
            let hash = store::tree_digest(&dist)?;
            let receipt = dist.parent().unwrap().join("receipt.json");
            let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&receipt)?)?;
            value["hash"] = hash.clone().into();
            fs::write(receipt, serde_json::to_vec(&value)?)?;
            let mut grants: Vec<_> = trust::read(&roots)?.into_iter().collect();
            for grant in &mut grants {
                if let Identity::Distribution { hash: old, .. } = grant {
                    old.clone_from(&hash);
                }
            }
            fs::write(
                roots.state.join("approvals.json"),
                serde_json::to_vec(&grants)?,
            )?;
        } else {
            fs::remove_file(dist.join("init.lua"))?;
        }
        let after = if named {
            rt.submit(Job::ReloadLocal(Box::new(reload::Request {
                name: "consumer".into(),
                ..Default::default()
            })))?;
            let Reply::LocalReload(update) = receive(&rt) else {
                panic!("missing local reload")
            };
            update.registry
        } else {
            rt.submit(Job::Reload)?;
            registry(&rt)
        };
        assert!(!after.commands.contains_key("Cards"), "named={named}");
        assert!(!after.commands.contains_key("Board"), "named={named}");
        assert!(after.commands.contains_key("Mine"), "named={named}");
    }
    Ok(())
}

#[test]
fn confirmation_is_bound_to_the_plugin_tree_seen_in_the_distribution_review() -> Result<()> {
    use crate::plugins::manager::{self, Action};
    let (_home, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        "require('plug').setup({{distribution='alice/config'}})",
    )?;
    let cards = {
        let _guard = store::writer(&roots)?;
        let dist = snapshot(
            &roots,
            "alice/config",
            "init.lua",
            "require('plug').setup({'team/cards'})",
        )?;
        let git = snapshot(&roots, "team/cards", "plugin/cards.lua", "-- reviewed")?;
        let mut lock = store::Lock::default();
        lock.set_distributions(BTreeMap::from([(dist.source.clone(), dist)]));
        lock.plugins.insert("cards".into(), git.clone());
        store::publish(&roots, &store::Lock::default(), &lock)?;
        store::directory(&roots, &git)
    };
    let plan = manager::preview(&roots, Action::Install, None)?;
    assert!(plan.diff.iter().any(|line| line.contains("-- reviewed")));
    // A competing cache writer replaces both files while the user is reviewing.
    let tree = cards.join("tree");
    fs::write(tree.join("plugin/cards.lua"), "-- different")?;
    let receipt = cards.join("receipt.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&receipt)?)?;
    value["hash"] = store::distribution_files(&tree)?.0.into();
    fs::write(receipt, serde_json::to_vec(&value)?)?;
    let error = manager::apply(&roots, plan).unwrap_err();
    assert!(format!("{error:#}").contains("changed"), "{error:#}");
    assert!(trust::read(&roots)?.is_empty());
    Ok(())
}

pub(in crate::plugins::runtime) fn script_profile(
    init: &str,
    scripts: &[(&str, &str)],
) -> Result<(tempfile::TempDir, Roots)> {
    let (home, roots) = fixture()?;
    fs::write(
        roots.config.join("init.lua"),
        "require('plug').setup({{distribution='alice/config'}})",
    )?;
    let repo = git_fixture::Repo::new();
    for (path, body) in scripts {
        repo.commit(path, body);
    }
    let commit = repo.commit("init.lua", init);
    crate::plugins::git::export(repo.path(), &commit, &repo.path().join("tree"))?;
    let dist = store::Entry {
        source: config::git_source("alice/config")?,
        requested: "HEAD".into(),
        commit,
    };
    let _guard = store::writer(&roots)?;
    store::materialize(&roots, &dist, repo.path())?;
    let mut lock = store::Lock::default();
    lock.set_distributions(BTreeMap::from([(dist.source.clone(), dist)]));
    store::publish(&roots, &store::Lock::default(), &lock)?;
    Ok((home, roots))
}

#[tokio::test]
async fn reviewed_scripts_have_separate_vms_and_only_the_selected_router_runs() -> Result<()> {
    use crate::plugins::manager::{self, Action};
    let (_home, roots) = script_profile(
        "local p=require('plug'); p.attach({script='route.lua'}); p.connect({script='route.lua'})",
        &[
            (
                "plugin/route.lua",
                r#"
                local state = require('lib')
                assert(state.marker == 'reviewed')
                state.marker = 'used'
                orb.on('OrbAttached',function() return require('later') end)
                orb.command('RouteHere',function() end)
            "#,
            ),
            (
                "plugin/other.lua",
                r#"
                assert(require('lib').marker == 'reviewed')
                orb.command('OtherHere',function() end)
                orb.on('OrbAttached',function() return 'resume' end)
            "#,
            ),
            ("lua/lib.lua", "return {marker='reviewed'}"),
            ("lua/later.lua", "return 'dashboard'"),
        ],
    )?;
    let plan = manager::preview(&roots, Action::Install, None)?;
    for item in [
        "plugin/route.lua",
        "plugin/other.lua",
        "attachment",
        "connection",
    ] {
        assert!(
            plan.lines.iter().any(|l| l.to_lowercase().contains(item)),
            "{:?}",
            plan.lines
        );
    }
    assert!(trust::read(&roots)?.is_empty());
    manager::apply(&roots, plan)?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    assert!(initial.diagnostics.is_empty(), "{:?}", initial.diagnostics);
    assert_eq!(initial.commands["OtherHere"].owner, "other.lua");
    assert_eq!(initial.commands["RouteHere"].owner, "route.lua");
    assert_eq!(initial.connections.as_ref().unwrap().script, "route.lua");
    let entry = &initial.lock.distributions[&config::git_source("alice/config")?];
    let tree = store::snapshot(&roots, entry)?;
    // Even a first require inside a callback uses the frozen module.
    fs::write(tree.join("lua/later.lua"), "return 'resume'")?;
    let handoff = attachment::Context {
        reason: "tmux",
        can_resume: true,
        waiting: Some(2),
    };
    assert_eq!(
        rt.attached(initial.generation, handoff).await?,
        attachment::Decision::Dashboard
    );
    fs::write(roots.state.join("approvals.json"), "[]")?;
    assert!(rt.attached(initial.generation, handoff).await.is_err());
    let revoked = registry(&rt);
    assert!(!revoked.commands.contains_key("OtherHere"));
    assert!(!revoked.commands.contains_key("RouteHere"));
    assert!(initial.previews["route.lua"].retired());
    Ok(())
}

#[test]
fn downloaded_scripts_cannot_claim_personal_routing_or_mask_another_owner() -> Result<()> {
    use crate::plugins::manager::{self, Action};
    for (policy, script) in [("attach", "policy.lua"), ("connect", "links.lua")] {
        let route = format!("require('plug').{policy}({{script='{script}'}})");
        for personal_policy in [false, true] {
            let path = format!("plugin/{script}");
            let (_home, roots) = if personal_policy {
                let profile = script_profile("-- no policy", &[(&path, "-- downloaded")])?;
                let init = profile.1.config.join("init.lua");
                fs::write(&init, format!("{}\n{route}", fs::read_to_string(&init)?))?;
                profile
            } else {
                let profile = script_profile(&route, &[])?;
                fs::write(profile.1.config.join(&path), "-- personal")?;
                profile
            };
            let error = manager::preview(&roots, Action::Install, None).unwrap_err();
            let report = format!("{error:#}");
            assert!(
                report.contains(script) && report.contains("same configuration"),
                "{report}"
            );
            if personal_policy {
                fs::write(roots.config.join(&path), "-- personal")?;
                let error = manager::preview(&roots, Action::Install, None).unwrap_err();
                let report = format!("{error:#}");
                assert!(
                    report.contains(script)
                        && report.contains("alice/config")
                        && report.contains("rename"),
                    "{report}"
                );
            }
            assert!(trust::read(&roots)?.is_empty());
        }
    }
    Ok(())
}

#[test]
fn an_unresolved_composed_role_cannot_be_published_or_replace_the_live_layout() -> Result<()> {
    use crate::plugins::manager::{self, Action};
    let (_home, roots) = script_profile(
        "require('plug').layout({name='desk',plugin='missing.lua',view='home'})",
        &[(
            "plugin/live.lua",
            "orb.ui.dashboard('main',function() return orb.buf.get_or_create('live') end)",
        )],
    )?;
    let init = roots.config.join("init.lua");
    let original = fs::read_to_string(&init)?;
    let blocked = manager::preview(&roots, Action::Install, None).unwrap_err();
    let report = format!("{blocked:#}");
    for expected in ["missing.lua", "desk", "alice/config"] {
        assert!(report.contains(expected), "{report}");
    }
    assert!(trust::read(&roots)?.is_empty());
    let mine = format!(
        "{original}\nrequire('plug').layout({{name='desk',plugin='live.lua',view='main'}})"
    );
    fs::write(&init, &mine)?;
    let plan = manager::preview(&roots, Action::Install, None)?;
    manager::apply(&roots, plan)?;
    let rt = Runtime::start(roots.clone(), false);
    let initial = rt.initial()?;
    assert!(initial.layout.is_some(), "{:?}", initial.diagnostics);
    fs::write(&init, original)?;
    rt.submit(Job::Reload)?;
    let held = registry(&rt);
    assert_eq!(held.generation, initial.generation);
    assert_eq!(held.layout, initial.layout);
    assert!(
        held.dashboard_reload_error
            .as_deref()
            .is_some_and(|s| s.contains("missing.lua"))
    );
    let cold = Runtime::start(roots.clone(), false);
    assert!(matches!(cold.initial()?.dashboard, Some(Err(_))));
    assert!(
        Runtime::start(roots, true)
            .initial()?
            .diagnostics
            .is_empty()
    );
    Ok(())
}

// Revoke the sending view from inside its export, after the routing
// script has handed off control and before a pending reply can run.
#[test]
fn connections_drop_replies_from_revoked_views() -> Result<()> {
    use crate::plugins::manager::{self, Action};
    use connections::{Scope, Signal, Window};
    let (_home, roots) = script_profile(
        "require('plug').layout({name='desk',plugin='page.lua',view='home'})",
        &[(
            "plugin/page.lua",
            r#"
            orb.ui.dashboard("home", function()
              orb.export("get", function() revoke() return "private" end)
              return orb.buf.get_or_create("page")
            end)"#,
        )],
    )?;
    let init = roots.config.join("init.lua");
    fs::write(
        &init,
        format!(
            "{}\nrequire('plug').connect({{script='route.lua'}})",
            fs::read_to_string(&init)?
        ),
    )?;
    fs::write(
        roots.config.join("plugin/route.lua"),
        r#"
        orb.on("WindowFocused", function()
           orb.call("desk", "get", {}, function(answer) response = answer end)
        end)
    "#,
    )?;
    manager::apply(&roots, manager::preview(&roots, Action::Install, None)?)?;
    let (tx, rx) = mpsc::sync_channel(8);
    let grants = roots.state.join("approvals.json");
    let mut worker = Worker::new(roots, false, false, tx, CallbackErrors::default());
    worker.reload(&[]);
    assert!(matches!(rx.try_recv()?, Reply::Registry(_)));
    let lua = &worker.callbacks("page.lua")?.plugin.lua;
    let file = grants.clone();
    lua.globals().set(
        "revoke",
        lua.create_function(move |_, ()| fs::write(&file, "[]").map_err(mlua::Error::external))?,
    )?;
    worker.dispatch(Job::Window(ROUTE, "desk".into()));
    let Reply::Dashboard(_, panel, _) = rx.try_recv()? else {
        panic!("missing dashboard")
    };
    let scope = Arc::new(Scope::new(
        1,
        "main".into(),
        0,
        vec![Window {
            pane: ROUTE.pane,
            name: "desk".into(),
            panel: Some(panel),
            pinned: false,
            visible: vec![],
        }],
    ));
    worker.dispatch(Job::Connect(scope, vec![Signal::Focus]));
    assert_eq!(fs::read_to_string(grants)?, "[]");
    assert!(matches!(rx.try_recv()?, Reply::Connected(_, _, Some(_))));
    assert!(
        worker
            .callbacks("route.lua")?
            .plugin
            .lua
            .globals()
            .get::<Option<String>>("response")?
            .is_none()
    );
    Ok(())
}
