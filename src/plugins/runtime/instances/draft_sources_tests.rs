use super::*;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use tempfile::tempdir;

fn local(path: &Path, name: &str) -> Instance {
    let source = if name.ends_with(".lua") {
        Source::Personal(path.join("plugin").join(name))
    } else {
        Source::Local(path.to_owned())
    };
    let node = Node::new(name.into(), source, path.join("init.lua"));
    Instance::new(&node, SourceRoot::local(path.to_owned()))
}

#[test]
fn draft_sources_freeze_only_the_loaded_personal_entry_and_its_modules() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("plugin"))?;
    fs::create_dir(root.join("lua"))?;
    let script = root.join("plugin/mine.lua");
    let other = root.join("plugin/other.lua");
    let helper = root.join("lua/helper.lua");
    fs::write(
        &script,
        "orb.command('Check', function() assert(require('helper') == 'reviewed') end)",
    )?;
    fs::write(&other, "error('not this plugin')")?;
    fs::write(&helper, "return 'reviewed'")?;
    let mut group = Instances::default();
    group
        .entries
        .insert("mine.lua".into(), local(root, "mine.lua"));
    assert!(group.draft_sources("mine.lua").is_err());
    group.activate("mine.lua")?;
    let (frozen, labels) = group.draft_sources("mine.lua")?;
    assert_eq!(labels.len(), 1);
    assert!(labels[0].contains("mine.lua") && labels[0].contains("sha256"));
    fs::write(other, "error('changed unrelated plugin')")?;
    assert_eq!(labels, group.draft_sources("mine.lua")?.1);
    fs::write(&helper, "return 'replaced'")?;
    assert_ne!(labels, group.draft_sources("mine.lua")?.1);
    fs::write(script, "error('replaced script')")?;
    assert!(group.draft_sources("mine.lua").is_err());
    let plugin = Plugin::load(&group.entries["mine.lua"].node, frozen, 1)?;
    plugin.invoke(&plugin.registrations.commands["Check"].0)?;
    Ok(())
}

#[test]
fn draft_sources_review_dependencies_and_detect_changed_loaded_modules() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path().join("owner");
    let dep = dir.path().join("dep");
    fs::create_dir_all(root.join("plugin"))?;
    fs::create_dir_all(dep.join("lua/util"))?;
    fs::write(root.join("plugin/init.lua"), "assert(require('util') == 1)")?;
    let module = dep.join("lua/util/init.lua");
    fs::write(&module, "return 1")?;
    let mut owner = local(&root, "owner");
    owner.node.dependencies.push("dep".into());
    let mut group = Instances::default();
    group.entries.insert("owner".into(), owner);
    group.entries.insert("dep".into(), local(&dep, "dep"));
    group.activate("owner")?;
    let (frozen, labels) = group.draft_sources("owner")?;
    assert_eq!(frozen.len(), 2);
    assert_eq!(labels.len(), 2);
    assert!(labels[0].contains("owner") && labels[1].contains("dep"));
    fs::write(&module, "return 2")?;
    assert!(group.draft_sources("owner").is_err());
    Plugin::load(&group.entries["owner"].node, frozen, 1)?;
    fs::write(&module, "return 1")?;
    group.entries.remove("dep");
    assert!(group.draft_sources("owner").is_err());
    Ok(())
}

#[test]
fn draft_sources_reject_added_scripts_escaped_links_and_oversized_trees() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("plugin"))?;
    fs::create_dir(root.join("lua"))?;
    fs::write(root.join("plugin/start.lua"), "return 1")?;
    let mut group = Instances::default();
    group.entries.insert("mine".into(), local(root, "mine"));
    group.activate("mine")?;
    let extra = root.join("plugin/added.lua");
    fs::write(&extra, "return 2")?;
    assert!(group.draft_sources("mine").is_err());
    fs::remove_file(extra)?;
    let link = root.join("lua/unsafe");
    symlink("..", &link)?;
    assert!(group.draft_sources("mine").is_err());
    fs::remove_file(link)?;
    fs::File::create(root.join("lua/big.lua"))?.set_len(16 * 1024 * 1024)?;
    assert!(group.draft_sources("mine").is_err());
    Ok(())
}

use crate::plugins::runtime::tests::git_fixture;

#[test]
fn draft_sources_bind_managed_code_to_the_verified_commit() -> Result<()> {
    let dir = tempdir()?;
    let roots = Roots {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        state: dir.path().join("state"),
    };
    let repo = git_fixture::Repo::new();
    let commit = repo.commit("plugin/check.lua", "orb.command('Check', function() end)");
    let entry = store::Entry {
        source: repo.source().into(),
        requested: "HEAD".into(),
        commit: commit.clone(),
    };
    crate::plugins::git::export(repo.path(), &commit, &repo.path().join("tree"))?;
    let _writer = store::writer(&roots)?;
    let tree = store::materialize(&roots, &entry, repo.path())?;
    let node = Node::new(
        "managed".into(),
        Source::Git(entry.source.clone()),
        roots.config.join("init.lua"),
    );
    let root = SourceRoot::snapshot(&roots, &entry)?;
    let mut group = Instances::default();
    group
        .entries
        .insert("managed".into(), Instance::new(&node, root));
    group.activate("managed")?;
    assert_eq!(group.entries["managed"].commit(), Some(commit.as_str()));
    fs::write(tree.join("plugin/check.lua"), "error('new bytes')")?;
    let (review, labels) = group.draft_sources("managed")?;
    assert_eq!(labels, [format!("managed · {} · {commit}", repo.source())]);
    assert!(
        Plugin::load(&node, review, 1)?
            .registrations
            .commands
            .contains_key("Check")
    );
    Ok(())
}
