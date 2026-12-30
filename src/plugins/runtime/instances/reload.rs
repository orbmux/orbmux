//! A named reload only owns replacement VMs. The live group stays intact
//! while the worker checks the candidate factories and their first draws.
use super::super::dev::Superseded;
use super::*;
use crate::plugins::graph;

// A rejected edit may reference new publishers. Only the sources that
// contributed to the running generation determine which VMs can stay.
fn unavailable_distributions(roots: &Roots, info: &Registry, leases: &Leases) -> BTreeSet<String> {
    let mut checked = BTreeMap::new();
    let mut revoked = BTreeSet::new();
    for (name, sources) in &info.graph.distributions {
        for source in sources {
            let available = checked.entry(source).or_insert_with(|| {
                let Some(entry) = info.lock.distributions.get(source) else {
                    return false;
                };
                if !leases.contains(roots, entry) {
                    return false;
                }
                let Some(id @ Identity::Distribution { hash, .. }) =
                    info.graph.reviewed.get(source)
                else {
                    return false;
                };
                trust::approved(roots, id).unwrap_or(false)
                    && store::verified_digest(roots, entry).as_ref().ok() == Some(hash)
            });
            if !*available {
                revoked.insert(name.clone());
                break;
            }
        }
    }
    revoked
}

impl Instance {
    // unavailable_distributions already checked each leased distribution
    // once. Avoid re-reading the same tree for every script at teardown.
    fn still_authorized(&self, roots: &Roots, info: &Registry, leases: &Leases) -> bool {
        if let Source::Script { source, .. } = &self.node.source {
            return self.check_grant().is_ok()
                && info
                    .graph
                    .distributions
                    .get(&self.node.name)
                    .is_some_and(|s| s.contains(source))
                && self
                    .distribution_identity()
                    .is_some_and(|id| info.graph.reviewed.get(source) == Some(id));
        }
        self.reviewed_root(roots, &info.lock, leases).is_ok()
    }

    pub(in crate::plugins::runtime) fn watched_source(
        &self,
        roots: &Roots,
    ) -> Result<(SourceRoot, [u8; 32])> {
        let directory = self
            .local_directory
            .context("watch needs an approved local directory")?;
        self.check_path()?;
        if let Origin::Playground { script, .. } = &self.origin {
            return self.root.watch_entry(directory, script.as_deref());
        }
        ensure!(
            trust::approved(roots, &Identity::Local(self.root.path.clone()))?,
            "local approval required"
        );
        self.root.watch_snapshot(directory)
    }

    fn check_grant(&self) -> Result<()> {
        ensure!(
            !self.plugin.as_ref().is_some_and(|p| p.previews.retired()),
            "{} preview access revoked",
            self.node.name
        );
        Ok(())
    }

    fn reviewed_root(
        &self,
        roots: &Roots,
        lock: &store::Lock,
        leases: &Leases,
    ) -> Result<SourceRoot> {
        self.check_grant()?;
        self.check_path()?;
        if matches!(self.origin, Origin::Playground { .. }) {
            // These roots are always frozen. Staging takes a fresh, confined
            // snapshot of each affected source before executing any code.
            return Ok(self.root.clone());
        }
        let fresh = approved_root(roots, &self.node, lock, leases, &mut Vec::new())?;
        ensure!(
            fresh.path == self.root.path
                && fresh.commit == self.root.commit
                && fresh.distribution_identity() == self.distribution_identity(),
            "plugin source changed · review with :Plug reload"
        );
        Ok(fresh)
    }
}

impl Instances {
    pub(in crate::plugins::runtime) fn playground_only(&self) -> bool {
        !self.entries.is_empty()
            && self
                .entries
                .values()
                .all(|e| matches!(e.origin, Origin::Playground { .. }))
    }

    /// Validate the complete input to every staged VM, including libraries
    /// that will keep running in their original VM.
    pub(in crate::plugins::runtime) fn reviewed_roots(
        &self,
        roots: &Roots,
        info: &Registry,
        leases: &Leases,
        mut names: BTreeSet<String>,
    ) -> Result<BTreeMap<String, SourceRoot>> {
        // The playground has immutable declarations and no profile or lock.
        let profile;
        let (graph, lock) = if self.playground_only() {
            (&info.graph, &info.lock)
        } else {
            profile = (graph::resolve(&config::read(roots)?), store::read(roots)?);
            (&profile.0, &profile.1)
        };
        if let Some(message) = graph.selection_error() {
            anyhow::bail!("{message}");
        }
        ensure!(
            graph.nodes == info.graph.nodes
                && graph.distributions == info.graph.distributions
                && lock.distributions == info.lock.distributions,
            "plugin declarations changed · review with :Plug reload"
        );
        let mut reviewed = BTreeMap::new();
        for node in graph.nodes.iter().rev() {
            if names.contains(&node.name) {
                names.extend(node.dependencies.iter().cloned());
                let old = self.entries.get(&node.name).context("missing dependency")?;
                let root = old
                    .reviewed_root(roots, lock, leases)
                    .with_context(|| format!("checking {}", node.name))?;
                reviewed.insert(node.name.clone(), root);
            }
        }
        Ok(reviewed)
    }

    pub(in crate::plugins::runtime) fn stage_reload(
        &self,
        roots: &Roots,
        info: &Registry,
        leases: &Leases,
        name: &str,
        expected: Option<[u8; 32]>,
    ) -> Result<Self> {
        let target = self
            .entries
            .get(name)
            .with_context(|| format!("{name} unavailable · check :Plug health"))?;
        ensure!(
            matches!(target.node.source, Source::Local(_)),
            "named reload needs an approved local directory · use :Plug reload"
        );
        let mut affected = info.graph.affected_by(name);
        affected
            .retain(|id| id == name || self.entries.get(id).is_some_and(|e| e.plugin.is_some()));
        let mut reviewed = self.reviewed_roots(roots, info, leases, affected.clone())?;
        // Freeze watched sources before running any hooks. Aliases of the
        // same directory must see the exact same bytes as the watched name.
        let mut frozen = BTreeMap::new();
        let mut watch_versions = BTreeMap::new();
        for id in affected.intersection(&info.watching) {
            let (source, version) = self.entries[id].watched_source(roots)?;
            watch_versions.insert(id.clone(), version);
            frozen.insert(source.path.clone(), source);
        }
        if let Some(expected) = expected {
            (watch_versions.get(name) == Some(&expected))
                .then_some(())
                .context(Superseded)?;
        }
        // Finish every save before loading any replacement. Snapshots belong
        // only to this attempt and never travel on a worker channel.
        let mut saved = BTreeMap::new();
        for node in &info.graph.nodes {
            if affected.contains(&node.name)
                && let Some(plugin) = &self.entries[&node.name].plugin
                && let Some(snapshot) = plugin.lifecycle_save()?
            {
                saved.insert(node.name.clone(), snapshot);
            }
        }
        let mut staged = Self {
            messages: self.messages.clone(),
            order: self.order,
            watch_versions,
            ..Self::default()
        };
        for node in &info.graph.nodes {
            let id = &node.name;
            if !affected.contains(id) {
                continue;
            }
            let old = &self.entries[id];
            let root = reviewed.remove(id).context("missing reviewed source")?;
            let root = frozen.get(&root.path).cloned().unwrap_or(root);
            let mut fresh = Instance::new(node, root.clone());
            fresh.storage = old.storage.clone();
            fresh.origin = old.origin.clone();
            fresh.local_directory = old.local_directory;
            fresh.priority = old.priority;
            fresh.selected_home = old.selected_home;
            staged.entries.insert(id.clone(), fresh);
            if old.plugin.is_none() {
                root.scripts(&lua::restricted()?, node, true)
                    .with_context(|| format!("checking deferred plugin {id}"))?;
                continue;
            }
            let mut sources = vec![root];
            for dep in &node.dependencies {
                let replaced = staged.entries.get(dep);
                let library = replaced.unwrap_or(&self.entries[dep]);
                ensure!(library.plugin.is_some(), "unloaded dependency {dep}");
                if !sources
                    .iter()
                    .any(|source| source.path == library.root.path)
                {
                    let source = if replaced.is_some() {
                        &library.root
                    } else {
                        staged
                            .staged_dependencies
                            .entry(dep.clone())
                            .or_insert_with(|| library.root.stage_dependency())
                    };
                    sources.push(source.clone());
                }
            }
            staged.load_plugin(id, sources)?;
            // Only playground instances can have synthetic fixture previews.
            // Never copy a profile grant or reuse the retired access handle.
            if matches!(
                old.origin,
                Origin::Playground {
                    fixture_previews: true,
                    ..
                }
            ) {
                staged.entries[id]
                    .plugin
                    .as_ref()
                    .context("missing replacement")?
                    .previews
                    .grant();
            }
            if let Some(snapshot) = saved.remove(id) {
                old.check_grant()?;
                staged.entries[id]
                    .plugin
                    .as_ref()
                    .context("missing replacement")?
                    .lifecycle_restore(snapshot)?;
            }
        }
        Ok(staged)
    }

    pub(in crate::plugins::runtime) fn commit_reload(
        &mut self,
        roots: &Roots,
        info: &Registry,
        leases: &Leases,
        staged: Self,
    ) -> Result<Self> {
        self.reviewed_roots(
            roots,
            info,
            leases,
            staged.entries.keys().cloned().collect(),
        )?;
        for (name, version) in &staged.watch_versions {
            let (_, current) = self.entries[name].watched_source(roots)?;
            (current == *version).then_some(()).context(Superseded)?;
        }
        for root in staged.staged_dependencies.values() {
            root.publish_reads();
        }
        self.order = staged.order;
        let mut retired = Self::default();
        for (name, entry) in staged.entries {
            if let Some(old) = self.entries.insert(name.clone(), entry) {
                if let Some(plugin) = &old.plugin {
                    super::super::debug::invalidate(&plugin.lua);
                }
                retired.entries.insert(name, old);
            }
        }
        Ok(retired)
    }

    /// Only committed instances are retired. A failed stage or a private VM
    /// never runs cleanup. Consume the retired group to avoid double teardown.
    pub(in crate::plugins::runtime) fn unload(
        self,
        roots: &Roots,
        previous: &Registry,
        leases: &Leases,
    ) -> Vec<String> {
        let mut diagnostics = Vec::new();
        if !self
            .entries
            .values()
            .any(|e| e.plugin.as_ref().is_some_and(Plugin::has_unload))
        {
            return diagnostics;
        }
        let mut revoked = unavailable_distributions(roots, previous, leases);
        for node in &previous.graph.nodes {
            if let Some(entry) = self.entries.get(&node.name)
                && (node.dependencies.iter().any(|id| revoked.contains(id))
                    || !entry.still_authorized(roots, previous, leases))
            {
                revoked.insert(node.name.clone());
            }
        }
        for node in previous.graph.nodes.iter().rev() {
            if !revoked.contains(&node.name)
                && let Some(plugin) = self.entries.get(&node.name).and_then(|e| e.plugin.as_ref())
                && let Err(error) = plugin.lifecycle_unload()
            {
                diagnostics.push(plain(&format!("{error:#}")));
            }
        }
        diagnostics
    }

    /// An error in new code never reauthorizes old code. Check trust even
    /// if the configuration itself could not be parsed.
    pub(in crate::plugins::runtime) fn revoke_invalid(
        &mut self,
        roots: &Roots,
        info: &Registry,
        leases: &Leases,
    ) -> BTreeSet<String> {
        let graph = if self.playground_only() {
            None
        } else {
            config::read(roots).ok().map(|input| graph::resolve(&input))
        };
        self.revoke_against(roots, info, leases, graph.as_ref())
    }

    pub(in crate::plugins::runtime) fn revoke_against(
        &mut self,
        roots: &Roots,
        info: &Registry,
        leases: &Leases,
        graph: Option<&Graph>,
    ) -> BTreeSet<String> {
        // Even enabled and dependency edges can come from whichever rejected
        // source sorted first. Only the live graph identifies what to keep.
        let mut disputed: BTreeSet<_> = graph
            .into_iter()
            .flat_map(|g| g.selection_errors.keys().cloned())
            .collect();
        let mut retained: BTreeSet<_> = disputed
            .iter()
            .filter(|id| self.entries.get(*id).is_some_and(|e| e.plugin.is_some()))
            .cloned()
            .collect();
        for node in info.graph.nodes.iter().rev() {
            if retained.contains(&node.name) {
                retained.extend(node.dependencies.iter().cloned());
            }
        }
        let mut revoked = unavailable_distributions(roots, info, leases);
        for node in &info.graph.nodes {
            let Some(entry) = self.entries.get(&node.name) else {
                continue;
            };
            // Only a live VM can be retained. Starting a deferred consumer
            // could read new code from a disputed dependency.
            if node.dependencies.iter().any(|id| disputed.contains(id)) {
                disputed.insert(node.name.clone());
            }
            let still_configured = retained.contains(&node.name)
                || graph.is_none_or(|graph| {
                    graph.get(&node.name).is_some_and(|next| {
                        next.enabled
                            && next.source == node.source
                            && next.dependencies == node.dependencies
                    })
                });
            if revoked.contains(&node.name)
                || !still_configured
                || (entry.plugin.is_none() && disputed.contains(&node.name))
                || node
                    .dependencies
                    .iter()
                    .any(|id| !self.entries.contains_key(id))
                || !entry.still_authorized(roots, info, leases)
            {
                self.entries.remove(&node.name);
                revoked.insert(node.name.clone());
            }
        }
        revoked
    }
}
