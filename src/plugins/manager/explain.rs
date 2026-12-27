//! Offline inspection. Only render structured declarations, never a Lua value,
//! a profile error, a runtime diagnostic or an absolute checkout path.
use super::{Entry, Graph, Lock, Node, Roots, Source, config, graph, source_status, store, trust};
use crate::plugins::{
    API_VERSION,
    graph::{Claim, Claims, Origin, Origins},
    runtime::Registry,
};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

const MAX_LINES: usize = 512;

#[derive(Default)]
struct Report(Vec<String>);

impl Report {
    fn push(&mut self, line: impl Into<String>) {
        if self.0.len() < MAX_LINES {
            self.0.push(line.into());
        } else if self.0.len() == MAX_LINES {
            self.0
                .push("More entries omitted · inspect the listed files".into());
        }
    }

    fn locked(&mut self, entry: &Entry) {
        self.push(format!(
            "Locked  {} {} {}",
            git(&entry.source),
            reference(&entry.requested),
            entry.commit
        ));
    }

    fn fields(&mut self, prefix: &str, history: &Origins, unresolved: bool) {
        for (key, field) in &history.children {
            if self.0.len() > MAX_LINES {
                break;
            }
            let key = safe(key);
            let path = if prefix.is_empty() {
                key.to_owned()
            } else if key.contains('.') {
                format!(r#"{prefix}["{key}"]"#)
            } else {
                format!("{prefix}.{key}")
            };
            if path.len() > 192 {
                self.push("  [long field path omitted]");
                continue;
            }
            if let Some(winner) = &field.winner {
                let role = if unresolved { "proposed " } else { "" };
                self.push(format!("  {role}{path}  {}", location(winner)));
            } else if !field.displaced.is_empty() {
                self.push(format!("  {path}  removed"));
            }
            for prior in field.displaced.iter().rev() {
                if self.0.len() > MAX_LINES {
                    break;
                }
                self.push(format!("    replaces {}", location(prior)));
            }
            self.fields(&path, field, unresolved);
        }
    }
}

fn safe(text: &str) -> &str {
    if text.is_empty()
        || text.len() > 128
        || !text
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
    {
        "[hidden]"
    } else {
        text
    }
}

fn relative(path: &Path) -> String {
    if path.is_absolute() || path.as_os_str().len() > 192 || path.iter().any(|part| part == "..") {
        return "[hidden]".into();
    }
    path.iter()
        .map(|p| safe(p.to_str().unwrap_or_default()))
        .collect::<Vec<_>>()
        .join("/")
}

// Sources come from the validated config/lock grammar. SSH login names are
// private, including in scp-style URLs. Drop them before shortening the URL.
fn git(url: &str) -> String {
    let url = url.split_once('@').map_or(url, |(_, tail)| tail);
    let label = url
        .strip_prefix("https://github.com/")
        .map_or(url, |slug| slug.trim_end_matches(".git"));
    if label.len() > 192 {
        "[long source omitted]".into()
    } else {
        label.to_owned()
    }
}

fn reference(value: &str) -> &str {
    if value.len() <= 144
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/:._-+".contains(&c))
    {
        value
    } else {
        "[hidden ref]"
    }
}

fn publisher(root: &Path) -> String {
    if root.is_absolute() {
        "personal".into()
    } else {
        git(root.to_str().unwrap_or_default())
    }
}

fn location(origin: &Origin) -> String {
    format!("{}/{}", publisher(&origin.root), relative(&origin.file))
}

fn source(roots: &Roots, value: &Source) -> String {
    match value {
        Source::Git(url) => git(url),
        Source::Script { source, path } => format!("{}/{}", git(source), relative(path)),
        Source::Bundled => "bundled".into(),
        Source::Personal(path) | Source::Local(path) => {
            if let Ok(path) = path.strip_prefix(&roots.config) {
                format!("personal/{}", relative(path))
            } else {
                format!(
                    "local/{}",
                    safe(
                        path.file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or_default()
                    )
                )
            }
        }
    }
}

fn locked<'a>(lock: &'a Lock, node: &Node) -> Option<&'a Entry> {
    match &node.source {
        Source::Script { source, .. } => lock.distributions.get(source),
        Source::Git(_) => lock.plugins.get(&node.name),
        _ => None,
    }
}

fn publishers(graph: &Graph, lock: &Lock, name: &str) -> BTreeMap<String, String> {
    graph
        .distributions
        .get(name)
        .into_iter()
        .flatten()
        .filter_map(|url| Some((url.clone(), lock.distributions.get(url)?.commit.clone())))
        .collect()
}

// Copy only the selected declaration for equality testing on the worker.
// The worker returns text, never the declaration or its options.
pub struct LiveSelection {
    node: Option<Node>,
    entry: Option<Entry>,
    publishers: BTreeMap<String, String>,
    state: Option<&'static str>,
    rejected: bool,
}

impl LiveSelection {
    pub fn capture(registry: &Registry, name: &str) -> Self {
        let node = registry.graph.get(name);
        let state = if registry.loaded.contains_key(name) {
            Some("active")
        } else if registry.deferred.iter().any(|n| n == name) {
            Some("on demand · unloaded")
        } else {
            None
        };
        Self {
            node: node.cloned(),
            entry: node.and_then(|n| locked(&registry.lock, n)).cloned(),
            publishers: publishers(&registry.graph, &registry.lock, name),
            state,
            rejected: registry.rejected_profile || registry.retained.contains(name),
        }
    }

    fn describe(&self, out: &mut Report, roots: &Roots, disk: Option<(&Node, &Graph, &Lock)>) {
        out.push(format!("Client  {}", self.state.unwrap_or("inactive")));
        if self.state.is_none() {
            if disk.is_some_and(|(node, _, _)| node.enabled && node.error.is_none()) {
                out.push("Check :Plug health for approval or activation failures");
            }
            return;
        }
        let Some(node) = &self.node else { return };
        let revision = self
            .entry
            .as_ref()
            .map_or_else(String::new, |e| format!(" {}", e.commit));
        out.push(format!("  {}{revision}", source(roots, &node.source)));
        if self.rejected {
            out.push("Reload failed · previous selection kept · check :Plug health and retry :Plug reload");
            // The new graph may include publisher revisions that the retained
            // plugin never used. Only its unchanged code identity is known.
            return;
        } else if disk.is_none_or(|(candidate, graph, lock)| {
            node != candidate
                || self.entry.as_ref() != locked(lock, candidate)
                || self.publishers != publishers(graph, lock, &node.name)
        }) {
            out.push("Client differs from disk · review changes before :Plug reload");
        } else {
            return;
        }
        for (url, commit) in &self.publishers {
            out.push(format!("  Client distribution  {} {commit}", git(url)));
        }
    }
}

pub fn read(roots: &Roots, name: &str, client: Option<LiveSelection>) -> Vec<String> {
    let mut out = Report::default();
    let Ok(mut input) = config::read(roots) else {
        if let Some(client) = client {
            client.describe(&mut out, roots, None);
        }
        out.push("Disk unavailable · check init.lua, imports and plug-lock.json with orbmux plug health · recover with --clean");
        return out.0;
    };
    let lock = input
        .resolved_lock
        .take()
        .map_or_else(|| store::read(roots), Ok);
    let (graph, claims) = graph::resolve_with_claims(&input);
    let disk = graph.get(name);
    if let Some(client) = client {
        client.describe(
            &mut out,
            roots,
            disk.zip(lock.as_ref().ok())
                .map(|(node, l)| (node, &graph, l)),
        );
    }
    let Some(node) = disk else {
        if let Some(entry) = lock.as_ref().ok().and_then(|l| l.plugins.get(name)) {
            out.push("Disk  Unused · no matching declaration in the profile");
            out.locked(entry);
        } else {
            out.push("Disk  Unknown plugin · check the name or alias with orbmux plug health");
        }
        return out.0;
    };
    let unresolved = graph.selection_errors.contains_key(name);
    let state = if unresolved {
        "Unresolved"
    } else if !node.enabled {
        "Disabled"
    } else if node.error.is_some() {
        "Blocked"
    } else {
        "Configured"
    };
    out.push(format!("Disk  {} · {state}", safe(name)));
    let owners = &claims[name];
    if node.error.is_some() {
        problem(&mut out, roots, node, owners);
    } else {
        selection(&mut out, roots, &input, node, owners);
    }
    if let Ok(lock) = &lock {
        if let Some(entry) = lock.plugins.get(name) {
            out.locked(entry);
        }
        if let Some(entry) = graph.recommendations.get(name) {
            let origins = owners
                .iter()
                .flat_map(|owner| &owner.advice)
                .filter(|(_, advice)| advice.commit.eq_ignore_ascii_case(&entry.commit))
                .map(|(root, _)| publisher(root))
                .collect::<std::collections::BTreeSet<_>>();
            out.push(format!("Distribution recommendation  {}", entry.commit));
            for root in origins {
                out.push(format!("  {root}/plug-lock.json"));
            }
        }
        for (url, commit) in publishers(&graph, lock, name) {
            out.push(format!("Distribution  {} {commit}", git(&url)));
        }
        if node.enabled && node.error.is_none() {
            if let Ok(approvals) = trust::read(roots) {
                out.push(source_status(roots, node, lock, &approvals));
            } else {
                out.push("Check approvals with orbmux plug health");
            }
        }
    } else {
        out.push("Lock unreadable · restore a valid plug-lock.json");
    }
    dependencies(&mut out, roots, node, &graph, &claims);
    let settings = match (
        owners.iter().any(|c| c.personal),
        owners.iter().any(|c| !c.personal),
    ) {
        (true, true) => "Settings · distributions in order, personal last",
        (false, _) => "Settings · distribution defaults in import order",
        (true, false) => "Settings · personal declaration",
    };
    out.push(settings);
    out.fields("", &graph.origins[name], unresolved);
    out.0
}

fn selection(
    out: &mut Report,
    roots: &Roots,
    input: &config::Declarations,
    node: &Node,
    owners: &[Claim<'_>],
) {
    let name = &node.name;
    out.push(format!("Source  {}", source(roots, &node.source)));
    if matches!(node.source, Source::Git(_)) {
        out.push(format!("Requested  {}", reference(&node.requested)));
    }
    if let Some(choice) = owners
        .iter()
        .find(|c| c.personal && c.spec.resolve == Some(true))
    {
        out.push("Personal choice · resolve=true");
        for layer in &input.layers {
            for spec in &layer.specs {
                if !spec.top_level || spec.name() != name || spec.excluded {
                    continue;
                }
                let file = spec
                    .origin
                    .strip_prefix(&layer.root)
                    .unwrap_or(&spec.origin);
                let origin = format!("{}/{}", publisher(&layer.root), relative(file));
                if spec.source != node.source {
                    out.push(format!(
                        "  Rejected {} from {origin}",
                        source(roots, &spec.source)
                    ));
                } else if choice.spec.requested.is_some()
                    && let Some(request) = &spec.requested
                {
                    out.push(format!("  Overrides {} from {origin}", reference(request)));
                }
            }
        }
    }
    if owners.iter().any(|c| c.spec.inherit == Some(false)) {
        out.push("Earlier settings replaced · inherit=false");
    }
    if node.pin {
        out.push("Pinned · automatic updates skipped");
    }
}

fn problem(out: &mut Report, roots: &Roots, node: &Node, claims: &[Claim<'_>]) {
    let mut specific = false;
    for claim in claims {
        let spec = claim.spec;
        let file = location(&claim.origin);
        let requirement = spec
            .requested
            .as_deref()
            .map_or_else(String::new, |r| format!(" {}", reference(r)));
        out.push(format!(
            "  {file}  {}{requirement}",
            source(roots, &spec.source)
        ));
        if let Some(owner) = claim.consumer {
            out.push(format!(
                "    {} -> {} · edit the dependency or use a distinct alias",
                safe(owner),
                safe(&node.name)
            ));
        }
        if let Some(api) = spec.api
            && api != API_VERSION
        {
            out.push(format!("  requires API {api}, client provides API {API_VERSION} · choose a compatible release or client"));
            specific = true;
        } else if spec.error.is_some() {
            out.push("  Invalid declaration · edit the fields and check :help resolution");
            specific = true;
        }
        for (root, entry) in &claim.advice {
            out.push(format!(
                "  {}/plug-lock.json  {}",
                publisher(root),
                entry.commit
            ));
        }
    }
    if !specific {
        if claims.len() > 1 {
            out.push("Use a distinct alias or edit conflicting declarations. Across distributions choose a source with resolve=true and specify a branch, tag or commit for version conflicts.");
        } else {
            out.push("Check dependencies and edit the declaration before :Plug reload");
        }
    }
}

fn dependencies(out: &mut Report, roots: &Roots, node: &Node, graph: &Graph, claims: &Claims<'_>) {
    let mut seen = HashSet::new();
    let mut pending = vec![node];
    while let Some(parent) = pending.pop() {
        if !seen.insert(&parent.name) {
            continue;
        }
        for name in &parent.dependencies {
            if out.0.len() > MAX_LINES {
                return;
            }
            out.push(format!(
                "Dependency  {} -> {}",
                safe(&parent.name),
                safe(name)
            ));
            if let Some(dep) = graph.get(name) {
                if !dep.enabled {
                    out.push("  disabled · enable the dependency or remove the requirement");
                    out.fields("", &graph.origins[name], false);
                } else if dep.error.is_some() && !seen.contains(name) {
                    problem(out, roots, dep, &claims[name.as_str()]);
                }
                pending.push(dep);
            } else {
                out.push("  missing · restore the declaration or remove the requirement");
            }
        }
    }
}
