//! Build complete replacement groups before dropping their old callbacks.
use super::{
    Binding, Graph, Identity, Leases, Node, Registry, Roots, Source, api::Plugin, lua, plain,
    source::SourceRoot, store, trust,
};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub(super) struct Instance {
    pub node: Node,
    root: SourceRoot,
    pub plugin: Option<Plugin>,
}

impl Instance {
    fn new(node: &Node, root: SourceRoot) -> Self {
        Self {
            node: node.clone(),
            root,
            plugin: None,
        }
    }

    fn eager(&self) -> bool {
        let n = &self.node;
        n.top_level && n.cmd.is_empty() && n.keys.is_empty() && n.event.is_empty()
    }

    fn check_path(&self) -> Result<()> {
        if let Source::Local(path) = &self.node.source {
            ensure!(
                path.canonicalize()? == self.root.path,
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
        Source::Personal(_) => Ok(SourceRoot::local(roots.config.canonicalize()?)),
        Source::Local(path) => {
            ensure!(entry.is_none(), "Replacement pending");
            let path = trust::local(roots, path)?;
            if !trust::approved(roots, &Identity::Local(path.clone()))? {
                if !pending.contains(&path) {
                    pending.push(path);
                }
                anyhow::bail!("local approval required");
            }
            Ok(SourceRoot::local(path))
        }
        Source::Git(source) => {
            let entry = entry.context("missing, use :Plug install")?;
            ensure!(
                entry.source == *source && entry.requested == node.requested,
                "Replacement pending"
            );
            let id = Identity::Git {
                source: source.clone(),
                commit: entry.commit.clone(),
            };
            ensure!(
                trust::approved(roots, &id)?,
                "approval required for {}",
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
    pub entries: BTreeMap<String, Instance>,
    order: usize,
    status_owner: Option<String>,
}

impl Instances {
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
        let entry = self.entries.get_mut(name).unwrap();
        self.order += 1;
        entry.plugin = Some(
            Plugin::load(&entry.node, roots, self.order)
                .with_context(|| format!("loading {name} ({})", entry.node.origin.display()))?,
        );
        Ok(())
    }

    pub fn replace(&mut self, roots: &Roots, info: &mut Registry, leases: &Leases) {
        let mut next = Self {
            order: self.order,
            ..Self::default()
        };
        let mut failed = BTreeSet::new();
        let mut selected = BTreeSet::new();
        for n in info.graph.nodes.iter().rev() {
            if n.enabled && n.error.is_none() && (n.top_level || selected.contains(&n.name)) {
                selected.insert(n.name.clone());
                selected.extend(n.dependencies.clone());
            }
        }
        for node in &info.graph.nodes {
            let name = &node.name;
            if !selected.contains(name) || !node.enabled || node.error.is_some() {
                continue;
            }
            let root = match approved_root(roots, node, &info.lock, leases, &mut info.pending) {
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
            let entry = Instance::new(node, root);
            let activate = entry.eager()
                || self.entries.get(name).is_some_and(|old| {
                    old.node == *node && old.root.path == entry.root.path && old.plugin.is_some()
                });
            next.entries.insert(name.clone(), entry);
            if activate && let Err(err) = next.activate(name) {
                failed.insert(name.clone());
                info.diagnostics.push(plain(&format!("{name}: {err:#}")));
            }
        }
        for group in &info.graph.groups {
            if !group.iter().any(|name| failed.contains(name)) {
                continue;
            }
            for name in group {
                // Disabled, removed, blocked and changed sources can never be
                // resurrected by a sibling failing to reload.
                if let Some(fresh) = next.entries.remove(name)
                    && let Some(old) = self.entries.remove(name)
                    && fresh.root.path == old.root.path
                    && fresh.node.source == old.node.source
                    && fresh.node.dependencies == old.node.dependencies
                    && old
                        .node
                        .dependencies
                        .iter()
                        .all(|dep| next.entries.contains_key(dep))
                {
                    next.entries.insert(name.clone(), old);
                }
            }
        }
        *self = next;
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

    pub fn status_provider(&mut self) -> Option<(&str, &mut Plugin)> {
        let name = self.status_owner.as_deref()?;
        Some((name, self.entries.get_mut(name)?.plugin.as_mut()?))
    }

    pub fn bindings(&mut self, info: &mut Registry) {
        info.loaded.clear();
        info.deferred.clear();
        info.commands.clear();
        info.keys.clear();
        info.status_right = None;
        self.status_owner = None;
        info.needs_threads = false;
        let mut active = vec![];
        // Reserve declarations before adding callbacks in first-loaded order.
        for n in &info.graph.nodes {
            let Some(entry) = self.entries.get(&n.name) else {
                continue;
            };
            let node = &entry.node;
            info.needs_threads |= !node.event.is_empty();
            for command in &node.cmd {
                bind(
                    &mut info.commands,
                    &mut info.diagnostics,
                    command,
                    &node.name,
                    "",
                );
            }
            for key in &node.keys {
                bind(
                    &mut info.keys,
                    &mut info.diagnostics,
                    &key.lhs,
                    &node.name,
                    key.desc.as_deref().unwrap_or(&key.rhs),
                );
            }
            if let Some(plugin) = &entry.plugin {
                info.loaded.insert(node.name.clone(), plugin.elapsed);
                active.push((node, plugin));
            } else {
                info.deferred.push(node.name.clone());
            }
        }
        active.sort_by_key(|(_, p)| p.order);
        for (node, p) in active {
            info.needs_threads |= !p.registrations.events.is_empty();
            if let Some(status) = p.status_right() {
                if info.status_right.is_none() {
                    self.status_owner = Some(node.name.clone());
                    info.status_right = Some(status.clone());
                } else {
                    let conflict =
                        plain(&format!("{}: status_right already registered", node.name));
                    if !info.diagnostics.contains(&conflict) {
                        info.diagnostics.push(conflict);
                    }
                }
            }
            for (name, (_, desc)) in &p.registrations.commands {
                bind(
                    &mut info.commands,
                    &mut info.diagnostics,
                    name,
                    &node.name,
                    desc,
                );
            }
            for (key, (_, desc)) in &p.registrations.keys {
                bind(&mut info.keys, &mut info.diagnostics, key, &node.name, desc);
            }
        }
        // Status providers alone do not need thread snapshots.
        info.needs_threads |= !info.commands.is_empty() || !info.keys.is_empty();
    }
}

fn bind(
    bindings: &mut BTreeMap<String, Binding>,
    diagnostics: &mut Vec<String>,
    name: &str,
    owner: &str,
    desc: &str,
) {
    let binding = bindings.entry(name.to_owned()).or_insert_with(|| Binding {
        owner: owner.to_owned(),
        desc: plain(desc),
    });
    if binding.owner != owner {
        let conflict = plain(&format!(
            "{name}: {} takes priority over {owner}",
            binding.owner
        ));
        if !diagnostics.contains(&conflict) {
            diagnostics.push(conflict);
        }
    } else if binding.desc.is_empty() {
        binding.desc = plain(desc);
    }
}

/// Check the reviewed paths only. Lazy entries are compiled but not executed.
pub fn validate(
    roots: &Roots,
    lock: &store::Lock,
    graph: &Graph,
    paths: &BTreeMap<String, PathBuf>,
) -> Result<()> {
    let mut candidates = Instances::default();
    for node in &graph.nodes {
        if let Some(path) = paths.get(&node.name) {
            // A reviewed local path is already canonical. Resolving it again
            // would silently accept a symlink substituted since the preview.
            let root = match node.source {
                Source::Git(_) => SourceRoot::snapshot(
                    roots,
                    lock.plugins
                        .get(&node.name)
                        .context("missing reviewed Git snapshot")?,
                )?,
                _ => SourceRoot::local(path.clone()),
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
    }
    Ok(())
}
