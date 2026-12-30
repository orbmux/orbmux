//! Merge repeated declarations, then visit dependencies before each owner.
mod composition;
use super::{config::Declarations, store};
#[cfg(test)]
pub(super) use composition::compose;
pub(super) use composition::{Claim, Claims, Origin, Origins};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Bundled,
    Git(String),
    Local(PathBuf),
    Personal(PathBuf),
    /// Persistent owner. The reviewed revision belongs to the loaded instance.
    Script {
        source: String,
        path: PathBuf,
    },
}

impl Source {
    pub(super) fn routes_for(&self, publisher: Option<&str>) -> bool {
        match self {
            Self::Personal(_) => publisher.is_none(),
            Self::Script { source, .. } => publisher == Some(source),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub lhs: String,
    pub command: String,
    pub desc: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub name: String,
    pub source: Source,
    pub requested: String,
    pub origin: PathBuf,
    pub enabled: bool,
    pub pin: bool,
    pub dev: bool,
    pub dependencies: Vec<String>,
    pub cmd: Vec<String>,
    pub keys: Vec<Key>,
    pub event: Vec<String>,
    pub opts: Option<serde_json::Value>,
    pub main: String,
    pub top_level: bool,
    pub error: Option<String>,
}

fn default_main(base: &str) -> String {
    base.trim_end_matches(".orbmux").replace('-', "_")
}

impl Node {
    // Use the same logical name for execution, grants and storage even if
    // the profile directory itself was reached through a symlink.
    pub(super) fn personal_entry(&self) -> PathBuf {
        super::config::PROFILE_SCRIPTS
            .iter()
            .find(|(owner, _)| *owner == self.name)
            .map_or_else(
                || PathBuf::from("plugin").join(&self.name),
                |(_, file)| PathBuf::from(file),
            )
    }

    pub(super) fn new(name: String, source: Source, origin: PathBuf) -> Self {
        Self {
            main: default_main(&name),
            name,
            source,
            origin,
            requested: "HEAD".into(),
            enabled: true,
            pin: false,
            dev: false,
            dependencies: vec![],
            cmd: vec![],
            keys: vec![],
            event: vec![],
            opts: None,
            top_level: true,
            error: None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub groups: Vec<Vec<String>>,
    pub diagnostics: Vec<String>,
    pub(super) selection_errors: BTreeMap<String, String>,
    pub(super) interface_error: Option<String>,
    pub(super) recommendations: BTreeMap<String, store::Entry>,
    // Keep the configuration approvals behind each running plugin separate
    // from the plugin's own code identity.
    pub(super) distributions: HashMap<String, BTreeSet<String>>,
    pub(super) reviewed: BTreeMap<String, super::trust::Identity>,
    local_roots: HashMap<String, PathBuf>,
    // Keep provenance out of Node equality and reload decisions.
    pub(super) origins: HashMap<String, Arc<Origins>>,
}

impl Graph {
    pub(super) fn selection_error(&self) -> Option<&str> {
        self.selection_errors
            .values()
            .next()
            .or(self.interface_error.as_ref())
            .map(String::as_str)
    }

    pub fn get(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.name == name)
    }

    /// A named reload follows consumers, never siblings using a common library.
    /// Seed aliases from the active configuration so a retargeted symlink
    /// cannot change which owners the client considers affected.
    pub fn affected_by(&self, name: &str) -> BTreeSet<String> {
        let mut affected = BTreeSet::from([name.to_owned()]);
        if let Some(root) = self.local_roots.get(name) {
            for (alias, path) in &self.local_roots {
                if path == root {
                    affected.insert(alias.clone());
                }
            }
        }
        // resolve() visits dependencies before consumers.
        for node in &self.nodes {
            if node.dependencies.iter().any(|d| affected.contains(d)) {
                affected.insert(node.name.clone());
            }
        }
        affected
    }
}

pub fn resolve(input: &Declarations) -> Graph {
    resolve_with_claims(input).0
}

pub(super) fn resolve_with_claims(input: &Declarations) -> (Graph, Claims<'_>) {
    let (mut graph, claims) =
        composition::compose_with_claims(input, &input.layers.iter().collect::<Vec<_>>());
    graph.reviewed.clone_from(&input.reviewed);
    if !input.layers.is_empty()
        && graph.selection_errors.is_empty()
        && let Err(error) = super::distribution::check_providers(input, &graph)
    {
        let message = format!("{error:#}");
        graph.diagnostics.push(message.clone());
        graph.interface_error = Some(message);
    }
    (graph, claims)
}

fn visit(
    name: &str,
    pending: &mut HashMap<String, Node>,
    chain: &mut Vec<String>,
    graph: &mut Graph,
) {
    let Some(mut node) = pending.remove(name) else {
        return;
    };
    chain.push(name.to_owned());
    for dep in &node.dependencies {
        let problem = if let Some(start) = chain.iter().position(|n| n == dep) {
            Some(format!(
                "dependency cycle: {} -> {dep}",
                chain[start..].join(" -> ")
            ))
        } else {
            visit(dep, pending, chain, graph);
            match graph.get(dep) {
                Some(dep) if !dep.enabled => Some(format!("{} is disabled", dep.name)),
                Some(dep) => dep.error.clone(),
                None => Some(format!("missing dependency {dep}")),
            }
        };
        if let Some(problem) = problem {
            node.error
                .get_or_insert_with(|| format!("{}: {name} -> {problem}", node.origin.display()));
        }
    }
    chain.pop();
    if let Some(error) = &node.error {
        graph.diagnostics.push(error.clone());
    }
    graph.nodes.push(node);
}

// Connected components of the undirected dependency graph are the units
// swapped on reload. Preserve activation order inside each component.
fn groups(nodes: &[Node]) -> Vec<Vec<String>> {
    let mut edges = HashMap::<&str, Vec<&str>>::new();
    for node in nodes {
        for dep in &node.dependencies {
            edges.entry(&node.name).or_default().push(dep);
            edges.entry(dep).or_default().push(&node.name);
        }
    }
    let mut visited = HashSet::new();
    let mut result = vec![];
    for node in nodes {
        if !visited.insert(node.name.as_str()) {
            continue;
        }
        let mut group = HashSet::new();
        let mut stack = vec![node.name.as_str()];
        while let Some(name) = stack.pop() {
            group.insert(name);
            for &dep in edges.get(name).into_iter().flatten() {
                if visited.insert(dep) {
                    stack.push(dep);
                }
            }
        }
        result.push(
            nodes
                .iter()
                .filter(|n| group.contains(n.name.as_str()))
                .map(|n| n.name.clone())
                .collect(),
        );
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::{config, paths::Roots};
    use std::fs;

    #[test]
    fn bare_dependencies_follow_their_configured_source_even_when_aliased() -> anyhow::Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        fs::write(
            roots.config.join("init.lua"),
            r#"require('plug').setup({
            { 'alice/a', dependencies = { 'alice/lib', 'bob/lib' } },
            { 'alice/lib', name = 'shared', tag = 'stable' },
            { 'bob/lib', branch = 'next' }
        })"#,
        )?;
        let graph = resolve(&config::read(&roots)?);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        assert_eq!(graph.get("a").unwrap().dependencies, ["shared", "lib"]);
        assert_eq!(graph.get("shared").unwrap().requested, "tag:stable");
        assert_eq!(graph.get("lib").unwrap().requested, "branch:next");
        Ok(())
    }

    #[test]
    fn invalid_configured_dependency_explains_which_field_failed() -> anyhow::Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        fs::write(
            roots.config.join("init.lua"),
            r#"require('plug').setup({
            { 'alice/a', dependencies = { 'alice/lib' } },
            { 'alice/lib', brnch = 'main' }
        })"#,
        )?;
        let graph = resolve(&config::read(&roots)?);
        let error = graph.get("a").unwrap().error.as_deref().unwrap();
        assert!(
            error.contains("brnch") && error.contains("lib") && error.contains("a ->"),
            "{error}"
        );
        Ok(())
    }

    #[test]
    fn aliases_and_cycles() -> anyhow::Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let dir = roots.config.join("lua/plugins");
        fs::create_dir_all(&dir)?;
        fs::write(
            roots.config.join("init.lua"),
            r#"require("plug").setup("plugins")"#,
        )?;
        fs::write(
            dir.join("a.lua"),
            r#"return {
            "alice/widget", {"alice/a", dependencies={"alice/lib"}},
            {"alice/b", dependencies={"alice/lib"}}, {"alice/lib", tag="v1"},
            {"alice/c", dependencies={{"alice/d", dependencies={"alice/c"}}}},
            {"alice/no", enabled=false}, {"alice/blocked", dependencies={"alice/no"}},
            "alice/other" }"#,
        )?;
        fs::write(dir.join("b.lua"), r#"return {"bob/widget"}"#)?;
        let graph = resolve(&config::read(&roots)?);
        let conflict = graph.get("widget").unwrap().error.as_deref().unwrap();
        assert!(
            conflict.contains("a.lua") && conflict.contains("b.lua"),
            "{conflict}"
        );
        let cycle = graph.get("c").unwrap().error.as_deref().unwrap();
        assert!(
            cycle.contains("c -> d -> c") && cycle.contains("a.lua"),
            "{cycle}"
        );
        assert!(
            graph
                .get("blocked")
                .unwrap()
                .error
                .as_deref()
                .unwrap()
                .contains("disabled")
        );
        assert!(graph.get("other").unwrap().error.is_none());
        assert_eq!(graph.nodes.iter().filter(|n| n.name == "lib").count(), 1);
        assert_eq!(graph.get("lib").unwrap().requested, "tag:v1");
        assert_eq!(
            graph
                .groups
                .iter()
                .find(|g| g.iter().any(|name| name == "a"))
                .unwrap(),
            &["lib", "a", "b"]
        );
        fs::write(dir.join("b.lua"), r#"return {{"bob/widget", name="fork"}}"#)?;
        let graph = resolve(&config::read(&roots)?);
        assert!(graph.get("widget").unwrap().error.is_none());
        assert!(graph.get("fork").unwrap().error.is_none());
        Ok(())
    }

    #[test]
    fn malformed_specs_do_not_hide_independent_plugins() -> anyhow::Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        fs::write(
            roots.config.join("init.lua"),
            r#"require("plug").setup({
            {"alice/a", bogus = 3}, {"alice/b", tag = "v1", branch = "x"},
            {"alice/c", commit = "abc"}, {"alice/d", tag = "bad..ref"},
            {"alice/e", opts = { invalid = function() end }},
            {"alice/f", dependencies={"alice/a"}}, {"alice/g", cmd="Plug"},
            {"alice/h", keys={{"x","y"}}}, {"alice/i", event="Wrong"},
            {"alice/j", pin="true"}, {"alice/k", tag="a"}, {"alice/k", tag="b"},
            "https://user:secret@example.com/lib.git", "alice/ok"
        })"#,
        )?;
        let graph = resolve(&config::read(&roots)?);
        let diagnostics = graph.diagnostics.join(" ");
        assert!(!diagnostics.contains("secret"));
        assert!(diagnostics.contains("bogus"), "{diagnostics}");
        for name in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"] {
            assert!(graph.get(name).unwrap().error.is_some(), "{name}");
        }
        assert!(graph.get("ok").unwrap().error.is_none());
        Ok(())
    }
}

#[cfg(test)]
mod composition_tests;

#[cfg(test)]
mod selection_tests;
