//! Shared disk operations. Preview reads declarations and Git data, never plugin code.
mod effective;
pub mod explain;
mod recovery;
mod tracking;
use super::{
    config::{self, Declarations},
    distribution::{Bootstrap, Discovery, Mode},
    git,
    graph::{self, Graph, Node, Source},
    paths::Roots,
    store::{self, Entry, Lock},
    trust::{self, Identity},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
};
use tempfile::TempDir;

#[derive(Clone, Copy, Debug, Eq, PartialEq, clap::ValueEnum)]
pub enum Action {
    /// Check client paths, declarations and tools.
    Health,
    /// Explain the files, choices and conflicts for NAME without loading it.
    Explain,
    /// Fetch available revisions for review without installing.
    Check,
    /// Review missing plugins and changed declarations.
    Install,
    /// Review installed tracking branches and distributions. Use sync for membership changes.
    Update,
    /// Review returning NAME to its distribution recommendation or declared tracking ref.
    Follow,
    /// Reproduce the exact revisions in plug-lock.json.
    Restore,
    /// Review prior revisions from the previous local lock.
    Rollback,
    /// Show recent revisions and failures.
    Log,
    /// Remove obsolete lock entries and unused managed snapshots.
    Clean,
    /// Review one install, update and clean transaction.
    Sync,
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
    baseline: Option<Box<Declarations>>,
    pub requires_sync: bool,
    discovery: Discovery,
    bootstrap: Option<Bootstrap>,
    approvals: Option<BTreeSet<Identity>>,
    name: Option<String>,
    cursor: Option<usize>,
    old: Lock,
    next: Lock,
    rollback: Option<Lock>,
    staged: BTreeMap<String, TempDir>,
    paths: BTreeMap<String, PathBuf>,
    grants: Vec<Identity>,
    removals: Vec<Entry>,
    _leases: super::leases::Leases,
}

impl Plan {
    pub fn awaiting_fetch(&self) -> bool {
        self.discovery.pending().is_some()
    }

    fn prompt_fetch(&mut self, origin: &str) {
        sanitize(self);
        let source = self.discovery.pending().expect("pending source");
        self.lines.insert(
            0,
            format!(
                "Fetch {source} · {} · no installation until final review",
                git::plain(origin, 512)
            ),
        );
    }

    pub fn needs_confirmation(&self) -> bool {
        self.awaiting_fetch()
            || !self.requires_sync
                && self.action != Action::Check
                && (self.old != self.next
                    || !self.grants.is_empty()
                    || self.discovery.has_staged()
                    || !self.staged.is_empty()
                    || !self.removals.is_empty())
    }

    fn git(&mut self, roots: &Roots, node: &Node, source: &str) -> Result<()> {
        let name = &node.name;
        let old = self.old.plugins.get(name);
        let matching =
            old.filter(|entry| entry.source == source && entry.requested == node.requested);
        let previous = old.and_then(|entry| store::snapshot(roots, entry).ok());
        let installed = matching.and(previous.as_ref());
        let recommendation = self.graph.recommendations.get(name);
        let tracking = tracking::tracks(node);
        let independent =
            self.next.independent.contains(name) && old.is_some_and(|e| e.source == source);
        let preferred = recommendation.filter(|_| !independent);
        let target = match self.action {
            Action::Update | Action::Follow
                if self.name.as_ref().is_some_and(|root| root != name) =>
            {
                // Only change a dependency when its declaration requires it.
                matching.or(preferred)
            }
            Action::Follow => preferred,
            Action::Check | Action::Sync | Action::Update
                if self.name.is_none() && tracking && preferred.is_some() =>
            {
                preferred
            }
            Action::Check if node.pin => matching,
            Action::Check => None,
            Action::Sync if tracking && installed.is_some() => None,
            Action::Install | Action::Sync => matching.or(preferred),
            Action::Update if installed.is_none() && self.baseline.is_some() => {
                matching.or(preferred)
            }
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
            Action::Restore | Action::Rollback => Some(
                self.next
                    .plugins
                    .get(name)
                    .context("missing reviewed revision")?,
            ),
            _ => unreachable!(),
        };
        let cached = if let Some(entry) = target {
            let path = if Some(entry) == old {
                installed.cloned()
            } else {
                store::snapshot(roots, entry).ok()
            };
            if self.recovering() && path.is_none() {
                store::ensure_absent(roots, entry)?;
            }
            path.map(|path| (entry.commit.clone(), path))
        } else {
            None
        };
        let (commit, path) = if let Some(cached) = cached {
            cached
        } else {
            if !self.input.distributions.is_empty() && !self.discovery.can_fetch(source) {
                self.prompt_fetch(&format!("plugin {name} in {}", node.origin.display()));
                return Ok(());
            }
            let scratch = tempfile::tempdir()?;
            let requested = target
                .map(|entry| format!("commit:{}", entry.commit))
                .unwrap_or_else(|| node.requested.clone());
            let resolved = git::stage(source, &requested, scratch.path())?;
            // Git reports lower-case IDs even if a portable lock used capitals.
            let commit = target.map_or(resolved, |entry| entry.commit.clone());
            if matching.is_some_and(|entry| entry.commit == commit)
                && let Some(path) = installed
            {
                (commit, path.clone())
            } else {
                let path = scratch.path().join("tree");
                self.staged.insert(name.clone(), scratch);
                (commit, path)
            }
        };

        self.discovery.review_plugin(name, &path)?;
        if self.recovering() {
            ensure!(
                target.is_some_and(|entry| entry.commit == commit),
                "unexpected recovered revision"
            );
        } else if self.next.independent.contains(name) && !independent {
            self.lines.push(format!(
                "{name} · source replacement ends independent tracking"
            ));
            self.next.set_independent(name, false);
        } else if independent && self.name.as_ref() != Some(name) {
            let mode = if tracking {
                "independent upstream"
            } else {
                "independent tracking paused by pin or fixed ref"
            };
            self.lines.push(format!("  {name} · {mode}"));
        }
        if let Some(advice) = recommendation {
            self.lines.push(format!(
                "  {name} · distribution recommends {}",
                advice.commit
            ));
        }
        let identity = Identity::Git {
            source: source.to_owned(),
            commit: commit.clone(),
        };
        let approved = trust::approved(roots, &identity)?;
        if let Some(scratch) = self.staged.get(name) {
            self.diff.push(format!("{name}  {commit}"));
            self.diff.extend(git::diff(
                scratch.path(),
                previous
                    .as_deref()
                    .filter(|_| approved || !self.recovering()),
                &path,
            )?);
        } else if !approved || previous.as_ref() != Some(&path) {
            // An unapproved cached revision still needs a full code review,
            // even if the portable lock already points at that same tree.
            let temp = tempfile::tempdir()?;
            self.diff.push(format!("{name}  {commit}"));
            self.diff.extend(git::diff(
                temp.path(),
                previous.as_deref().filter(|_| approved),
                &path,
            )?);
        }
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
            self.next.set_independent(name, false);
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

// Inspect PATH without executing a tool, its wrappers or its startup files.
pub fn tools() -> Vec<String> {
    let path = std::env::var_os("PATH");
    [
        (
            "git",
            "install Git to share plugins",
            "check with git version",
        ),
        (
            "lua-language-server",
            "install LuaLS for completion",
            "Lua completion",
        ),
        ("nvim", "use any text editor", "optional editor"),
        (
            "tmux",
            "use a standalone terminal",
            "optional terminal integration",
        ),
    ]
    .map(|(name, remedy, usage)| {
        let found = path.as_ref().is_some_and(|path| {
            std::env::split_paths(path).any(|dir| {
                dir.join(name)
                    .metadata()
                    .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
            })
        });
        if found {
            format!("{name} available · {usage}")
        } else {
            format!("{name} unavailable · {remedy}")
        }
    })
    .into()
}

fn source_status(
    roots: &Roots,
    node: &Node,
    lock: &Lock,
    approvals: &BTreeSet<Identity>,
) -> &'static str {
    let entry = lock.plugins.get(&node.name);
    match &node.source {
        Source::Bundled => "bundled",
        Source::Personal(_) => "personal script · automatic",
        Source::Script { .. } => "distribution script · reviewed",
        Source::Local(_) if entry.is_some() => "replacement pending · :Plug install",
        Source::Local(path) => match trust::local(roots, path) {
            Err(_) => {
                "local source unavailable · restore the directory or fix dir, then :Plug reload"
            }
            Ok(path) => {
                if approvals.contains(&Identity::Local(path)) {
                    "local · approved"
                } else {
                    "local approval required · :Plug install"
                }
            }
        },
        Source::Git(source) => {
            let Some(entry) = entry else {
                return "Git · missing · :Plug install";
            };
            if entry.source != *source || entry.requested != node.requested {
                "Git · replacement pending · :Plug install"
            } else if !approvals.contains(&Identity::Git {
                source: source.clone(),
                commit: entry.commit.clone(),
            }) {
                "Git · approval required · :Plug install"
            } else if !store::directory(roots, entry).is_dir() {
                "Git · missing snapshot · :Plug install"
            } else {
                "Git · approved"
            }
        }
    }
}

pub fn health(roots: &Roots) -> Vec<String> {
    let mut lines = vec![
        format!("Config  {}", roots.config.display()),
        format!("Data    {}", roots.data.display()),
        format!("State   {}", roots.state.display()),
    ];
    lines.extend(tools());
    let lock = store::read(roots).map_err(config::profile_error);
    if let Err(error) = &lock {
        lines.push(format!(
            "Lock error: {error:#} · restore a valid plug-lock.json"
        ));
    }
    let approvals = trust::read(roots);
    if approvals.is_err() {
        lines.push("Cannot read approvals.json · check the file and permissions in State".into());
    }
    match config::read(roots).map_err(config::profile_error) {
        Ok(input) => {
            let graph = graph::resolve(&input);
            if !graph.diagnostics.is_empty() {
                lines.extend(graph.diagnostics);
                lines.push("Fix the reported declarations, then :Plug reload".into());
            }
            if let (Ok(lock), Ok(approvals)) = (lock, approvals) {
                for node in graph.nodes {
                    let state = if !node.enabled {
                        "disabled"
                    } else if node.error.is_some() {
                        "blocked · fix the declaration and :Plug reload"
                    } else {
                        source_status(roots, &node, &lock, &approvals)
                    };
                    lines.push(format!("{} · {state}", node.name));
                }
            }
        }
        Err(error) => {
            let target = if roots.config.join("init.lua").exists() {
                "init.lua or its imports"
            } else {
                "the reported configuration"
            };
            lines.push(format!(
                "Config error: {error:#} · fix {target} and :Plug reload"
            ));
        }
    }
    if !roots.config.join("lua/config").exists() {
        lines.push("Add starter dotfiles with orbmux plug init · :help config".into());
    }
    lines.push("Trace settings with :Plug explain NAME or orbmux plug explain NAME".into());
    lines
        .into_iter()
        .map(|line| git::plain(&line, 1024))
        .collect()
}

pub fn preview(roots: &Roots, action: Action, name: Option<&str>) -> Result<Plan> {
    start(roots, action, name, None)
}

pub fn install_distribution(roots: &Roots, source: &str) -> Result<Plan> {
    start(roots, Action::Install, None, Some(Bootstrap::new(source)?))
}

fn start(
    roots: &Roots,
    action: Action,
    name: Option<&str>,
    bootstrap: Option<Bootstrap>,
) -> Result<Plan> {
    ensure!(
        action != Action::Follow || name.is_some(),
        "Expected orbmux plug follow NAME"
    );
    let input = if let Some(first) = &bootstrap {
        first.input(roots)?
    } else if matches!(action, Action::Log | Action::Health) {
        Declarations::default()
    } else {
        config::personal(roots)?
    };
    let (old, rollback, leases) = if action == Action::Rollback {
        let (old, previous, leases) = store::acquire_recovery(roots)?;
        ensure!(
            name.is_none() || previous.distributions == old.distributions,
            "distribution revisions differ · review the complete selection with :Plug rollback"
        );
        (old, Some(previous), leases)
    } else {
        let (old, leases) = store::acquire(roots)?;
        (old, None, leases)
    };
    let refresh = name.is_none()
        && matches!(action, Action::Check | Action::Update | Action::Sync)
        && (!input.distributions.is_empty() || !old.distributions.is_empty());
    let mode = match action {
        _ if refresh => Mode::Refresh,
        Action::Install | Action::Check | Action::Sync => Mode::Install,
        Action::Restore | Action::Rollback => Mode::Restore,
        _ => Mode::Offline,
    };
    let approvals = (!matches!(action, Action::Health | Action::Log | Action::Reload)
        || !input.distributions.is_empty())
    .then(|| trust::read(roots))
    .transpose()?;
    let mut discovery = Discovery::new(mode, &input);
    let baseline = if refresh {
        let mut installed = input.clone();
        installed.distributions.retain(|d| {
            old.distributions
                .get(&d.source)
                .is_some_and(|e| e.requested == d.requested)
        });
        Discovery::default()
            .expand(roots, &old, &mut installed)
            .context("cannot verify installed distribution · review :Plug install first")?;
        discovery.allow_installed(
            &graph::resolve(&installed),
            &old,
            approvals.as_ref().unwrap(),
        );
        Some(Box::new(installed))
    } else {
        None
    };
    let mut plan = Plan {
        action,
        graph: Graph::default(),
        discovery,
        baseline,
        requires_sync: false,
        bootstrap,
        approvals,
        name: name.map(str::to_owned),
        cursor: None,
        lines: vec![],
        diff: vec![],
        input,
        next: old.clone(),
        rollback,
        old,
        staged: BTreeMap::new(),
        paths: BTreeMap::new(),
        grants: vec![],
        removals: vec![],
        _leases: leases,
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
    advance(roots, plan)
}

// Consent is scoped to this review. A changed profile cancels it before
// contacting any more repositories, even when confirmation came from the UI.
pub fn fetch(roots: &Roots, mut plan: Plan) -> Result<Plan> {
    recheck(roots, &plan)?;
    plan.discovery.authorize()?;
    plan.lines.remove(0);
    advance(roots, plan)
}

fn advance(roots: &Roots, mut plan: Plan) -> Result<Plan> {
    let action = plan.action;
    let target = plan.name.clone();
    let name = target.as_deref();
    if plan.cursor.is_none() {
        let mut input = plan.input.clone();
        if !input.distributions.is_empty() || plan.baseline.is_some() || plan.recovering() {
            if let Err(error) = plan.discovery.expand(
                roots,
                plan.rollback.as_ref().unwrap_or(&plan.old),
                &mut input,
            ) {
                // A failed reload must still let the worker retire revoked identities.
                if action == Action::Reload {
                    plan.lines.push(format!("{error:#}"));
                    return Ok(plan);
                }
                return Err(error);
            }
            if plan.awaiting_fetch() {
                if action == Action::Update {
                    plan.requires_sync = true;
                    plan.lines.push(
                        "New distribution · review the complete change with :Plug sync".into(),
                    );
                    plan.discovery.cancel_pending();
                    return Ok(plan);
                }
                plan.prompt_fetch("nested distribution");
                return Ok(plan);
            }
            if plan.baseline.is_some()
                || matches!(
                    action,
                    Action::Install
                        | Action::Restore
                        | Action::Rollback
                        | Action::Check
                        | Action::Sync
                )
            {
                plan.discovery.review(
                    roots,
                    &mut plan.next,
                    &mut plan.lines,
                    &mut plan.diff,
                    &mut plan.grants,
                )?;
                super::distribution::review_interfaces(&input, &mut plan.lines);
                ensure!(
                    name.is_none() || !plan.needs_confirmation(),
                    "review the complete distribution first with :Plug {}",
                    match action {
                        Action::Rollback => "rollback",
                        Action::Restore => "restore",
                        _ => "install",
                    }
                );
            }
        }
        if let Some(first) = &plan.bootstrap {
            plan.lines
                .push("Create init.lua and lua/plugins/ for personal overrides".into());
            plan.diff
                .extend(first.init.lines().map(|line| format!("+{line}")));
        }
        plan.graph = graph::resolve(&input);
        if let Some(old) = &plan.baseline {
            let prior = graph::resolve(old);
            effective::review(old, &prior, &input, &plan.graph, &mut plan.lines);
            let membership = plan.old.distributions.keys().ne(plan.next.distributions.keys())
                || plan.graph.nodes.iter().any(|n| n.enabled && matches!(&n.source, Source::Git(url)
                    if plan.old.plugins.get(&n.name).is_none_or(|old| &old.source != url || !store::directory(roots, old).is_dir())))
                || prior.nodes.iter().any(|n| matches!(&n.source,Source::Git(_))
                    && !matches!(plan.graph.get(&n.name), Some(Node {source:Source::Git(_),..})))
                || plan.old.plugins.keys().any(|n| plan.graph.get(n).is_none());
            if membership && matches!(action, Action::Check | Action::Update) {
                plan.lines
                    .push("Membership changes require :Plug sync or orbmux plug sync".into());
                plan.requires_sync = action == Action::Update;
            }
        }
    }
    let graph = plan.graph.clone();
    if let Some(reason) = graph.selection_error() {
        // A reload still has to recheck live grants and report recovery.
        // Never propose grants, fetch, or rewrite the lock for this graph,
        // including through a named operation or a clean.
        ensure!(action == Action::Reload, "Blocked: {reason}");
        plan.lines.push(reason.to_owned());
        return Ok(plan);
    }
    let names = if action == Action::Clean {
        if let Some(name) = name {
            ensure!(plan.old.plugins.contains_key(name), "unknown plugin {name}");
        }
        BTreeSet::new()
    } else {
        selected(&graph, name)?
    };
    if name.is_none() && action != Action::Reload {
        ensure!(
            graph.diagnostics.is_empty(),
            "Blocked: {}",
            graph.diagnostics.join(", ")
        );
    }
    if plan.requires_sync {
        sanitize(&mut plan);
        return Ok(plan);
    }
    if plan.cursor.is_none() && plan.recovering() {
        plan.prepare_recovery(&names)?;
    }
    if plan.cursor.is_none() && !plan.prepare_tracking(roots, &names)? {
        sanitize(&mut plan);
        return Ok(plan);
    }
    for (index, node) in graph
        .nodes
        .iter()
        .enumerate()
        .skip(plan.cursor.unwrap_or(0))
    {
        plan.cursor = Some(index);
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
                if matches!(
                    action,
                    Action::Update | Action::Follow | Action::Restore | Action::Rollback
                ) =>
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
        if plan.awaiting_fetch() {
            return Ok(plan);
        }
        if !node.dependencies.is_empty() {
            plan.lines
                .push(format!("  Dependencies: {}", node.dependencies.join(", ")));
        }
    }
    if matches!(action, Action::Clean | Action::Sync) {
        let mut lines = vec![];
        for (plugin, entry) in &plan.old.plugins {
            if graph.get(plugin).is_none() && name.is_none_or(|name| name == plugin) {
                lines.push(format!("  {plugin}  {} {}", entry.source, entry.commit));
                plan.next.plugins.remove(plugin);
                if plan.next.independent.contains(plugin) {
                    lines.push(format!("  {plugin} · to keep this independent plugin, add a personal declaration before removal"));
                    plan.next.set_independent(plugin, false);
                }
            }
        }
        let previous = if plan.old != plan.next {
            plan.old.clone()
        } else {
            store::previous(roots)?.unwrap_or_default()
        };
        if name.is_none() {
            plan.removals = store::unused(roots, &[plan.next.clone(), previous])?;
            for entry in &plan.removals {
                lines.push(format!(
                    "  Snapshot {} {} (if unused)",
                    entry.source, entry.commit
                ));
            }
        }
        if !lines.is_empty() {
            plan.lines.push("Removals".into());
            plan.lines.extend(lines);
        }
    }
    if plan.needs_confirmation()
        && matches!(
            action,
            Action::Update | Action::Follow | Action::Restore | Action::Rollback
        )
    {
        // Git-only operations still validate with the owner's local libraries.
        // Walk dependencies from the candidates so unrelated working copies are untouched.
        let mut required: BTreeSet<_> = plan.paths.keys().cloned().collect();
        for node in graph.nodes.iter().rev() {
            if !required.contains(&node.name) {
                continue;
            }
            required.extend(node.dependencies.clone());
            if let Source::Local(spec) = &node.source {
                let path = trust::local(roots, spec)?;
                ensure!(
                    !plan.old.plugins.contains_key(&node.name)
                        && trust::approved(roots, &Identity::Local(path.clone()))?,
                    "{} requires local approval, use install",
                    node.name
                );
                plan.lines.push(format!(
                    "{}  Local dependency {}",
                    node.name,
                    path.display()
                ));
                plan.paths.insert(node.name.clone(), path);
            }
            ensure!(
                plan.paths.contains_key(&node.name),
                "missing dependency {}, use install",
                node.name
            );
        }
    }
    if plan.needs_confirmation() {
        plan.lines.insert(
            0,
            "Access to thread summaries and panels. Commands and prefix keys can open threads, the empty composer or a read-only team preview. Events span visible panes. Pickers see workspace names and input in their own prompt. Tab pickers can list open tabs and switch to your selection. Status lines receive per-pane counts and width."
                .into(),
        );
    }
    sanitize(&mut plan);
    Ok(plan)
}

fn sanitize(plan: &mut Plan) {
    for line in &mut plan.lines {
        // A valid source and ref may already exceed 6 KiB together.
        // Leave room for publisher, plugin, selector and exact commit.
        *line = git::plain(line, 10 * 1024);
    }
}

fn recheck(roots: &Roots, plan: &Plan) -> Result<()> {
    ensure!(store::read(roots)? == plan.old, "stale plan: lock changed");
    if plan.rollback.is_some() {
        ensure!(
            store::previous(roots)? == plan.rollback,
            "stale plan: previous lock changed"
        );
    }
    if let Some(first) = &plan.bootstrap {
        first.check(roots)?;
    } else {
        ensure!(
            config::personal(roots).context("stale plan: invalid configuration")? == plan.input,
            "stale plan: configuration changed"
        );
    }
    if let Some(approvals) = &plan.approvals {
        ensure!(
            &trust::read(roots)? == approvals,
            "stale plan: approvals changed"
        );
    }
    if let Some(baseline) = &plan.baseline {
        for (source, identity) in &baseline.reviewed {
            if let Identity::Distribution { hash, .. } = identity {
                ensure!(
                    store::verified_digest(roots, &plan.old.distributions[source])? == *hash,
                    "stale plan: installed distribution changed"
                );
            }
        }
    }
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
    ensure!(
        !plan.awaiting_fetch() && plan.needs_confirmation(),
        "nothing to apply"
    );
    if let Some(first) = &plan.bootstrap {
        first.check(roots)?;
    }
    let _writer = store::writer(roots)?;
    recheck(roots, &plan)?;
    // Reload grants local checkouts only. The client handles failed groups
    // independently and can retain the previous working registrations.
    plan.discovery.verify(roots)?;
    if !plan.input.distributions.is_empty() && plan.action != Action::Reload {
        // Rebuild using only the reviewed inputs. All reachable repositories
        // are already present and verified, so moving tips cannot enter here.
        let mut input = plan.input.clone();
        plan.discovery.expand(
            roots,
            plan.rollback.as_ref().unwrap_or(&plan.old),
            &mut input,
        )?;
        let graph = graph::resolve(&input);
        ensure!(
            graph.selection_error().is_none()
                && graph.nodes == plan.graph.nodes
                && graph.reviewed == plan.graph.reviewed
                && graph.distributions == plan.graph.distributions
                && graph.recommendations == plan.graph.recommendations,
            "stale plan: distribution graph changed"
        );
    }
    if plan.action != Action::Reload {
        for (name, path) in &mut plan.paths {
            if let Some(entry) = plan.next.plugins.get(name) {
                *path = if let Some(scratch) = plan.staged.get(name) {
                    store::materialize(roots, entry, scratch.path())?
                } else {
                    store::snapshot(roots, entry)?
                };
                plan.discovery.check_plugin(name, path)?;
            }
        }
        let scripts = plan.name.is_none()
            && matches!(
                plan.action,
                Action::Install
                    | Action::Sync
                    | Action::Restore
                    | Action::Update
                    | Action::Rollback
            );
        super::runtime::validate(roots, &plan.next, &plan.graph, &plan.paths, scripts)
            .context("plugin validation failed (retry a subset by name)")?;
        recheck(roots, &plan)?;
    }
    let result = store::publish_checked(
        roots,
        &plan.old,
        &plan.next,
        &plan.grants,
        plan.bootstrap.as_ref().map(|first| first.init.as_str()),
        plan.approvals.as_ref(),
        plan.rollback.as_ref(),
    );
    if let Some(first) = &plan.bootstrap {
        result.with_context(|| first.hint())?;
    } else {
        result?;
    }
    for (source, entry) in &plan.next.distributions {
        if plan.old.distributions.get(source) != Some(entry) {
            store::log(
                roots,
                &format!("{:?} distribution {source} {}", plan.action, entry.commit),
            );
        }
    }
    for source in plan.old.distributions.keys() {
        if !plan.next.distributions.contains_key(source) {
            store::log(
                roots,
                &format!("{:?} distribution {source} removed", plan.action),
            );
        }
    }
    for (name, entry) in &plan.next.plugins {
        let old = plan.old.plugins.get(name);
        let independent = plan.next.independent.contains(name);
        if independent != plan.old.independent.contains(name) {
            let mode = if independent { "independent" } else { "follow" };
            store::log(
                roots,
                &format!("{:?} {name} {mode} {}", plan.action, entry.commit),
            );
        }
        if old != Some(entry) || plan.staged.contains_key(name) {
            let from = old.map(|e| e.commit.as_str()).unwrap_or("missing");
            store::log(
                roots,
                &format!("{:?} {name} {from} -> {}", plan.action, entry.commit),
            );
        }
    }
    for (name, entry) in &plan.old.plugins {
        if !plan.next.plugins.contains_key(name) {
            store::log(
                roots,
                &format!("{:?} {name} removed {}", plan.action, entry.commit),
            );
        }
    }
    if !plan.removals.is_empty() {
        let previous = store::previous(roots)?.unwrap_or_default();
        let removed = store::collect(roots, &[plan.next.clone(), previous], &plan.removals)
            .context("lock published, snapshot cleanup failed")?;
        store::log(
            roots,
            &format!("Clean removed {} unused snapshots", removed.len()),
        );
    }
    Ok(plan.next)
}
