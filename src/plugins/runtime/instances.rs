//! Build complete replacement groups before dropping their old callbacks.
use super::{
    Action, Binding, CallbackErrors, Callbacks, Graph, Identity, Leases, Node, Registry, Roots,
    Source, api::Plugin, buffers, config, lua, plain, source::SourceRoot, store, trust,
};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
};

mod reload;

// Only an explicit playground session constructs the second variant.
// The optional script narrows the checkout to one entry point and lua/.
#[derive(Clone)]
enum Origin {
    Profile,
    Playground {
        script: Option<PathBuf>,
        fixture_previews: bool,
    },
}

pub(super) struct Instance {
    pub node: Node,
    pub(super) storage: super::storage::Store,
    storage_views: Vec<Weak<AtomicBool>>,
    origin: Origin,
    root: SourceRoot,
    pub plugin: Option<Plugin>,
    pub(super) selected_home: bool,
    local_directory: Option<(u64, u64)>,
    // A replacement gets a new callback identity but keeps its original
    // position when competing for a command, mapping or status line.
    priority: usize,
}

impl Drop for Instance {
    fn drop(&mut self) {
        for live in self.storage_views.iter().filter_map(Weak::upgrade) {
            live.store(false, Ordering::Release);
        }
        if let Some(plugin) = &self.plugin {
            super::debug::invalidate(&plugin.lua);
        }
    }
}

impl Instance {
    pub(super) fn track_storage(&mut self, live: &Arc<AtomicBool>) -> Result<()> {
        self.storage_views
            .retain(|v| v.upgrade().is_some_and(|v| v.load(Ordering::Acquire)));
        ensure!(self.storage_views.len() < 16, "Close a storage view first");
        self.storage_views.push(Arc::downgrade(live));
        Ok(())
    }

    fn new(node: &Node, root: SourceRoot) -> Self {
        let local_directory = if matches!(node.source, Source::Local(_)) {
            root.path.metadata().ok().map(|m| (m.dev(), m.ino()))
        } else {
            None
        };
        Self {
            node: node.clone(),
            storage: super::storage::Store::memory(),
            storage_views: Vec::new(),
            origin: Origin::Profile,
            root,
            plugin: None,
            selected_home: false,
            local_directory,
            priority: 0,
        }
    }

    pub(super) fn playground(node: &Node, script: Option<PathBuf>) -> Result<(Self, [u8; 32])> {
        let Source::Local(path) = &node.source else {
            anyhow::bail!("playground requires a local source")
        };
        let mut entry = Self::new(node, SourceRoot::local(path.clone()));
        entry.check_path()?;
        let (snapshot, version) = entry.root.watch_entry(
            entry
                .local_directory
                .context("missing playground directory")?,
            script.as_deref(),
        )?;
        entry.root = snapshot;
        entry.origin = Origin::Playground {
            script,
            fixture_previews: false,
        };
        Ok((entry, version))
    }

    pub(super) fn enable_fixture_previews(&mut self) -> Result<()> {
        let Origin::Playground {
            fixture_previews, ..
        } = &mut self.origin
        else {
            anyhow::bail!("fixture previews require a playground")
        };
        let plugin = self.plugin.as_ref().context("plugin unloaded")?;
        ensure!(
            plugin.previews.grant() || plugin.previews.granted(),
            "preview access revoked"
        );
        *fixture_previews = true;
        Ok(())
    }

    fn eager(&self) -> bool {
        let n = &self.node;
        n.top_level && n.cmd.is_empty() && n.keys.is_empty() && n.event.is_empty()
    }

    fn same_source(&self, other: &Self) -> bool {
        self.root.path == other.root.path
            && self.node.source == other.node.source
            && self.node.dependencies == other.node.dependencies
    }

    pub(super) fn commit(&self) -> Option<&str> {
        self.root.commit.as_deref()
    }

    pub(super) fn distribution_identity(&self) -> Option<&Identity> {
        self.root.distribution_identity()
    }

    // Keep notes across updates of the same repository. A local alias
    // may point to a different checkout by the time plugins reload.
    pub(super) fn buffer_source(&self) -> Source {
        match &self.node.source {
            Source::Local(_) => Source::Local(self.root.path.clone()),
            Source::Personal(_) => {
                Source::Personal(self.root.path.join("plugin").join(&self.node.name))
            }
            Source::Git(_) | Source::Script { .. } | Source::Bundled => self.node.source.clone(),
        }
    }

    fn check_path(&self) -> Result<()> {
        if let Source::Local(path) = &self.node.source {
            let current = path.metadata()?;
            ensure!(
                path.canonicalize()? == self.root.path
                    && self.local_directory == Some((current.dev(), current.ino())),
                "checkout changed since approval"
            );
        }
        Ok(())
    }
}

fn approved_root(
    roots: &Roots,
    node: &Node,
    lock: &store::Lock,
    leases: &Leases,
    pending: &mut Vec<PathBuf>,
) -> Result<SourceRoot> {
    let entry = lock.plugins.get(&node.name);
    match &node.source {
        Source::Bundled => SourceRoot::bundled(&node.name),
        Source::Personal(_) => Ok(SourceRoot::local(roots.config.canonicalize()?)),
        Source::Script { source, .. } => {
            let entry = lock
                .distributions
                .get(source)
                .context("missing distribution lock")?;
            ensure!(
                leases.contains(roots, entry),
                "missing distribution · :Plug install"
            );
            let root = SourceRoot::distribution(roots, entry)?;
            let identity = root
                .distribution_identity()
                .context("missing distribution identity")?;
            ensure!(
                trust::approved(roots, identity)?,
                "distribution approval required · :Plug install"
            );
            Ok(root)
        }
        Source::Local(path) => {
            ensure!(
                entry.is_none(),
                "Replacement pending · review with :Plug install"
            );
            let path = trust::local(roots, path).context(
                "Local source unavailable · restore the directory or fix dir, then :Plug reload",
            )?;
            if !trust::approved(roots, &Identity::Local(path.clone()))? {
                if !pending.contains(&path) {
                    pending.push(path);
                }
                anyhow::bail!(":Plug install · local approval required");
            }
            Ok(SourceRoot::local(path))
        }
        Source::Git(source) => {
            let entry = entry.context("missing, use :Plug install")?;
            ensure!(
                entry.source == *source && entry.requested == node.requested,
                "Replacement pending · review with :Plug install"
            );
            let id = Identity::Git {
                source: source.clone(),
                commit: entry.commit.clone(),
            };
            ensure!(
                trust::approved(roots, &id)?,
                ":Plug install · approval required for {}",
                entry.commit
            );
            ensure!(
                leases.contains(roots, entry),
                "missing snapshot, use :Plug install"
            );
            SourceRoot::snapshot(roots, entry)
        }
    }
}

#[derive(Default)]
pub(super) struct Instances {
    messages: Option<super::diagnostics::History>,
    pub entries: BTreeMap<String, Instance>,
    pub watch_versions: BTreeMap<String, [u8; 32]>,
    order: usize,
    staged_dependencies: BTreeMap<String, SourceRoot>,
}

impl Instances {
    pub fn with_messages(history: super::diagnostics::History) -> Self {
        Self {
            messages: Some(history),
            ..Self::default()
        }
    }

    /// Mirror the exact search order and direct dependency visibility in
    /// load(). Dependencies have their own VMs, but their modules can run
    /// in this one and belong in the same private review.
    pub(super) fn draft_sources(&self, name: &str) -> Result<(Vec<SourceRoot>, Vec<String>)> {
        let owner = self.entries.get(name).context("unknown plugin")?;
        let mut roots = Vec::<SourceRoot>::new();
        let mut labels = Vec::new();
        let mut remaining = crate::plugins::git::MAX_TREE;
        for id in std::iter::once(name).chain(owner.node.dependencies.iter().map(String::as_str)) {
            let entry = self.entries.get(id).context("missing draft dependency")?;
            ensure!(
                entry.plugin.is_some() && entry.node.error.is_none(),
                "plugin not loaded"
            );
            entry.check_path()?;
            if !roots.iter().any(|r| r.path == entry.root.path) {
                let (root, source) = entry.root.draft_snapshot(&entry.node, &mut remaining)?;
                let label = format!("{id} · {source}");
                ensure!(
                    !label.chars().any(char::is_control),
                    "invalid draft source label"
                );
                labels.push(label);
                roots.push(root);
            }
        }
        Ok((roots, labels))
    }

    pub fn activate(&mut self, name: &str) -> Result<()> {
        let result = self.load(name);
        if let Err(error) = &result
            && let Some(entry) = self.entries.get_mut(name)
        {
            entry.node.error = Some(plain(&format!("{error:#}")));
        }
        result
    }

    fn load(&mut self, name: &str) -> Result<()> {
        let entry = self
            .entries
            .get(name)
            .with_context(|| format!("unavailable dependency {name}"))?;
        if let Some(message) = &entry.node.error {
            anyhow::bail!("{message}");
        }
        if entry.plugin.is_some() {
            return Ok(());
        }
        let mut roots = vec![entry.root.clone()];
        entry.check_path()?;
        for dep in entry.node.dependencies.clone() {
            self.activate(&dep)?;
            let library = &self.entries[&dep];
            library.check_path()?;
            if !roots.iter().any(|r| r.path == library.root.path) {
                roots.push(library.root.clone());
            }
        }
        self.load_plugin(name, roots)
    }

    fn load_plugin(&mut self, name: &str, roots: Vec<SourceRoot>) -> Result<()> {
        let entry = self.entries.get_mut(name).unwrap();
        self.order += 1;
        if entry.priority == 0 {
            entry.priority = self.order;
        }
        entry.plugin = Some(
            Plugin::load_stored(
                &entry.node,
                roots,
                self.order,
                self.messages.as_ref(),
                entry.storage.clone(),
            )
            .with_context(|| format!("loading {name} ({})", entry.node.origin.display()))?,
        );
        Ok(())
    }

    pub fn prepare(
        &self,
        roots: &Roots,
        info: &mut Registry,
        leases: &Leases,
        active: &BTreeSet<String>,
    ) -> (Self, BTreeSet<String>) {
        let mut next = Self {
            messages: self.messages.clone(),
            order: self.order,
            ..Self::default()
        };
        let mut failed = BTreeSet::new();
        let mut selected = BTreeSet::new();
        let mut homes: BTreeSet<_> = info
            .homes()
            .into_iter()
            .map(|(_, choice)| choice.plugin.clone())
            .collect();
        homes.extend(info.thread_roles().map(|choice| choice.plugin.clone()));
        for page in active {
            if let Ok(choices) = info.page_homes(Some(page)) {
                homes.extend(choices.into_iter().map(|(_, choice)| choice.plugin.clone()));
            }
        }
        for n in info.graph.nodes.iter().rev() {
            if n.enabled && n.error.is_none() && (n.top_level || selected.contains(&n.name)) {
                selected.insert(n.name.clone());
                selected.extend(n.dependencies.clone());
            }
        }
        // Bundles live outside Plug's editable dependency graph. A slash in
        // each identity prevents personal scripts or aliases impersonating it.
        let bundled: Vec<_> = [
            super::BUNDLED_DASHBOARD_ID,
            super::BUNDLED_READER_ID,
            super::BUNDLED_COMPOSER_ID,
        ]
        .into_iter()
        .filter(|id| homes.contains(*id))
        .map(|id| Node::new(id.into(), Source::Bundled, id.into()))
        .collect();
        selected.extend(bundled.iter().map(|node| node.name.clone()));
        let mut scripts = BTreeMap::<&str, SourceRoot>::new();
        for node in info.graph.nodes.iter().chain(&bundled) {
            let name = &node.name;
            if !selected.contains(name) || !node.enabled || node.error.is_some() {
                continue;
            }
            let load = || approved_root(roots, node, &info.lock, leases, &mut info.pending);
            let root = match script_root(&mut scripts, &info.graph, node, load) {
                Ok(root) => root,
                Err(err) => {
                    info.diagnostics.push(plain(&format!("{name}: {err:#}")));
                    continue;
                }
            };
            if let Some(dep) = node
                .dependencies
                .iter()
                .find(|dep| !next.entries.contains_key(*dep))
            {
                info.diagnostics
                    .push(plain(&format!("{name} blocked by {dep}")));
                continue;
            }
            let mut entry = Instance::new(node, root);
            entry.storage = super::storage::Store::profile(roots, &entry, &info.graph);
            entry.selected_home = homes.contains(name);
            // A selected role can force a deferred owner to load. After a
            // switch, only its own triggers should activate it again.
            let activate = entry.eager()
                || entry.selected_home
                || self.entries.get(name).is_some_and(|old| {
                    !old.selected_home
                        && old.node == *node
                        && old.root.path == entry.root.path
                        && old.plugin.is_some()
                });
            next.entries.insert(name.clone(), entry);
            if activate && let Err(err) = next.activate(name) {
                if let Some(history) = &self.messages {
                    history.reload(name, false);
                }
                failed.insert(name.clone());
                info.diagnostics.push(plain(&format!("{name}: {err:#}")));
            }
        }
        (next, failed)
    }

    // A failed provider replacement can keep old callbacks only for
    // sources and dependencies that are still approved.
    pub fn retain_eligible(&mut self, next: &Self, graph: &Graph) {
        self.entries.retain(|name, old| {
            // A rejected replacement cannot revoke the binary's own source.
            old.node.source == Source::Bundled
                || next
                    .entries
                    .get(name)
                    .is_some_and(|fresh| fresh.same_source(old))
        });
        self.disable_failed(graph);
    }

    // Never install a partial layout. All handles must come from the VMs
    // that will survive replacement, and each first mount consumes one.
    pub fn prepare_homes(
        &self,
        info: &Registry,
        failed: &BTreeSet<String>,
        errors: &CallbackErrors,
        page: Option<&str>,
    ) -> Result<BTreeMap<Option<String>, buffers::Declaration>> {
        let mut prepared = BTreeMap::new();
        for (name, choice) in info.page_homes(page)? {
            let factory = self
                .provider_owner(&choice.plugin, &info.graph, &info.diagnostics, failed)
                .with_context(|| format!("Dashboard {}/{}", choice.plugin, choice.view))
                .and_then(|plugin| {
                    let callbacks = Callbacks { plugin, errors };
                    if page.is_some() {
                        callbacks.attachment_dashboard(&choice.view)
                    } else {
                        super::factory_check(
                            info.generation,
                            "dashboard",
                            callbacks.dashboard(&choice.view),
                        )
                    }
                });
            let decl = match &name {
                Some(name) => factory.with_context(|| format!("Window {name}"))?,
                None => factory?,
            };
            let decl = decl.styled(&info.styles, name.as_deref())?;
            prepared.insert(name, decl);
        }
        Ok(prepared)
    }

    pub(super) fn provider_owner(
        &self,
        owner: &str,
        graph: &Graph,
        diagnostics: &[String],
        failed: &BTreeSet<String>,
    ) -> Result<&Plugin> {
        // A failed sibling causes the whole group to roll back. Never
        // carry callback handles across the resulting VM boundary.
        if let Some(name) = graph
            .groups
            .iter()
            .find(|group| group.iter().any(|name| name == owner))
            .and_then(|group| group.iter().find(|name| failed.contains(*name)))
        {
            anyhow::bail!(
                "{}",
                self.entries[name]
                    .node
                    .error
                    .as_deref()
                    .unwrap_or("plugin failed to load")
            );
        }
        self.entries
            .get(owner)
            .and_then(|entry| entry.plugin.as_ref())
            .with_context(|| {
                diagnostics
                    .iter()
                    .find(|line| {
                        line.strip_prefix(owner)
                            .is_some_and(|s| s.starts_with(':') || s.starts_with(" blocked by "))
                    })
                    .cloned()
                    .unwrap_or_else(|| "plugin unavailable · :Plug health".into())
            })
    }

    pub fn replace(
        &mut self,
        mut next: Self,
        failed: BTreeSet<String>,
        info: &mut Registry,
    ) -> Self {
        for group in &info.graph.groups {
            if !group.iter().any(|name| failed.contains(name)) {
                continue;
            }
            for name in group {
                // Disabled, removed, blocked and changed sources can never be
                // resurrected by a sibling failing to reload.
                if let Some(fresh) = next.entries.remove(name)
                    && let Some(old) = self.entries.get(name)
                    && fresh.same_source(old)
                    && old
                        .node
                        .dependencies
                        .iter()
                        .all(|dep| next.entries.contains_key(dep))
                {
                    info.retained.insert(name.clone());
                    next.entries
                        .insert(name.clone(), self.entries.remove(name).unwrap());
                }
            }
        }
        std::mem::replace(self, next)
    }

    pub fn disable_failed(&mut self, graph: &Graph) {
        self.entries.retain(|_, entry| entry.node.error.is_none());
        for n in &graph.nodes {
            if n.dependencies
                .iter()
                .any(|dep| !self.entries.contains_key(dep))
            {
                self.entries.remove(&n.name);
            }
        }
    }

    pub fn bindings(&self, info: &mut Registry) {
        self.bindings_with(info, &Self::default());
    }

    pub(super) fn bindings_with(&self, info: &mut Registry, staged: &Self) {
        info.loaded.clear();
        info.previews.clear();
        info.deferred.clear();
        info.commands.clear();
        info.keys.clear();
        info.handlers.clear();
        info.statusline = None;
        let mut active = vec![];
        // Reserve declarations before adding callbacks in first-loaded order.
        for n in &info.graph.nodes {
            let Some(entry) = staged
                .entries
                .get(&n.name)
                .or_else(|| self.entries.get(&n.name))
            else {
                continue;
            };
            let node = &entry.node;
            for command in &node.cmd {
                bind(
                    &mut info.commands,
                    &mut info.diagnostics,
                    command,
                    &node.name,
                    "",
                    None,
                );
            }
            for key in &node.keys {
                bind(
                    &mut info.keys,
                    &mut info.diagnostics,
                    &key.lhs,
                    &node.name,
                    key.desc.as_deref().unwrap_or_default(),
                    Some(&key.command),
                );
            }
            if let Some(plugin) = &entry.plugin {
                info.loaded.insert(node.name.clone(), plugin.elapsed);
                info.previews
                    .insert(node.name.clone(), plugin.previews.clone());
                active.push((entry.priority, node, plugin));
            } else {
                info.deferred.push(node.name.clone());
            }
        }
        active.sort_by_key(|(priority, ..)| *priority);
        for (_, node, p) in active {
            let handlers = super::inspect::handler_names(&p.registrations);
            if !handlers.is_empty() {
                info.handlers.insert(node.name.clone(), handlers);
            }
            if p.registrations.statusline.is_some() {
                if let Some(owner) = &info.statusline {
                    conflict(
                        &mut info.diagnostics,
                        "orb.ui.statusline",
                        owner,
                        &node.name,
                    );
                } else {
                    info.statusline = Some(node.name.clone());
                }
            }
            for (name, (_, desc)) in &p.registrations.commands {
                bind(
                    &mut info.commands,
                    &mut info.diagnostics,
                    name,
                    &node.name,
                    desc,
                    None,
                );
            }
            for (key, (action, desc)) in &p.registrations.keys {
                let target = match action {
                    Action::Command(name, _) => Some(name.as_str()),
                    Action::Call(_) => None,
                };
                bind(
                    &mut info.keys,
                    &mut info.diagnostics,
                    key,
                    &node.name,
                    desc,
                    target,
                );
            }
        }
    }
}

fn bind(
    bindings: &mut BTreeMap<String, Binding>,
    diagnostics: &mut Vec<String>,
    name: &str,
    owner: &str,
    desc: &str,
    target: Option<&str>,
) {
    if config::Builtin::find(name).is_some() {
        let conflict = plain(&format!(":{name}: built-in takes priority over {owner}"));
        if !diagnostics.contains(&conflict) {
            diagnostics.push(conflict);
        }
        return;
    }
    let binding = bindings.entry(name.to_owned()).or_insert_with(|| Binding {
        owner: owner.to_owned(),
        desc: plain(desc),
        target: target.map(str::to_owned),
    });
    if binding.owner != owner {
        conflict(diagnostics, name, &binding.owner, owner);
    } else if binding.desc.is_empty() {
        binding.desc = plain(desc);
    }
}

fn conflict(diagnostics: &mut Vec<String>, name: &str, winner: &str, owner: &str) {
    let message = plain(&format!("{name}: {winner} takes priority over {owner}"));
    if !diagnostics.contains(&message) {
        diagnostics.push(message);
    }
}

// Share the verified snapshot among siblings. Each entry still gets a
// separate Lua state, require cache, grant set and storage namespace.
fn script_root<'a>(
    cache: &mut BTreeMap<&'a str, SourceRoot>,
    graph: &Graph,
    node: &'a Node,
    load: impl FnOnce() -> Result<SourceRoot>,
) -> Result<SourceRoot> {
    let Source::Script { source, .. } = &node.source else {
        return load();
    };
    if let Some(root) = cache.get(source.as_str()) {
        return Ok(root.clone());
    }
    let root = load()?;
    let identity = root
        .distribution_identity()
        .context("missing script identity")?;
    ensure!(
        graph.reviewed.get(source) == Some(identity),
        "{source} changed after review"
    );
    cache.insert(source, root.clone());
    Ok(root)
}

/// Check the reviewed paths only. Lazy entries are compiled but not executed.
pub fn validate(
    roots: &Roots,
    lock: &store::Lock,
    graph: &Graph,
    paths: &BTreeMap<String, PathBuf>,
    include_scripts: bool,
) -> Result<()> {
    if let Some(message) = graph.selection_error() {
        anyhow::bail!("{message}");
    }
    let mut candidates = Instances::default();
    let mut scripts = BTreeMap::new();
    for node in &graph.nodes {
        let root = if let Source::Script { source, .. } = &node.source {
            if !include_scripts {
                continue;
            }
            script_root(&mut scripts, graph, node, || {
                SourceRoot::distribution(
                    roots,
                    lock.distributions
                        .get(source)
                        .context("missing distribution lock")?,
                )
            })?
        } else if let Some(path) = paths.get(&node.name) {
            // A reviewed local path is already canonical. Resolving it again
            // would silently accept a symlink substituted since the preview.
            match node.source {
                Source::Git(_) => SourceRoot::snapshot(
                    roots,
                    lock.plugins
                        .get(&node.name)
                        .context("missing reviewed Git snapshot")?,
                )?,
                _ => SourceRoot::local(path.clone()),
            }
        } else {
            continue;
        };
        let entry = Instance::new(node, root);
        entry.check_path()?;
        entry
            .root
            .scripts(&lua::restricted()?, node, true)
            .with_context(|| format!("invalid source in {}", node.name))?;
        let eager = entry.eager();
        candidates.entries.insert(node.name.clone(), entry);
        if eager {
            candidates.activate(&node.name)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod draft_sources_tests;
#[cfg(test)]
mod reload_tests;
