//! Shared disk operations. Preview reads declarations and Git data, never plugin code.
use super::{
    config::{self, Declarations},
    git,
    graph::{self, Graph, Node, Source},
    paths::Roots,
    store::{self, Entry, Lock},
    trust::{self, Identity},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    process::Command,
};
use tempfile::TempDir;

#[derive(Clone, Copy, Debug, Eq, PartialEq, clap::ValueEnum)]
pub enum Action {
    /// Check client paths, declarations and tools.
    Health,
    /// Fetch available revisions for review without installing.
    Check,
    /// Review missing plugins and changed declarations.
    Install,
    /// Advance installed tracking branches.
    Update,
    /// Reproduce the exact revisions in plug-lock.json.
    Restore,
    /// Review prior revisions from the previous local lock.
    Rollback,
    /// Show recent revisions and failures.
    Log,
    /// Review local directories for the running client.
    #[value(skip)]
    Reload,
}

#[derive(Debug)]
pub struct Plan {
    pub action: Action,
    pub graph: Graph,
    pub lines: Vec<String>,
    pub diff: Vec<String>,
    input: Declarations,
    old: Lock,
    next: Lock,
    rollback: Option<Lock>,
    staged: BTreeMap<String, TempDir>,
    paths: BTreeMap<String, PathBuf>,
    grants: Vec<Identity>,
}

impl Plan {
    pub fn needs_confirmation(&self) -> bool {
        self.action != Action::Check
            && (self.old != self.next || !self.grants.is_empty() || !self.staged.is_empty())
    }

    fn git(&mut self, roots: &Roots, node: &Node, source: &str) -> Result<()> {
        let name = &node.name;
        let old = self.old.plugins.get(name);
        let matching =
            old.filter(|entry| entry.source == source && entry.requested == node.requested);
        let installed = matching.and_then(|entry| store::snapshot(roots, entry).ok());
        let tracking =
            !node.pin && (node.requested == "HEAD" || node.requested.starts_with("branch:"));
        let target = match self.action {
            Action::Check => None,
            Action::Install => matching,
            Action::Update if installed.is_none() => {
                let reason = if old.is_some() && matching.is_none() {
                    "Replacement pending"
                } else {
                    "Missing"
                };
                self.lines.push(format!("{name}  {reason} (use install)"));
                return Ok(());
            }
            Action::Update if tracking => None,
            Action::Update => matching,
            Action::Restore => {
                ensure!(old.is_some(), "missing lock entry for {name}");
                Some(matching.context("source or requested ref mismatch")?)
            }
            Action::Rollback => {
                let previous = self
                    .rollback
                    .as_ref()
                    .and_then(|lock| lock.plugins.get(name));
                let Some(entry) = previous else {
                    self.lines.push(format!("{name}  No prior revision"));
                    return Ok(());
                };
                ensure!(
                    entry.source == source && entry.requested == node.requested,
                    "previous source or requested ref mismatch"
                );
                Some(entry)
            }
            _ => unreachable!(),
        };
        let previous = old.and_then(|entry| store::snapshot(roots, entry).ok());
        let (commit, path) = if let Some(entry) = target
            && let Ok(path) = store::snapshot(roots, entry)
        {
            if old != Some(entry) {
                let temp = tempfile::tempdir()?;
                self.diff
                    .extend(git::diff(temp.path(), previous.as_deref(), &path)?);
            }
            (entry.commit.clone(), path)
        } else {
            let scratch = tempfile::tempdir()?;
            let requested = target
                .map(|entry| format!("commit:{}", entry.commit))
                .unwrap_or_else(|| node.requested.clone());
            let commit = git::stage(source, &requested, scratch.path())?;
            if matching.is_some_and(|entry| entry.commit == commit)
                && let Some(path) = installed
            {
                (commit, path)
            } else {
                let path = scratch.path().join("tree");
                self.diff.push(format!("{name}  {commit}"));
                self.diff
                    .extend(git::diff(scratch.path(), previous.as_deref(), &path)?);
                self.staged.insert(name.clone(), scratch);
                (commit, path)
            }
        };

        let identity = Identity::Git {
            source: source.to_owned(),
            commit: commit.clone(),
        };
        let approved = trust::approved(roots, &identity)?;
        let state = match old {
            None => "Missing",
            Some(_) if matching.is_none() => "Replacement pending",
            Some(entry) if entry.commit != commit && node.requested.starts_with("tag:") => {
                "Tag moved"
            }
            Some(entry) if entry.commit != commit => "Update available",
            Some(_) if !approved => "Approval required",
            Some(_) => "Unchanged",
        };
        self.lines.push(format!("{name}  {state}"));
        if let Some(entry) = old
            && (matching.is_none() || entry.commit != commit)
        {
            self.lines.push(format!(
                "  From {} {} {}",
                entry.source, entry.requested, entry.commit
            ));
        }
        self.lines
            .push(format!("  {source} {} {commit}", node.requested));
        if !approved {
            self.grants.push(identity);
        }
        self.next.plugins.insert(
            name.clone(),
            Entry {
                source: source.to_owned(),
                requested: node.requested.clone(),
                commit,
            },
        );
        self.paths.insert(name.clone(), path);
        Ok(())
    }

    fn local(&mut self, roots: &Roots, name: &str, path: &std::path::Path) -> Result<()> {
        let path = trust::local(roots, path)?;
        let identity = Identity::Local(path.clone());
        let approved = trust::approved(roots, &identity)?;
        if let Some(old) = self.old.plugins.get(name) {
            self.lines.push(format!("{name}  Replacement pending"));
            self.lines.push(format!(
                "  From {} {} {}",
                old.source, old.requested, old.commit
            ));
            if self.action == Action::Reload {
                self.lines
                    .push("  Use install to accept this replacement".into());
                return Ok(());
            }
            self.next.plugins.remove(name);
        }
        if !approved {
            self.grants.push(identity);
        }
        self.lines.push(format!(
            "{name}  Local {} (edits run on reload)",
            path.display()
        ));
        self.paths.insert(name.to_owned(), path);
        Ok(())
    }
}

fn selected(graph: &Graph, name: Option<&str>) -> Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    if let Some(name) = name {
        ensure!(graph.get(name).is_some(), "unknown plugin {name}");
        names.insert(name.to_owned());
    }
    for node in graph.nodes.iter().rev() {
        if (name.is_none() && node.top_level) || names.contains(&node.name) {
            names.insert(node.name.clone());
            if node.enabled && node.error.is_none() {
                names.extend(node.dependencies.clone());
            }
        }
    }
    Ok(names)
}

pub fn health(roots: &Roots) -> Vec<String> {
    let mut lines = vec![
        format!("Config  {}", roots.config.display()),
        format!("Data    {}", roots.data.display()),
        format!("State   {}", roots.state.display()),
    ];
    lines.push(match Command::new("git").arg("--version").output() {
        Ok(out) if out.status.success() => git::plain(&String::from_utf8_lossy(&out.stdout), 128),
        _ => "git unavailable".into(),
    });
    match config::read(roots) {
        Ok(input) => lines.extend(graph::resolve(&input).diagnostics),
        Err(error) => lines.push(format!("Config error: {error:#}")),
    }
    if let Err(error) = store::read(roots) {
        lines.push(format!("Lock error: {error:#}"));
    }
    lines
        .into_iter()
        .map(|line| git::plain(&line, 1024))
        .collect()
}

pub fn preview(roots: &Roots, action: Action, name: Option<&str>) -> Result<Plan> {
    let input = if action == Action::Log {
        Declarations::default()
    } else {
        config::read(roots)?
    };
    let graph = graph::resolve(&input);
    let old = store::read(roots)?;
    let mut plan = Plan {
        action,
        graph: graph.clone(),
        lines: vec![],
        diff: vec![],
        input,
        next: old.clone(),
        rollback: if action == Action::Rollback {
            Some(store::previous(roots)?.context("no recoverable previous lock")?)
        } else {
            None
        },
        old,
        staged: BTreeMap::new(),
        paths: BTreeMap::new(),
        grants: vec![],
    };
    if action == Action::Log {
        if store::previous(roots)?.is_some() {
            plan.lines.push(
                "Review the previous lock with :Plug rollback or orbmux plug rollback".into(),
            );
        }
        plan.lines.extend(
            store::recent(roots)?
                .into_iter()
                .filter(|line| name.is_none_or(|name| line.contains(name))),
        );
        return Ok(plan);
    }
    if action == Action::Health {
        plan.lines = health(roots);
        return Ok(plan);
    }
    let names = selected(&graph, name)?;
    if name.is_none() && action != Action::Reload {
        ensure!(
            graph.diagnostics.is_empty(),
            "Blocked: {}",
            graph.diagnostics.join(", ")
        );
    }
    for node in &graph.nodes {
        if !names.contains(&node.name) {
            continue;
        }
        if !node.enabled {
            plan.lines.push(format!("{}  Disabled", node.name));
            continue;
        }
        if let Some(reason) = &node.error {
            ensure!(action == Action::Reload, "{} blocked: {reason}", node.name);
            continue;
        }
        match &node.source {
            Source::Git(source) if action != Action::Reload => plan.git(roots, node, source),
            Source::Local(_)
                if matches!(action, Action::Update | Action::Restore | Action::Rollback) =>
            {
                continue;
            }
            Source::Local(path) if action == Action::Reload => {
                if let Err(error) = plan.local(roots, &node.name, path) {
                    plan.lines
                        .push(format!("{} unavailable: {error:#}", node.name));
                }
                Ok(())
            }
            Source::Local(path) => plan.local(roots, &node.name, path),
            _ => continue,
        }
        .with_context(|| format!("reviewing {}", node.name))?;
        if !node.dependencies.is_empty() {
            plan.lines
                .push(format!("  Dependencies: {}", node.dependencies.join(", ")));
        }
    }
    if plan.needs_confirmation() {
        plan.lines.insert(
            0,
            "Access: visible panes and thread summaries, commands, prefix keys, events and panels"
                .into(),
        );
    }
    for line in &mut plan.lines {
        *line = git::plain(line, 2048);
    }
    Ok(plan)
}

fn recheck(roots: &Roots, plan: &Plan) -> Result<()> {
    ensure!(store::read(roots)? == plan.old, "stale plan: lock changed");
    ensure!(
        config::read(roots).context("stale plan: invalid configuration")? == plan.input,
        "stale plan: configuration changed"
    );
    for (name, path) in &plan.paths {
        if let Source::Local(spec) = &plan.graph.get(name).unwrap().source {
            ensure!(
                trust::local(roots, spec)? == *path,
                "stale plan: checkout changed"
            );
        }
    }
    Ok(())
}

pub fn apply(roots: &Roots, plan: Plan) -> Result<Lock> {
    let action = plan.action;
    let result = commit(roots, plan);
    if let Err(error) = &result {
        store::log(roots, &format!("{action:?} failed: {error:#}"));
    }
    result
}

fn commit(roots: &Roots, mut plan: Plan) -> Result<Lock> {
    ensure!(plan.needs_confirmation(), "nothing to apply");
    let _writer = store::writer(roots)?;
    recheck(roots, &plan)?;
    // Reload grants local checkouts only. The client handles failed groups
    // independently and can retain the previous working registrations.
    if plan.action != Action::Reload {
        for (name, path) in &mut plan.paths {
            if let Some(entry) = plan.next.plugins.get(name) {
                *path = if let Some(scratch) = plan.staged.get(name) {
                    store::materialize(roots, entry, scratch.path())?
                } else {
                    store::snapshot(roots, entry)?
                };
            }
        }
        super::runtime::validate(&plan.graph, &plan.paths)
            .context("plugin validation failed (retry a subset by name)")?;
        recheck(roots, &plan)?;
    }
    trust::record(roots, &plan.grants)?;
    store::publish(roots, &plan.old, &plan.next)?;
    for (name, entry) in &plan.next.plugins {
        let old = plan.old.plugins.get(name);
        if old != Some(entry) || plan.staged.contains_key(name) {
            let from = old.map(|e| e.commit.as_str()).unwrap_or("missing");
            store::log(
                roots,
                &format!("{:?} {name} {from} -> {}", plan.action, entry.commit),
            );
        }
    }
    Ok(plan.next)
}
