use super::*;
use crate::plugins::graph;
use std::{fs, os::unix::fs::symlink};

const CONFIG: &str = r#"
    local lib = {dir="lib"}
    local left = {dir="left", dependencies={lib, {dir="base"}}}
    require("plug").setup({
      left,
      {dir="right", dependencies={lib}},
      {dir="above", dependencies={{dir="left"}}},
      {dir="lazy", cmd="Lazy", dependencies={lib}},
      {dir="counter", dependencies={{dir="base"}}},
    })
"#;

fn fixture() -> Result<(tempfile::TempDir, Roots, Registry, Instances)> {
    let dir = tempfile::tempdir()?;
    let roots = Roots {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        state: dir.path().join("state"),
    };
    let mut ids = Vec::new();
    for name in ["lib", "base", "left", "right", "above", "lazy", "counter"] {
        let path = roots.config.join(name);
        fs::create_dir_all(path.join("plugin"))?;
        let code = match name {
            "left" | "right" => "orb.command('Read', function() end, {desc=require('shared')})",
            "counter" => "orb.command('Read', function() end, {desc='counter'})",
            "lazy" => "error('should stay deferred')",
            _ => "",
        };
        fs::write(path.join("plugin/main.lua"), code)?;
        ids.push(Identity::Local(path));
    }
    trust::record(&roots, &ids)?;
    fs::create_dir(roots.config.join("lib/lua"))?;
    fs::write(roots.config.join("lib/lua/shared.lua"), "return 'old'")?;
    fs::write(roots.config.join("init.lua"), CONFIG)?;
    let mut info = Registry {
        graph: graph::resolve(&config::read(&roots)?),
        ..Default::default()
    };
    let (live, failed) =
        Instances::default().prepare(&roots, &mut info, &Leases::default(), &BTreeSet::new());
    assert!(
        failed.is_empty() && info.diagnostics.is_empty(),
        "{:?}",
        info.diagnostics
    );
    live.bindings(&mut info);
    Ok((dir, roots, info, live))
}

fn plugin<'a>(instances: &'a Instances, name: &str) -> &'a Plugin {
    instances.entries[name].plugin.as_ref().unwrap()
}

#[test]
fn personal_disable_skips_inherited_triggers_and_blocked_consumers() -> Result<()> {
    let (home, roots, _, _) = fixture()?;
    let distribution = |name: &str, specs: &str| {
        let paths = Roots {
            config: home.path().join(name),
            ..roots.clone()
        };
        fs::create_dir(&paths.config)?;
        fs::write(
            paths.config.join("init.lua"),
            format!("require('plug').setup({specs})"),
        )?;
        config::read(&paths)
    };
    let alice = distribution(
        "alice",
        "{{'team/cards',cmd='Cards',keys={{'<prefix>C','<cmd>Cards<cr>'}}}}",
    )?;
    let bob = distribution(
        "bob",
        "{{'team/board',cmd='Board',dependencies={'team/cards'}}}",
    )?;
    fs::write(
        roots.config.join("init.lua"),
        "require('plug').setup({{'team/cards',enabled=false},{dir='counter'}})",
    )?;
    let personal = config::read(&roots)?;
    let mut info = Registry {
        graph: graph::compose(&personal, &[&alice, &bob]),
        ..Default::default()
    };
    let (live, failed) =
        Instances::default().prepare(&roots, &mut info, &Leases::default(), &BTreeSet::new());
    live.bindings(&mut info);
    // Neither Git repository is installed. Trying to prepare either would
    // report a missing installation before any command could be registered.
    assert!(
        failed.is_empty() && info.diagnostics.is_empty(),
        "{:?}",
        info.diagnostics
    );
    let blocked = info.graph.get("board").unwrap().error.as_deref().unwrap();
    assert!(blocked.contains("cards is disabled"), "{blocked}");
    assert!(info.deferred.is_empty() && info.keys.is_empty());
    assert_eq!(info.commands.len(), 1);
    assert_eq!(info.commands["Read"].owner, "counter");
    Ok(())
}

#[test]
fn aliases_include_consumers_of_the_same_approved_directory() -> Result<()> {
    let (_dir, roots, _, _) = fixture()?;
    let alias = roots.config.join("alias");
    symlink("lib", &alias)?;
    fs::write(
        roots.config.join("init.lua"),
        CONFIG.replace(
            "dir=\"right\", dependencies={lib}",
            "dir=\"right\", dependencies={{dir=\"alias\"}}",
        ),
    )?;
    let graph = graph::resolve(&config::read(&roots)?);
    fs::remove_file(alias)?;
    let affected = graph.affected_by("lib");
    assert_eq!(affected, graph.affected_by("alias"));
    assert!(affected.contains("right") && affected.contains("above"));
    assert!(!affected.contains("counter") && !affected.contains("base"));
    Ok(())
}

#[test]
fn explicit_deferred_target_is_checked_without_running_its_scripts() -> Result<()> {
    let (_dir, roots, info, mut live) = fixture()?;
    let leases = Leases::default();
    let staged = live.stage_reload(&roots, &info, &leases, "lazy", None)?;
    live.commit_reload(&roots, &info, &leases, staged)?;
    assert!(live.entries["lazy"].plugin.is_none());
    fs::write(roots.config.join("lazy/plugin/main.lua"), "bad syntax!")?;
    assert!(
        live.stage_reload(&roots, &info, &leases, "lazy", None)
            .is_err()
    );
    assert!(live.entries["lazy"].plugin.is_none());
    Ok(())
}

#[test]
fn shared_module_reloads_only_active_consumers_and_preserves_precedence() -> Result<()> {
    let (_dir, roots, mut info, mut live) = fixture()?;
    let leases = Leases::default();
    let before = |name| plugin(&live, name).order;
    let (base, above, counter) = (before("base"), before("above"), before("counter"));
    assert_eq!(info.commands["Read"].owner, "left");
    fs::write(
        roots.config.join("base/plugin/main.lua"),
        "error('unchanged dependency')",
    )?;
    fs::write(roots.config.join("lib/lua/shared.lua"), "return 'new'")?;
    let staged = live.stage_reload(&roots, &info, &leases, "lib", None)?;
    assert_eq!(
        staged
            .entries
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["above", "left", "lib", "right"]
    );
    for name in ["left", "right"] {
        assert_eq!(
            plugin(&staged, name).registrations.commands["Read"].1,
            "new"
        );
        assert_eq!(plugin(&live, name).registrations.commands["Read"].1, "old");
    }
    live.commit_reload(&roots, &info, &leases, staged)?;
    live.bindings(&mut info);
    assert_eq!(info.commands["Read"].owner, "left");
    assert_eq!(info.commands["Read"].desc, "new");
    assert_ne!(plugin(&live, "above").order, above);
    assert_eq!(plugin(&live, "base").order, base);
    assert_eq!(plugin(&live, "counter").order, counter);
    assert!(live.entries["lazy"].plugin.is_none());
    Ok(())
}

#[test]
fn rejected_stage_keeps_all_eligible_instances_and_retries_cleanly() -> Result<()> {
    let (_dir, roots, info, mut live) = fixture()?;
    let leases = Leases::default();
    fs::write(
        roots.config.join("right/plugin/main.lua"),
        "error('broken')",
    )?;
    assert!(
        live.stage_reload(&roots, &info, &leases, "lib", None)
            .is_err()
    );
    assert!(live.revoke_invalid(&roots, &info, &leases).is_empty());
    assert_eq!(
        plugin(&live, "left").registrations.commands["Read"].1,
        "old"
    );
    assert_eq!(
        plugin(&live, "right").registrations.commands["Read"].1,
        "old"
    );
    fs::write(roots.config.join("right/plugin/main.lua"), "")?;
    let staged = live.stage_reload(&roots, &info, &leases, "lib", None)?;
    live.commit_reload(&roots, &info, &leases, staged)?;
    assert!(plugin(&live, "right").registrations.commands.is_empty());
    Ok(())
}

#[test]
fn rejected_candidate_cannot_change_private_review_for_a_shared_dependency() -> Result<()> {
    let (_dir, roots, info, live) = fixture()?;
    let before = live.draft_sources("counter")?.1;
    let module = roots.config.join("base/lua/candidate.lua");
    fs::create_dir(roots.config.join("base/lua"))?;
    fs::write(&module, "return 'new'")?;
    fs::write(
        roots.config.join("left/plugin/main.lua"),
        "assert(require('candidate') == 'new'); error('failed after require')",
    )?;
    let failure = live.stage_reload(&roots, &info, &Leases::default(), "left", None);
    let error = failure.err().context("unexpected successful stage")?;
    assert!(
        format!("{error:#}").contains("failed after require"),
        "{error:#}"
    );
    fs::remove_file(module)?;
    assert_eq!(live.draft_sources("counter")?.1, before);
    Ok(())
}

#[test]
fn committed_candidate_tracks_dependency_reads_during_and_after_staging() -> Result<()> {
    let (_dir, roots, info, mut live) = fixture()?;
    let leases = Leases::default();
    let early = roots.config.join("base/lua/early.lua");
    let late = roots.config.join("base/lua/late.lua");
    fs::create_dir(roots.config.join("base/lua"))?;
    fs::write(&early, "return 1")?;
    fs::write(&late, "return 2")?;
    fs::write(
        roots.config.join("left/plugin/main.lua"),
        "assert(require('early') == 1); orb.command('Late', function() assert(require('late') == 2) end)",
    )?;
    let staged = live.stage_reload(&roots, &info, &leases, "left", None)?;
    live.commit_reload(&roots, &info, &leases, staged)?;
    let owner = plugin(&live, "left");
    owner.invoke(&owner.registrations.commands["Late"].0)?;
    live.draft_sources("left")?;
    for path in [early, late] {
        let original = fs::read(&path)?;
        fs::remove_file(&path)?;
        assert!(live.draft_sources("left").is_err(), "{}", path.display());
        fs::write(path, original)?;
    }
    Ok(())
}

#[test]
fn changed_dependency_requires_a_full_review_before_commit() -> Result<()> {
    let (_dir, roots, info, mut live) = fixture()?;
    let leases = Leases::default();
    let staged = live.stage_reload(&roots, &info, &leases, "lib", None)?;
    fs::write(
        roots.config.join("init.lua"),
        CONFIG.replace("dir=\"right\", dependencies={lib}", "dir=\"right\""),
    )?;
    assert!(live.commit_reload(&roots, &info, &leases, staged).is_err());
    assert!(
        live.stage_reload(&roots, &info, &leases, "lib", None)
            .is_err()
    );
    Ok(())
}

#[test]
fn missing_unchanged_dependency_is_not_retained_during_rollback() -> Result<()> {
    let (_dir, roots, info, mut live) = fixture()?;
    let leases = Leases::default();
    live.entries.remove("base");
    assert!(
        live.stage_reload(&roots, &info, &leases, "lib", None)
            .is_err()
    );
    let retired = live.revoke_invalid(&roots, &info, &leases);
    assert!(retired.contains("left") && retired.contains("above") && retired.contains("counter"));
    assert!(!retired.contains("lib") && !retired.contains("right"));
    Ok(())
}

#[test]
fn approval_loss_and_replaced_roots_revoke_all_consumers_even_after_staging() -> Result<()> {
    for replacement in ["revoked", "symlink", "directory"] {
        let (_dir, roots, info, mut live) = fixture()?;
        let leases = Leases::default();
        let staged = live.stage_reload(&roots, &info, &leases, "lib", None)?;
        let lib = roots.config.join("lib");
        match replacement {
            "revoked" => {
                fs::remove_file(roots.state.join("approvals.json"))?;
                let keep = live
                    .entries
                    .values()
                    .filter(|e| e.node.name != "lib")
                    .map(|e| Identity::Local(e.root.path.clone()))
                    .collect::<Vec<_>>();
                trust::record(&roots, &keep)?;
            }
            "symlink" => {
                fs::rename(&lib, roots.config.join("old"))?;
                symlink("counter", &lib)?;
            }
            _ => {
                fs::rename(&lib, roots.config.join("old"))?;
                fs::create_dir(&lib)?;
            }
        }
        assert!(
            live.commit_reload(&roots, &info, &leases, staged).is_err(),
            "{replacement}"
        );
        let retired = live.revoke_invalid(&roots, &info, &leases);
        assert_eq!(retired, info.graph.affected_by("lib"), "{replacement}");
        assert_eq!(
            live.entries.keys().map(String::as_str).collect::<Vec<_>>(),
            ["base", "counter"]
        );
    }
    Ok(())
}

#[test]
fn watched_edit_cannot_publish_after_a_newer_save_or_retarget() -> Result<()> {
    let (_dir, roots, mut info, mut live) = fixture()?;
    let leases = Leases::default();
    info.watching.insert("lib".into());
    let module = roots.config.join("lib/lua/shared.lua");
    let old = plugin(&live, "left").order;
    let version = live.entries["lib"].watched_source(&roots)?.1;
    let staged = live.stage_reload(&roots, &info, &leases, "lib", None)?;
    fs::write(&module, "return 'new'")?;
    assert!(live.commit_reload(&roots, &info, &leases, staged).is_err());
    assert_eq!(plugin(&live, "left").order, old);
    assert_ne!(version, live.entries["lib"].watched_source(&roots)?.1);
    let repaired = live.stage_reload(&roots, &info, &leases, "lib", None)?;
    live.commit_reload(&roots, &info, &leases, repaired)?;
    assert_ne!(plugin(&live, "left").order, old);
    assert_eq!(
        plugin(&live, "left").registrations.commands["Read"].1,
        "new"
    );
    let staged = live.stage_reload(&roots, &info, &leases, "lib", None)?;
    fs::rename(roots.config.join("lib"), roots.config.join("former-lib"))?;
    fs::create_dir(roots.config.join("lib"))?;
    assert!(live.commit_reload(&roots, &info, &leases, staged).is_err());
    Ok(())
}
