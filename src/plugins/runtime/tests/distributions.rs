use super::*;

fn snapshot(roots: &Roots, source: &str, file: &str, text: &str) -> Result<store::Entry> {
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
    for named in [false, true] {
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

        let rt = Runtime::start(roots, false);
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
        // The approved plugin is unchanged but its declaring snapshot disappeared.
        fs::remove_file(dist.join("init.lua"))?;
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
