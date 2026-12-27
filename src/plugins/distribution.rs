//! Resolve ordinary Git configuration roots. Only an interactive manager
//! review may advance discovery past a newly introduced repository.
mod bootstrap;
mod interfaces;
use super::{
    config::{self, Declarations, Distribution},
    git,
    graph::Source,
    paths::Roots,
    store::{self, Entry, Lock},
    trust::{self, Identity},
};
use anyhow::{Context, Result, ensure};
pub(super) use bootstrap::Bootstrap;
pub(super) use interfaces::{check_providers, review_interfaces, scripts};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

const MAX_ROOTS: usize = 32;
const MAX_DEPTH: usize = 8;
const MAX_VISITS: usize = 256;
const MAX_FILES: usize = 4096;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_SPECS: usize = 1024;

#[derive(Debug)]
struct Snapshot {
    entry: Entry,
    hash: String,
    tree: PathBuf,
    staging: Option<TempDir>,
    input: Declarations,
    published: Lock,
}

impl Snapshot {
    fn identity(&self) -> Identity {
        Identity::Distribution {
            source: self.entry.source.clone(),
            commit: self.entry.commit.clone(),
            hash: self.hash.clone(),
        }
    }

    fn verify(&self, roots: &Roots) -> Result<()> {
        let path = if let Some(dir) = &self.staging {
            store::materialize(roots, &self.entry, dir.path())?
        } else {
            store::snapshot(roots, &self.entry)?
        };
        ensure!(
            store::tree_digest(&path)? == self.hash,
            "distribution changed after review · {}",
            self.entry.source
        );
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum Mode {
    #[default]
    Offline,
    Install,
    Refresh,
    Restore,
}

/// Kept only in memory until cancellation or publication. Resuming a review
/// never fetches a previously staged branch again or reruns its Lua.
#[derive(Debug, Default)]
pub(super) struct Discovery {
    mode: Mode,
    snapshots: BTreeMap<String, Snapshot>,
    plugin_hashes: BTreeMap<String, String>,
    allowed: BTreeSet<String>,
    pending: Option<String>,
    files: usize,
    bytes: usize,
    specs: usize,
}

#[derive(Default)]
struct Walk {
    stack: Vec<String>,
    order: Vec<String>,
    paths: BTreeMap<String, BTreeSet<Vec<String>>>,
    visits: usize,
}

pub(super) fn load(roots: &Roots, input: &mut Declarations) -> Result<()> {
    let lock = store::read(roots)?;
    Discovery::default()
        .expand(roots, &lock, input)
        .context("review distributions with :Plug install · --clean for recovery")?;
    input.resolved_lock = Some(lock);
    Ok(())
}

impl Discovery {
    pub fn new(mode: Mode, input: &Declarations) -> Self {
        let mut allowed: BTreeSet<_> = input
            .distributions
            .iter()
            .map(|d| d.source.clone())
            .collect();
        for spec in &input.specs {
            if let Source::Git(url) = &spec.source
                && spec.error.is_none()
                && spec.enabled != Some(false)
            {
                allowed.insert(url.clone());
            }
        }
        Self {
            mode,
            allowed,
            ..Self::default()
        }
    }

    // A previous fetch does not grant consent. Only reuse the sources of
    // approved, reachable entries from the installed selection.
    pub fn allow_installed(
        &mut self,
        prior: &super::graph::Graph,
        lock: &Lock,
        approvals: &BTreeSet<Identity>,
    ) {
        self.allowed.extend(prior.reviewed.keys().cloned());
        for node in &prior.nodes {
            if let Source::Git(url) = &node.source
                && node.enabled
                && node.error.is_none()
                && let Some(entry) = lock.plugins.get(&node.name)
                && entry.source == *url
                && approvals.contains(&Identity::Git {
                    source: url.clone(),
                    commit: entry.commit.clone(),
                })
            {
                self.allowed.insert(url.clone());
            }
        }
    }

    pub fn has_staged(&self) -> bool {
        self.snapshots
            .values()
            .any(|snapshot| snapshot.staging.is_some())
    }

    pub fn pending(&self) -> Option<&str> {
        self.pending.as_deref()
    }

    pub fn cancel_pending(&mut self) {
        self.pending = None;
    }

    pub fn authorize(&mut self) -> Result<()> {
        self.allowed
            .insert(self.pending.take().context("nothing to fetch")?);
        Ok(())
    }

    pub fn can_fetch(&mut self, source: &str) -> bool {
        if self.allowed.contains(source) {
            return true;
        }
        self.pending = Some(source.to_owned());
        false
    }

    pub fn expand(&mut self, roots: &Roots, lock: &Lock, input: &mut Declarations) -> Result<()> {
        let mut walk = Walk::default();
        for request in &input.distributions {
            self.visit(roots, lock, request, &mut walk)?;
            if self.pending.is_some() {
                return Ok(());
            }
        }
        // Every shared root contributes settings once. Its published advice
        // still needs to be evaluated on each independent path to that root.
        for source in &walk.order {
            input
                .reviewed
                .insert(source.clone(), self.snapshots[source].identity());
            let mut layer = self.snapshots[source].input.clone();
            self.compose_paths(&mut layer, &walk.paths[source]);
            input.layers.push(layer);
        }
        config::compose_interfaces(input)?;
        interfaces::check_owners(input)
    }

    fn visit(
        &mut self,
        roots: &Roots,
        lock: &Lock,
        request: &Distribution,
        walk: &mut Walk,
    ) -> Result<()> {
        let source = &request.source;
        walk.visits += 1;
        ensure!(
            walk.visits <= MAX_VISITS && walk.stack.len() < MAX_DEPTH,
            "distribution expansion limit at {} · {source}",
            request.origin.display()
        );
        ensure!(
            !walk.stack.contains(source),
            "distribution cycle · {} -> {source} in {}",
            walk.stack.join(" -> "),
            request.origin.display()
        );

        let mut pin = walk
            .stack
            .iter()
            .find_map(|parent| {
                self.snapshots[parent]
                    .published
                    .distributions
                    .get(source)
                    .filter(|pin| pin.requested == request.requested)
            })
            .cloned();
        if let Some(entry) = &mut pin {
            entry.commit.make_ascii_lowercase();
        }
        if !self.snapshots.contains_key(source) {
            let result = self
                .obtain(roots, lock, request, pin.as_ref())
                .with_context(|| {
                    format!("distribution {source} in {}", request.origin.display())
                })?;
            let Some(snapshot) = result else {
                return Ok(());
            };
            self.snapshots.insert(source.clone(), snapshot);
        }
        let snapshot = &self.snapshots[source];
        ensure!(
            request.requested == snapshot.entry.requested
                && pin
                    .as_ref()
                    .is_none_or(|p| p.commit.eq_ignore_ascii_case(&snapshot.entry.commit)),
            "conflicting distribution revisions for {source} in {} · {} {} vs {} {}",
            request.origin.display(),
            snapshot.entry.requested,
            snapshot.entry.commit,
            request.requested,
            pin.as_ref().map_or("", |p| p.commit.as_str())
        );
        walk.stack.push(source.clone());
        if walk
            .paths
            .entry(source.clone())
            .or_default()
            .insert(walk.stack.clone())
        {
            for child in snapshot.input.distributions.clone() {
                self.visit(roots, lock, &child, walk).with_context(|| {
                    format!("{source} -> {} in {}", child.source, child.origin.display())
                })?;
                if self.pending.is_some() {
                    return Ok(());
                }
            }
        }
        walk.stack.pop();
        if !walk.order.contains(source) {
            walk.order.push(source.clone());
        }
        Ok(())
    }

    fn obtain(
        &mut self,
        roots: &Roots,
        lock: &Lock,
        request: &Distribution,
        pin: Option<&Entry>,
    ) -> Result<Option<Snapshot>> {
        ensure!(
            self.snapshots.len() < MAX_ROOTS,
            "too many distribution roots"
        );
        let source = &request.source;
        let old = lock
            .distributions
            .get(source)
            .filter(|e| e.requested == request.requested);
        if matches!(self.mode, Mode::Offline | Mode::Restore) {
            let installed = old.context("missing distribution lock · :Plug install")?;
            ensure!(
                pin.is_none_or(|p| p.commit.eq_ignore_ascii_case(&installed.commit)),
                "distribution revision differs from the published lock · :Plug install"
            );
        }
        // Preserve the actual installed spelling on case-sensitive stores.
        let tracking = request.requested == "HEAD" || request.requested.starts_with("branch:");
        let target = old
            .filter(|_| self.mode != Mode::Refresh || !tracking || pin.is_some())
            .filter(|installed| {
                pin.is_none_or(|entry| entry.commit.eq_ignore_ascii_case(&installed.commit))
            })
            .or(pin);
        let cached =
            target.filter(|entry| store::directory(roots, entry).try_exists().unwrap_or(true));
        let (entry, tree, staging) = if let Some(entry) = cached {
            let tree = store::snapshot(roots, entry)
                .with_context(|| format!("invalid snapshot for {source} {}", entry.commit))?;
            (entry.clone(), tree, None)
        } else {
            ensure!(
                self.mode != Mode::Offline,
                "missing snapshot · :Plug install"
            );
            if let Some(entry) = target {
                store::ensure_absent(roots, entry)?;
            }
            if !self.can_fetch(source) {
                return Ok(None);
            }
            let scratch = tempfile::tempdir()?;
            let selector = target.map(|e| format!("commit:{}", e.commit));
            let commit = git::stage(
                source,
                selector.as_deref().unwrap_or(&request.requested),
                scratch.path(),
            )?;
            let entry = Entry {
                source: source.clone(),
                requested: request.requested.clone(),
                commit: target.map_or(commit, |entry| entry.commit.clone()),
            };
            if old == Some(&entry) && store::directory(roots, &entry).try_exists()? {
                let tree = store::snapshot(roots, &entry)?;
                (entry, tree, None)
            } else {
                (entry, scratch.path().join("tree"), Some(scratch))
            }
        };
        let (hash, files) = store::distribution_files(&tree)?;
        if self.mode == Mode::Offline {
            let identity = Identity::Distribution {
                source: source.clone(),
                commit: entry.commit.clone(),
                hash: hash.clone(),
            };
            ensure!(
                trust::approved(roots, &identity)?,
                "distribution approval required · :Plug install"
            );
        }
        self.files += files.len();
        self.bytes += files.values().map(Vec::len).sum::<usize>();
        ensure!(
            self.files <= MAX_FILES && self.bytes <= MAX_BYTES,
            "distribution file or byte limit exceeded"
        );
        let input = config::downloaded(source, &files)?;
        self.specs += input.specs.len() + input.distributions.len();
        ensure!(
            self.specs <= MAX_SPECS,
            "too many distribution declarations"
        );
        let published = files
            .get(Path::new("plug-lock.json"))
            .map(|bytes| store::parse_lock(bytes).map_err(config::profile_error))
            .transpose()
            .context("invalid distribution plug-lock.json")?
            .unwrap_or_default();
        Ok(Some(Snapshot {
            entry,
            hash,
            tree,
            staging,
            input,
            published,
        }))
    }

    // An author's resolution applies only to paths through that author.
    // If the user also selects a child directly, its own claims survive.
    fn compose_paths(&self, layer: &mut Declarations, paths: &BTreeSet<Vec<String>>) {
        let mut kept = vec![false; layer.specs.len()];
        let mut keep_version = kept.clone();
        for path in paths {
            layer.publishers.extend(path.iter().cloned());
            let mut choices = BTreeMap::new();
            let mut versions = HashSet::new();
            for parent in path.iter().rev().skip(1) {
                for spec in &self.snapshots[parent].input.specs {
                    if spec.top_level && spec.requested.is_some() {
                        versions.insert((spec.name(), &spec.source));
                    }
                    if spec.top_level && spec.resolve == Some(true) {
                        choices.insert(spec.name(), spec);
                    }
                }
            }
            for (i, spec) in layer.specs.iter().enumerate() {
                let name = spec.name();
                if spec.top_level
                    && let Some(choice) = choices.get(name)
                {
                    if choice.source != spec.source {
                        continue;
                    }
                    kept[i] = true;
                    if choice.requested.is_some() {
                        continue;
                    }
                }
                kept[i] = true;
                keep_version[i] = true;
                let Source::Git(url) = &spec.source else {
                    continue;
                };
                // An ancestor that supplies the missing selector contributes
                // its matching lock itself. The child's HEAD is stale on this path.
                if spec.requested.is_none() && versions.contains(&(name, &spec.source)) {
                    continue;
                }
                let requested = spec.requested.as_deref().unwrap_or("HEAD");
                for publisher in path {
                    if let Some(entry) = self.snapshots[publisher].published.plugins.get(name)
                        && entry.source == *url
                        && entry.requested == requested
                    {
                        let advice = layer.published.entry(name.to_owned()).or_default();
                        let item = (PathBuf::from(publisher), entry.clone());
                        if !advice.contains(&item) {
                            advice.push(item);
                        }
                        break;
                    }
                }
            }
        }
        for (i, spec) in layer.specs.iter_mut().enumerate() {
            spec.excluded = !kept[i];
            if !keep_version[i] {
                spec.requested = None;
            }
        }
    }

    pub fn review(
        &self,
        roots: &Roots,
        next: &mut Lock,
        lines: &mut Vec<String>,
        diff: &mut Vec<String>,
        grants: &mut Vec<Identity>,
    ) -> Result<()> {
        let declared: HashSet<_> = self
            .snapshots
            .values()
            .flat_map(|root| &root.input.specs)
            .filter_map(|spec| match &spec.source {
                Source::Git(url) => Some((spec.name(), url.as_str())),
                _ => None,
            })
            .collect();
        let mut entries = BTreeMap::new();
        for (source, snapshot) in &self.snapshots {
            let entry = &snapshot.entry;
            entries.insert(source.clone(), entry.clone());
            let identity = snapshot.identity();
            let approved = trust::approved(roots, &identity)?;
            let label = format!("Distribution {source} {} {}", entry.requested, entry.commit);
            lines.push(label.clone());
            let previous = next.distributions.get(source);
            if let Some(old) = previous
                && old != entry
            {
                lines.push(format!("  From {} {}", old.requested, old.commit));
            }
            for child in &snapshot.input.distributions {
                lines.push(format!("  imports {} {}", child.source, child.requested));
            }
            for (name, advice) in &snapshot.published.plugins {
                if declared.contains(&(name.as_str(), advice.source.as_str())) {
                    lines.push(format!(
                        "  {source}/plug-lock.json · {name} {} {} @{}",
                        advice.source, advice.requested, advice.commit
                    ));
                }
            }
            if !approved {
                grants.push(identity);
            }
            if !approved
                || snapshot.staging.is_some()
                || next.distributions.get(source) != Some(entry)
            {
                diff.push(label);
                let tmp = tempfile::tempdir()?;
                let base = if let Some(old) = previous.filter(|old| *old != entry)
                    && let Ok(hash) = store::verified_digest(roots, old)
                    && trust::approved(
                        roots,
                        &Identity::Distribution {
                            source: source.clone(),
                            commit: old.commit.clone(),
                            hash,
                        },
                    )? {
                    Some(store::snapshot(roots, old)?)
                } else {
                    None
                };
                diff.extend(git::diff(tmp.path(), base.as_deref(), &snapshot.tree)?);
            }
        }
        for (source, old) in &next.distributions {
            if !entries.contains_key(source) {
                lines.push(format!("Remove distribution {source} {}", old.commit));
            }
        }
        next.set_distributions(entries);
        Ok(())
    }

    // A cached plugin can be replaced during an interactive review. Its
    // current receipt alone cannot establish what the recipient just saw.
    pub fn review_plugin(&mut self, name: &str, tree: &Path) -> Result<()> {
        if self.snapshots.is_empty() {
            if self.mode == Mode::Restore {
                self.plugin_hashes
                    .insert(name.to_owned(), store::tree_digest(tree)?);
            }
            return Ok(());
        }
        let (hash, files) = store::distribution_files(tree)?;
        self.files += files.len();
        self.bytes += files.values().map(Vec::len).sum::<usize>();
        ensure!(
            self.bytes <= 128 * 1024 * 1024 && self.files <= 16384,
            "combined distribution review too large"
        );
        self.plugin_hashes.insert(name.to_owned(), hash);
        Ok(())
    }

    pub fn check_plugin(&self, name: &str, tree: &Path) -> Result<()> {
        if let Some(reviewed) = self.plugin_hashes.get(name) {
            ensure!(
                store::tree_digest(tree)? == *reviewed,
                "{name} changed after review"
            );
        }
        Ok(())
    }

    pub fn verify(&self, roots: &Roots) -> Result<()> {
        for snapshot in self.snapshots.values() {
            snapshot.verify(roots)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
