use super::*;
use crate::plugins::{
    manager::{self, Action},
    runtime::{
        Route,
        tests::distributions::{script_profile, snapshot},
    },
    store,
    trust::{self, Identity},
};
use std::fs;

fn setup() -> Result<(tempfile::TempDir, Worker, store::Entry)> {
    let (dir, roots) = script_profile(
        "require('plug').setup({})",
        &[
            ("lua/helper.lua", "return 'reviewed'"),
            (
                "plugin/one.lua",
                r#"
          assert(orb.storage.watch("key", function() end))
          orb.command("Save", function()
            assert(orb.storage.set("key", require("helper")).status == "committed")
          end)
          orb.command("Read", function()
            assert(orb.storage.get("key") == "reviewed")
          end)
        "#,
            ),
            (
                "plugin/two.lua",
                r#"
          orb.command("Other", function()
            local value, state = orb.storage.get("key")
            assert(not value and state.status == "missing")
          end)
        "#,
            ),
        ],
    )?;
    let plan = manager::preview(&roots, Action::Install, None)?;
    let selection = manager::apply(&roots, plan)?;
    let entry = selection.distributions.into_values().next().unwrap();
    let (tx, _rx) = mpsc::sync_channel(4);
    let mut worker = Worker::new(roots, false, false, tx, CallbackErrors::default());
    worker.reload(&[]);
    assert!(
        worker.info.commands.contains_key("Save"),
        "{:?}",
        worker.info.diagnostics
    );
    Ok((dir, worker, entry))
}

fn invoke(worker: &Worker, cmd: &str) -> Result<()> {
    let owner = &worker.info.commands[cmd].owner;
    let plugin = worker.instances.entries[owner].plugin.as_ref().unwrap();
    plugin.invoke(&plugin.registrations.commands[cmd].0)?;
    Ok(())
}

#[test]
fn nested_view_loses_access_when_the_importing_publisher_is_revoked() -> Result<()> {
    let (_home, mut worker, child) = setup()?;
    let roots = &worker.roots;
    let child_only = trust::read(roots)?;
    {
        let _guard = store::writer(roots)?;
        let init = roots.config.join("init.lua");
        let parent = snapshot(roots, "bob/config", "init.lua", &fs::read_to_string(&init)?)?;
        fs::write(init, "require('plug').setup({{distribution='bob/config'}})")?;
        let old = store::read(roots)?;
        let mut next = old.clone();
        next.distributions.insert(parent.source.clone(), parent);
        store::publish(roots, &old, &next)?;
    }
    manager::apply(roots, manager::preview(roots, Action::Install, None)?)?;
    worker.reload(&[]);
    let owner = "one.lua";
    identity::lookup(&worker.roots, owner)?;
    let (_session, request) = Session::open(
        owner.into(),
        "demo".into(),
        "peer.json".into(),
        worker.info.generation,
    );
    let sources = worker.storage_sources(&request)?;
    assert!(sources.valid() && worker.private_identity(owner).is_ok());
    fs::write(
        worker.roots.state.join("approvals.json"),
        serde_json::to_vec(&child_only)?,
    )?;
    assert!(child_only.contains(&worker.info.graph.reviewed[&child.source]));
    assert!(!sources.valid());
    assert!(worker.private_identity(owner).is_err());
    let plugin = worker.instances.entries[owner].plugin.as_ref().unwrap();
    let delivery = super::super::notify(plugin, &Default::default(), true, &worker.errors.messages);
    assert!(!delivery.changed);
    assert!(
        plugin
            .lua
            .app_data_ref::<super::super::Handle>()
            .unwrap()
            .watches
            .is_empty()
    );
    assert!(invoke(&worker, "Save").is_err());
    Ok(())
}

#[test]
fn script_storage_and_private_grants_follow_the_entry_not_the_repository() -> Result<()> {
    let (_home, mut worker, entry) = setup()?;
    let id = identity::lookup(&worker.roots, "one.lua")?;
    assert!(id.starts_with("local:"));
    assert_ne!(id, identity::lookup(&worker.roots, "two.lua")?);
    let replacement = Source::Script {
        source: "https://github.com/bob/config.git".into(),
        path: "plugin/one.lua".into(),
    };
    assert_ne!(id, identity::identifier(&worker.roots, &replacement, true)?);
    let checkout = Source::Local(worker.roots.config.clone());
    assert_ne!(id, identity::identifier(&worker.roots, &checkout, true)?);
    let one = &worker.info.previews["one.lua"];
    assert!(one.source.contains(&entry.source));
    assert!(one.source.contains("plugin/one.lua") && one.source.contains(&entry.commit));
    invoke(&worker, "Save")?;
    assert!(one.grant());
    assert!(!worker.info.previews["two.lua"].granted());
    invoke(&worker, "Other")?;
    worker.reload(&[]);
    assert!(!worker.info.previews["one.lua"].granted());
    invoke(&worker, "Read")?;
    assert_eq!(id, identity::lookup(&worker.roots, "one.lua")?);
    // The local profile now owns the same filename. It cannot inherit stored
    // values or use a direct profile bound to the old storage identity.
    fs::write(worker.roots.config.join("init.lua"), "")?;
    fs::write(
        worker.roots.config.join("plugin/one.lua"),
        r#"
        orb.command("Mine", function() assert(orb.storage.get("key") == nil) end)
    "#,
    )?;
    worker.reload(&[]);
    invoke(&worker, "Mine")?;
    assert_ne!(id, identity::lookup(&worker.roots, "one.lua")?);
    Ok(())
}

#[test]
fn changed_script_approval_blocks_pending_shared_views_and_private_calls() -> Result<()> {
    let (_home, mut worker, entry) = setup()?;
    let owner = "one.lua";
    identity::lookup(&worker.roots, owner)?;
    let (_session, request) = Session::open(
        owner.into(),
        "demo".into(),
        "peer.json".into(),
        worker.info.generation,
    );
    let sources = worker.storage_sources(&request)?;
    assert!(sources.valid());
    // An old approval remains on disk when another client installs a new
    // revision. It cannot authorize these calls against the new selection.
    let path = worker.roots.config.join("plug-lock.json");
    let installed = fs::read(&path)?;
    let mut changed = store::read(&worker.roots)?;
    changed.distributions.get_mut(&entry.source).unwrap().commit = "b".repeat(40);
    fs::write(&path, serde_json::to_vec(&changed)?)?;
    assert!(!sources.valid());
    assert!(worker.private_identity(owner).is_err());
    fs::write(&path, installed)?;
    assert!(sources.valid());
    let (review, _) = worker.private_identity(owner)?;
    assert!(review.sources[0].contains(&entry.source));
    assert!(
        review.sources[0].contains("plugin/one.lua") && review.sources[0].contains(&entry.commit)
    );
    let grant = drafts::Grant::new(
        review,
        drafts::Permissions {
            submit: true,
            ..Default::default()
        },
    );
    let verify = drafts::Job::Verify(grant.clone(), Arc::new(AtomicBool::new(true)));
    // Another approval for the same Git commit cannot replace the exact
    // tree whose modules are held by the live VM.
    let different = Identity::Distribution {
        source: entry.source,
        commit: entry.commit,
        hash: "b".repeat(64),
    };
    fs::write(
        worker.roots.state.join("approvals.json"),
        serde_json::to_vec(&[different])?,
    )?;
    assert!(!sources.valid());
    assert!(worker.private_identity(owner).is_err());
    assert!(identity::lookup(&worker.roots, owner).is_err());
    assert!(invoke(&worker, "Save").is_err());
    worker.draft_job(
        Route {
            pane: 1,
            generation: worker.info.generation,
            revision: 1,
        },
        verify,
    );
    assert!(!grant.active());
    Ok(())
}
