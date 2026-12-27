//! Compose independently evaluated roots. Imports within a root still have
//! the original duplicate rules. Only settings can use precedence.
use super::{Graph, Node, Source, groups, visit};
use crate::plugins::config::{Declarations, MAX_TRIGGERS, Spec};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::plugins) struct Origin {
    pub root: PathBuf,
    pub file: PathBuf,
}

// Keep paths segmented: opts["display.style"] and opts.display.style differ.
// Lists and scalars are atomic. No option values are stored in the history.
#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::plugins) struct Origins {
    pub winner: Option<Arc<Origin>>,
    pub displaced: Vec<Arc<Origin>>,
    pub children: BTreeMap<String, Origins>,
}

impl Origins {
    fn field(&mut self, key: &str) -> &mut Self {
        self.children.entry(key.to_owned()).or_default()
    }

    fn set(&mut self, origin: &Arc<Origin>) {
        if let Some(old) = self.winner.replace(origin.clone()) {
            self.displaced.push(old);
        }
    }

    fn assign<T: Clone>(
        &mut self,
        key: &str,
        value: &Option<T>,
        target: &mut T,
        origin: &Arc<Origin>,
    ) {
        if let Some(value) = value {
            target.clone_from(value);
            self.field(key).set(origin);
        }
    }

    fn clear(&mut self) {
        if let Some(old) = self.winner.take() {
            self.displaced.push(old);
        }
        for child in self.children.values_mut() {
            child.clear();
        }
    }
}

fn options(current: &mut Value, next: &Value, history: &mut Origins, origin: &Arc<Origin>) {
    if let Value::Object(map) = next
        && !map.is_empty()
    {
        if !current.is_object() {
            *current = Value::Object(Default::default());
        }
        for (key, value) in map {
            options(&mut current[key], value, history.field(key), origin);
        }
    } else {
        history.clear();
        current.clone_from(next);
    }
    history.set(origin);
}

// A duplicate inside one root must have the same effective settings, even
// when one spelling explicitly supplies defaults. Ignore origin and depth.
fn equivalent(a: &Spec, b: &Spec, names: &[&str]) -> bool {
    a.source == b.source
        && a.inherit.unwrap_or(true) == b.inherit.unwrap_or(true)
        && a.enabled.unwrap_or(true) == b.enabled.unwrap_or(true)
        && a.pin.unwrap_or(false) == b.pin.unwrap_or(false)
        && a.dev.unwrap_or(false) == b.dev.unwrap_or(false)
        && a.requested == b.requested
        && a.opts == b.opts
        && a.cmd.as_deref().unwrap_or_default() == b.cmd.as_deref().unwrap_or_default()
        && a.event.as_deref().unwrap_or_default() == b.event.as_deref().unwrap_or_default()
        && a.keys.as_deref().unwrap_or_default() == b.keys.as_deref().unwrap_or_default()
        && (a.main == b.main || {
            let default = super::default_main(&a.base);
            a.main.as_ref().unwrap_or(&default) == b.main.as_ref().unwrap_or(&default)
        })
        && edges(a, names) == edges(b, names)
}

fn edges<'a>(spec: &Spec, names: &[&'a str]) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    spec.dependencies
        .iter()
        .flatten()
        .map(|&i| names[i])
        .filter(|name| seen.insert(*name))
        .collect()
}

fn conflict(node: &mut Node, previous: Option<&Spec>, other: &Spec) {
    let first = previous.map_or(&node.origin, |spec| &spec.origin);
    node.error.get_or_insert_with(|| {
        format!(
            "conflicting declarations for {} in {} and {}",
            node.name,
            first.display(),
            other.origin.display()
        )
    });
}

fn request(node: &mut Node, history: &mut Origins, requested: &str, origin: &Arc<Origin>) {
    let field = history.field("requested");
    if let Some(first) = &field.winner
        && node.requested != requested
    {
        node.error.get_or_insert_with(|| {
            format!(
                "conflicting revisions for {} in {} and {}",
                node.name,
                first.root.join(&first.file).display(),
                origin.root.join(&origin.file).display()
            )
        });
    } else {
        requested.clone_into(&mut node.requested);
        field.set(origin);
    }
}

fn initial(spec: &Spec, name: &str) -> Node {
    let mut node = Node::new(spec.base.clone(), spec.source.clone(), spec.origin.clone());
    node.name = name.to_owned();
    node.top_level = false;
    node
}

fn apply(
    node: &mut Node,
    spec: &Spec,
    names: &[&str],
    history: &mut Origins,
    origin: &Arc<Origin>,
) {
    if let Some(error) = &spec.error {
        node.error.get_or_insert_with(|| error.clone());
        return;
    }
    if spec.bare && history.winner.is_some() {
        return;
    }
    if spec.inherit == Some(false) {
        let mut fresh = initial(spec, &node.name);
        fresh.top_level = node.top_level;
        fresh.error = node.error.take();
        *node = fresh;
        history.clear();
    }
    node.origin.clone_from(&spec.origin);
    history.set(origin);
    history.field("source").set(origin);
    if spec.alias.is_some() {
        history.field("name").set(origin);
    }
    if spec.inherit.is_some() {
        history.field("inherit").set(origin);
    }
    if spec.top_level
        && let Some(requested) = &spec.requested
    {
        request(node, history, requested, origin);
    }
    history.assign("enabled", &spec.enabled, &mut node.enabled, origin);
    history.assign("pin", &spec.pin, &mut node.pin, origin);
    history.assign("dev", &spec.dev, &mut node.dev, origin);
    history.assign("main", &spec.main, &mut node.main, origin);
    history.assign("cmd", &spec.cmd, &mut node.cmd, origin);
    history.assign("event", &spec.event, &mut node.event, origin);
    history.assign("keys", &spec.keys, &mut node.keys, origin);
    if let Some(opts) = &spec.opts {
        options(
            node.opts.get_or_insert(Value::Null),
            opts,
            history.field("opts"),
            origin,
        );
    }
    if spec.dependencies.is_some() {
        let deps = history.field("dependencies");
        deps.set(origin);
        for dep in edges(spec, names) {
            let edge = deps.field(dep);
            if edge.winner.is_none() {
                node.dependencies.push(dep.to_owned());
                edge.set(origin);
            }
        }
    }
}

// A root's own alias wins. Only borrow an alias from elsewhere when the
// declaring root has no owner and the other roots agree on one name.
fn aliases<'a>(specs: impl Iterator<Item = &'a Spec>) -> HashMap<&'a Source, Option<&'a str>> {
    let mut names = HashMap::new();
    for spec in specs.filter(|s| s.top_level) {
        let name = Some(spec.name());
        let configured = names.entry(&spec.source).or_insert(name);
        if *configured != name {
            *configured = None;
        }
    }
    names
}

struct Layer<'a> {
    input: &'a Declarations,
    names: Vec<&'a str>,
    active: Vec<bool>,
}

// The reader stores children before parents. Walk backwards so a later
// takeover drops the previous owner's nested specs, even if another plugin
// still references the same library. Keep the owner itself for diagnostics.
fn layers<'a>(personal: &'a Declarations, distributions: &[&'a Declarations]) -> Vec<Layer<'a>> {
    let inputs = distributions.iter().copied().chain([personal]);
    let shared = aliases(inputs.clone().flat_map(|root| &root.specs));
    let mut replaced = HashSet::new();
    let mut layers = vec![];
    for (index, input) in inputs.rev().enumerate() {
        // Only the personal root may contribute auto-trusted scripts.
        let personal_root = index == 0;
        let local = aliases(input.specs.iter());
        let names: Vec<_> = input
            .specs
            .iter()
            .map(|spec| {
                if spec.top_level || !spec.bare {
                    return spec.name();
                }
                local
                    .get(&spec.source)
                    .or_else(|| shared.get(&spec.source))
                    .copied()
                    .flatten()
                    .unwrap_or(spec.name())
            })
            .collect();
        let mut active = vec![false; input.specs.len()];
        for (i, spec) in input.specs.iter().enumerate().rev() {
            if !personal_root && matches!(spec.source, Source::Personal(_)) {
                continue;
            }
            active[i] |= spec.top_level;
            if active[i] && !replaced.contains(&(names[i], &spec.source)) {
                for &dep in spec.dependencies.iter().flatten() {
                    active[dep] = true;
                }
            }
        }
        for (i, spec) in input.specs.iter().enumerate() {
            if active[i] && spec.inherit == Some(false) && spec.error.is_none() {
                replaced.insert((names[i], &spec.source));
            }
        }
        layers.push(Layer {
            input,
            names,
            active,
        });
    }
    layers.reverse();
    layers
}

pub(in crate::plugins) fn compose(
    personal: &Declarations,
    distributions: &[&Declarations],
) -> Graph {
    let layers = layers(personal, distributions);
    let mut graph = Graph::default();
    let mut pending = HashMap::<String, Node>::new();
    let mut histories = HashMap::<String, Origins>::new();
    let mut requirements = vec![];
    let mut roots = vec![];
    for layer in &layers {
        let Layer {
            input,
            names,
            active,
        } = layer;
        graph.diagnostics.extend_from_slice(&input.diagnostics);
        let mut configured = HashMap::<&str, &Spec>::new();
        for (i, spec) in input.specs.iter().enumerate() {
            if !active[i] {
                continue;
            }
            let name = names[i];
            if spec.top_level {
                roots.push(name);
            }
            let node = pending
                .entry(name.to_owned())
                .or_insert_with(|| initial(spec, name));
            node.top_level |= spec.top_level;
            if node.source != spec.source {
                conflict(node, None, spec);
                continue;
            }
            if !spec.bare
                && let Some(previous) = configured.insert(name, spec)
                && !equivalent(previous, spec, names)
            {
                conflict(node, Some(previous), spec);
                continue;
            }
            let origin = Arc::new(Origin {
                root: input.root.clone(),
                file: spec
                    .origin
                    .strip_prefix(&input.root)
                    .unwrap_or(&spec.origin)
                    .to_owned(),
            });
            let history = histories.entry(name.to_owned()).or_default();
            apply(node, spec, names, history, &origin);
            if !spec.top_level
                && let Some(reference) = &spec.requested
            {
                requirements.push((name, reference, origin));
            }
        }
    }
    // A replacement may reset owner advice. An explicit requirement from a
    // retained consumer must still hold regardless of the declaration order.
    for (name, reference, origin) in requirements {
        let node = pending.get_mut(name).unwrap();
        request(node, histories.get_mut(name).unwrap(), reference, &origin);
    }
    for node in pending.values_mut() {
        if node.cmd.len() + node.event.len() + node.keys.len() > MAX_TRIGGERS {
            node.error.get_or_insert_with(|| {
                format!(
                    "{}: {}: too many plugin triggers",
                    node.origin.display(),
                    node.name
                )
            });
        }
    }
    for name in roots {
        visit(name, &mut pending, &mut vec![], &mut graph);
    }
    for node in &graph.nodes {
        if let Some(history) = histories.remove(&node.name) {
            graph.origins.insert(node.name.clone(), Arc::new(history));
        }
        if let Source::Local(path) = &node.source
            && let Some(root) = layers
                .iter()
                .rev()
                .find_map(|layer| layer.input.local_paths.get(path))
                .and_then(Option::as_ref)
        {
            graph.local_roots.insert(node.name.clone(), root.clone());
        }
    }
    graph.groups = groups(&graph.nodes);
    graph
}
