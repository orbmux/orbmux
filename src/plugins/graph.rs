//! Merge repeated declarations, then visit dependencies before each owner.
use super::config::Declarations;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Git(String),
    Local(PathBuf),
    Personal(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub lhs: String,
    pub rhs: String,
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
    pub dependencies: Vec<String>,
    pub cmd: Vec<String>,
    pub keys: Vec<Key>,
    pub event: Vec<String>,
    pub opts: Option<serde_json::Value>,
    pub main: String,
    pub top_level: bool,
    pub error: Option<String>,
    pub(super) bare: bool,
}

impl Node {
    pub(super) fn new(name: String, source: Source, origin: PathBuf) -> Self {
        Self {
            main: name.trim_end_matches(".orbmux").replace('-', "_"),
            name,
            source,
            origin,
            requested: "HEAD".into(),
            enabled: true,
            pin: false,
            dependencies: vec![],
            cmd: vec![],
            keys: vec![],
            event: vec![],
            opts: None,
            top_level: true,
            error: None,
            bare: false,
        }
    }

    fn merge(&mut self, mut other: Node) {
        let top_level = self.top_level || other.top_level;
        if self.source == other.source && self.error.is_none() && other.error.is_none() {
            if self.bare {
                *self = other;
                self.top_level = top_level;
                return;
            }
            other.top_level = self.top_level;
            let origin = other.origin.clone();
            other.origin.clone_from(&self.origin);
            if other.bare || other == *self {
                self.top_level = top_level;
                return;
            }
            other.origin = origin;
        }
        let name = &self.name;
        self.error.get_or_insert_with(|| {
            format!(
                "conflicting declarations for {name} in {} and {}",
                self.origin.display(),
                other.origin.display()
            )
        });
        self.top_level = top_level;
    }
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub groups: Vec<Vec<String>>,
    pub diagnostics: Vec<String>,
}

impl Graph {
    pub fn get(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().find(|node| node.name == name)
    }
}

pub fn resolve(input: &Declarations) -> Graph {
    let mut pending = HashMap::<String, Node>::new();
    let mut roots = vec![];
    for node in &input.specs {
        if node.top_level {
            roots.push(node.name.clone());
        }
        if let Some(first) = pending.get_mut(&node.name) {
            first.merge(node.clone());
        } else {
            pending.insert(node.name.clone(), node.clone());
        }
    }
    let mut graph = Graph {
        diagnostics: input.diagnostics.clone(),
        ..Graph::default()
    };
    for name in roots {
        visit(&name, &mut pending, &mut vec![], &mut graph);
    }
    graph.groups = groups(&graph.nodes);
    graph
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
