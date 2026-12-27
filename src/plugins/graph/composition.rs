//! Compose independently evaluated roots. Imports within a root still have
//! the original duplicate rules. Only settings can use precedence.
mod selection;
use super::{Graph, Node, Source, groups, visit};
use crate::plugins::config::{Declarations, MAX_TRIGGERS, Spec};
pub(in crate::plugins) use selection::Claim;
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

fn conflict(node: &mut Node, previous: &Spec, other: &Spec) {
    node.error.get_or_insert_with(|| {
        format!(
            "conflicting declarations for {} in {} and {}",
            node.name,
            previous.origin.display(),
            other.origin.display()
        )
    });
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
    if spec.resolve.is_some() {
        history.field("resolve").set(origin);
    }
    if spec.api.is_some() {
        history.field("api").set(origin);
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
    consumer: Vec<Option<&'a str>>,
    personal: bool,
}

// The reader stores children before parents. Walk backwards so a later
// takeover drops the previous owner's nested specs, even if another plugin
// still references the same library. Keep the owner itself for diagnostics.
fn layers<'a>(
    personal: &'a Declarations,
    distributions: &[&'a Declarations],
    choices: &HashMap<&str, &Spec>,
) -> Vec<Layer<'a>> {
    let inputs = distributions.iter().copied().chain([personal]);
    let owners = inputs.clone().flat_map(|root| &root.specs).filter(|s| {
        s.top_level
            && !s.excluded
            && choices
                .get(s.name())
                .is_none_or(|choice| choice.source == s.source)
    });
    // Keep local aliases for hard dependency checks, but a rejected alias
    // cannot redirect another root's bare dependency.
    let shared = aliases(owners.clone());
    let mut enabled = HashMap::new();
    for spec in owners.filter(|s| s.error.is_none()) {
        if spec.enabled.is_some() || spec.inherit == Some(false) {
            enabled.insert((spec.name(), &spec.source), spec.enabled.unwrap_or(true));
        }
    }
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
                if spec.top_level || spec.alias.is_some() || !spec.bare {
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
        let mut consumer = vec![None; input.specs.len()];
        for (i, spec) in input.specs.iter().enumerate().rev() {
            if spec.excluded || (!personal_root && matches!(spec.source, Source::Personal(_))) {
                continue;
            }
            // Reject the whole subtree, not just the owner's settings.
            // Keep a retained consumer's incompatible edge for validation.
            if choices
                .get(names[i])
                .is_some_and(|choice| choice.source != spec.source)
                && !(personal_root && spec.top_level)
            {
                continue;
            }
            active[i] |= spec.top_level;
            let key = (names[i], &spec.source);
            let disabled = enabled.get(&key).copied().or(spec.enabled) == Some(false);
            if active[i] && !replaced.contains(&key) && !disabled {
                for &dep in spec.dependencies.iter().flatten() {
                    active[dep] = true;
                    consumer[dep] = Some(names[i]);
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
            consumer,
            personal: personal_root,
        });
    }
    layers.reverse();
    layers
}

#[cfg(test)]
pub(in crate::plugins) fn compose(
    personal: &Declarations,
    distributions: &[&Declarations],
) -> Graph {
    compose_with_claims(personal, distributions).0
}

// Inspection can borrow both sides of a failed selection until the profile
// is dropped. Runtime graphs retain only the value-free field history.
pub(in crate::plugins) type Claims<'a> = HashMap<&'a str, Vec<Claim<'a>>>;

pub(super) fn compose_with_claims<'a>(
    personal: &'a Declarations,
    distributions: &[&'a Declarations],
) -> (Graph, Claims<'a>) {
    let choices: HashMap<_, _> = personal
        .specs
        .iter()
        .filter(|s| s.top_level && s.resolve == Some(true) && s.error.is_none())
        .map(|s| (s.name(), s))
        .collect();
    let layers = layers(personal, distributions, &choices);
    let mut graph = Graph::default();
    let mut pending = HashMap::<String, Node>::new();
    let mut histories = HashMap::<String, Origins>::new();
    let mut claims = HashMap::<&str, Vec<Claim>>::new();
    let mut roots = vec![];
    for layer in &layers {
        let Layer {
            input,
            names,
            active,
            consumer,
            personal,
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
            let origin = Arc::new(Origin {
                root: input.root.clone(),
                file: spec
                    .origin
                    .strip_prefix(&input.root)
                    .unwrap_or(&spec.origin)
                    .to_owned(),
            });
            let advice = input
                .published
                .get(name)
                .into_iter()
                .flatten()
                .map(|(root, entry)| (root.as_path(), entry))
                .filter(|(_, entry)| {
                    !personal && matches!(&spec.source,Source::Git(url) if url == &entry.source)
                })
                .collect();
            claims.entry(name).or_default().push(Claim {
                spec,
                origin: origin.clone(),
                consumer: consumer[i],
                personal: *personal,
                advice,
            });
            if choices
                .get(name)
                .is_some_and(|choice| choice.source != spec.source)
            {
                continue;
            }
            let node = pending
                .entry(name.to_owned())
                .or_insert_with(|| initial(spec, name));
            node.top_level |= spec.top_level;
            if node.source != spec.source {
                continue;
            }
            if !spec.bare
                && let Some(previous) = configured.insert(name, spec)
                && !equivalent(previous, spec, names)
            {
                conflict(node, previous, spec);
                continue;
            }
            if spec.inherit == Some(false) {
                graph.distributions.remove(name);
            }
            if !input.publishers.is_empty() {
                graph
                    .distributions
                    .entry(name.to_owned())
                    .or_default()
                    .extend(input.publishers.iter().cloned());
            }
            let history = histories.entry(name.to_owned()).or_default();
            apply(node, spec, names, history, &origin);
        }
    }
    for node in pending.values_mut() {
        let history = histories.get_mut(&node.name).unwrap();
        if !node.enabled {
            node.dependencies.clear();
        }
        if let Err(message) =
            selection::select(node, history, &claims[node.name.as_str()], &mut graph)
        {
            graph
                .selection_errors
                .insert(node.name.clone(), message.clone());
            node.error = Some(message);
        }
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
    (graph, claims)
}
