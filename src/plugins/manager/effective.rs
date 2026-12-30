//! Summarize the composed profile alongside the upstream Git diff. Reviewers
//! need the fields that change, never their option values or script bodies.
use super::{Declarations, Graph, Node, Source, config};
use crate::plugins::graph::Origins;
use config::{ProviderChoice, Spec};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn safe(name: &str) -> &str {
    if config::valid_plugin_name(name) {
        name
    } else {
        "[hidden]"
    }
}

fn role(input: &Declarations, slot: &str) -> String {
    let choice = match slot {
        "home" if input.layout.is_some() => return "layout".into(),
        "home" => &input.dashboard,
        "reader" => &input.reader,
        "composer" => &input.composer,
        _ => unreachable!(),
    };
    match choice {
        Some(ProviderChoice::Disabled) => "disabled".into(),
        Some(ProviderChoice::Plugin(view)) if !view.plugin.starts_with("bundled/") => {
            format!("{}/{}", safe(&view.plugin), safe(&view.view))
        }
        _ => "bundled".into(),
    }
}

fn upstream_role(input: &Declarations, slot: &str) -> Option<String> {
    input
        .layers
        .iter()
        .rev()
        .find(|layer| layer.interface_files.contains_key(slot))
        .map(|layer| role(layer, slot))
}

fn interfaces(old: &Declarations, input: &Declarations, lines: &mut Vec<String>) {
    for (slot, label) in [
        ("home", "Dashboard"),
        ("reader", "Reader"),
        ("composer", "Composer"),
    ] {
        let before = role(old, slot);
        let after = role(input, slot);
        if before != after {
            lines.push(format!("{label} {before} -> {after}"));
        } else if input
            .interface_files
            .get(slot)
            .is_some_and(|p| p.starts_with(&input.root))
            && upstream_role(old, slot) != upstream_role(input, slot)
        {
            lines.push(format!("Personal override kept · {label}"));
        }
    }
    // review_interfaces lists the resulting windows, scripts and allowed edges.
    for (changed, message) in [
        (old.layout != input.layout, "Layout changed"),
        (old.placements != input.placements, "Placements changed"),
        (old.styles != input.styles, "Styles changed"),
        (old.tabs != input.tabs, "Tabs changed"),
        (
            old.attachment != input.attachment || old.attachment_source != input.attachment_source,
            "Permissions changed · foreground attachment",
        ),
        (
            old.connections != input.connections
                || old.connections_source != input.connections_source,
            "Permissions changed · window connections",
        ),
    ] {
        if changed {
            lines.push(message.into());
        }
    }
}

// Limit the number of paths produced by a large options table. Membership
// changes, permission changes and the actual revisions remain visible.
const MAX_FIELDS: usize = 32;

fn child(path: &str, key: &str) -> String {
    let key = safe(key);
    if path.len() + key.len() > 192 {
        return "[long field path]".into();
    }
    if key.contains('.') {
        format!(r#"{path}["{key}"]"#)
    } else {
        format!("{path}.{key}")
    }
}

fn options(
    before: Option<&Value>,
    after: Option<&Value>,
    path: &str,
    changed: &mut BTreeSet<String>,
) {
    if before == after || changed.len() > MAX_FIELDS {
        return;
    }
    // Lists and changes of type replace the whole value. Ordinary maps merge
    // recursively, so a change to one sibling must not implicate the others.
    let empty = serde_json::Map::new();
    let (left, right) = match (before, after) {
        (Some(Value::Object(left)), Some(Value::Object(right))) => (left, right),
        (Some(Value::Object(left)), None) if !left.is_empty() => (left, &empty),
        (None, Some(Value::Object(right))) if !right.is_empty() => (&empty, right),
        _ => {
            changed.insert(path.to_owned());
            return;
        }
    };
    for key in left
        .keys()
        .chain(right.keys().filter(|k| !left.contains_key(*k)))
    {
        if changed.len() > MAX_FIELDS {
            break;
        }
        options(left.get(key), right.get(key), &child(path, key), changed);
    }
}

fn overrides(input: &Declarations, history: &Origins, path: &str, kept: &mut BTreeSet<String>) {
    if kept.len() > MAX_FIELDS {
        return;
    }
    if history
        .winner
        .as_ref()
        .is_some_and(|w| w.root == input.root)
        && history.displaced.iter().any(|d| d.root != input.root)
        && !history.children.values().any(|c| c.winner.is_some())
    {
        kept.insert(path.to_owned());
    }
    for (key, field) in &history.children {
        if kept.len() > MAX_FIELDS {
            break;
        }
        overrides(input, field, &child(path, key), kept);
    }
}

fn fields(lines: &mut Vec<String>, name: &str, label: &str, paths: BTreeSet<String>) {
    let omitted = paths.len() > MAX_FIELDS;
    for path in paths.into_iter().take(MAX_FIELDS) {
        lines.push(format!("{label} {name} · {path}"));
    }
    if omitted {
        lines.push(format!("{name} · more settings omitted, inspect the diff"));
    }
}

fn settings(old: &Node, node: &Node, lines: &mut Vec<String>) {
    let name = safe(&node.name);
    if node.enabled != old.enabled {
        let state = if node.enabled { "Enabled" } else { "Disabled" };
        lines.push(format!("{state} {name}"));
    }
    if node.dependencies != old.dependencies {
        let list = |deps: &[String]| {
            if deps.is_empty() {
                return "none".into();
            }
            deps.iter().map(|d| safe(d)).collect::<Vec<_>>().join(", ")
        };
        lines.push(format!(
            "Dependencies {name} · {} -> {}",
            list(&old.dependencies),
            list(&node.dependencies)
        ));
    }
    let mut changed = BTreeSet::new();
    for (field, different) in [
        ("source", old.source != node.source),
        ("requested", old.requested != node.requested),
        ("pin", old.pin != node.pin),
        ("dev", old.dev != node.dev),
        ("main", old.main != node.main),
        ("keys", old.keys != node.keys),
        ("cmd", old.cmd != node.cmd),
        ("event", old.event != node.event),
        ("top-level declaration", old.top_level != node.top_level),
    ] {
        if different {
            changed.insert(field.to_owned());
        }
    }
    options(old.opts.as_ref(), node.opts.as_ref(), "opts", &mut changed);
    fields(lines, name, "Changed", changed);
}

fn upstream(input: &Declarations) -> BTreeMap<&str, Vec<&Spec>> {
    let mut plugins = BTreeMap::<_, Vec<_>>::new();
    for layer in &input.layers {
        for spec in layer.specs.iter().filter(|s| !s.excluded) {
            plugins.entry(spec.name()).or_default().push(spec);
        }
    }
    plugins
}

pub(super) fn review(
    old: &Declarations,
    prior: &Graph,
    input: &Declarations,
    graph: &Graph,
    lines: &mut Vec<String>,
) {
    let start = lines.len();
    interfaces(old, input, lines);
    let before = upstream(old);
    let after = upstream(input);
    for old_node in &prior.nodes {
        if graph.get(&old_node.name).is_none() {
            lines.push(format!("Removed {}", safe(&old_node.name)));
        }
    }
    for node in &graph.nodes {
        let name = safe(&node.name);
        let Some(old_node) = prior.get(&node.name) else {
            let state = if node.enabled { "" } else { " · disabled" };
            lines.push(format!("Added {name}{state}"));
            continue;
        };
        let left = before.get(node.name.as_str());
        let right = after.get(node.name.as_str());
        let lost_publisher = prior.distributions.get(&node.name).is_some_and(|owners| {
            graph
                .distributions
                .get(&node.name)
                .is_none_or(|new| !owners.is_subset(new))
        });
        if old_node.source == node.source
            && (lost_publisher || old_node.top_level && !node.top_level)
        {
            lines.push(format!("Kept {name} · still declared or required"));
        }
        settings(old_node, node, lines);
        // Inspect both histories. An upstream setting can be added, changed
        // or dropped while the personal choice keeps the effective value.
        if left != right {
            let mut kept = BTreeSet::new();
            for (root, g) in [(old, prior), (input, graph)] {
                if let Some(history) = g.origins.get(&node.name) {
                    for (key, field) in &history.children {
                        if !matches!(key.as_str(), "name" | "source" | "dependencies") {
                            overrides(root, field, key, &mut kept);
                        }
                    }
                }
            }
            for spec in input
                .specs
                .iter()
                .filter(|s| s.name() == node.name && s.top_level)
            {
                if spec.inherit == Some(false) {
                    kept.insert("inherit=false".into());
                }
                if spec.resolve == Some(true) {
                    kept.insert("resolve=true".into());
                }
                if spec.enabled == Some(false) {
                    kept.insert("enabled".into());
                }
            }
            fields(lines, name, "Personal override kept ·", kept);
        }
        if let Source::Script { source, .. } = &node.source
            && prior.reviewed.get(source) != graph.reviewed.get(source)
        {
            lines.push(format!("Script revision changed · {name}"));
        }
    }
    if start < lines.len() {
        lines.insert(start, "Effective changes".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::graph;
    use anyhow::Result;
    use std::path::PathBuf;

    fn profile(personal: &str, body: &str) -> Result<(Declarations, Graph)> {
        let read = |root, source: &str| {
            config::downloaded(
                root,
                &BTreeMap::from([(
                    PathBuf::from("init.lua"),
                    format!("local p=require('plug')\n{source}").into_bytes(),
                )]),
            )
        };
        let mut input = read("/profile", personal)?;
        let url = "https://github.com/alice/setup.git";
        let mut layer = read(url, body)?;
        layer.publishers.insert(url.to_owned());
        input.layers.push(layer);
        config::compose_interfaces(&mut input)?;
        let graph = graph::resolve(&input);
        assert!(graph.diagnostics.is_empty(), "{:?}", graph.diagnostics);
        Ok((input, graph))
    }

    fn changes(personal: &str, before: &str, after: &str) -> Result<String> {
        let (old, prior) = profile(personal, before)?;
        let (input, graph) = profile(personal, after)?;
        let mut lines = vec![];
        review(&old, &prior, &input, &graph, &mut lines);
        Ok(lines.join("\n"))
    }

    #[test]
    fn compares_effective_fields_and_shows_personal_choices_without_values() -> Result<()> {
        let report = changes(
            r#"p.setup({{"team/board",opts={preview="PRIVATE"}},"team/shared"})"#,
            r#"p.setup({{"team/board",opts={preview=true,display={sort=1}},dependencies={"team/lib"}},
                "team/removed","team/shared"})
                p.dashboard({plugin="board",view="old"})"#,
            r#"p.setup({{"team/board",opts={preview=false,display={sort=2},["PRIVATE@host"]="PRIVATE",["a.b"]="PRIVATE"},
                    dependencies={"team/added"},keys={{"<prefix>B","<cmd>Board<cr>",desc="PRIVATE"}}}})
                p.dashboard({plugin="board",view="new"})"#,
        )?;
        for part in [
            "Dashboard board/old -> board/new",
            "Added added",
            "Removed removed",
            "Removed lib",
            "Kept shared",
            "Dependencies board",
            "Changed board · opts.display.sort",
            "Changed board · opts[\"a.b\"]",
            "Changed board · keys",
            "Personal override kept · board · opts.preview",
        ] {
            assert!(report.contains(part), "missing {part} in {report}");
        }
        for hidden in [
            "PRIVATE",
            "Changed board · opts.preview",
            "Removed shared",
            "/profile",
        ] {
            assert!(!report.contains(hidden), "{report}");
        }
        Ok(())
    }

    #[test]
    fn exposes_a_masked_change_even_when_no_effective_value_moves() -> Result<()> {
        let personal = r#"p.setup({{"team/board",opts={view={width=41}}}}) p.reader(false)"#;
        let before = r#"p.setup({{"team/board",opts={view={width=2}}}}) p.reader(false)"#;
        let after = r#"p.setup({{"team/board",opts={view={width=4}}}}) p.reader("bundled")"#;
        assert!(changes(personal, before, before)?.is_empty());
        let report = changes(personal, before, after)?;
        assert!(
            report.contains("Personal override kept · board · opts.view.width"),
            "{report}"
        );
        assert!(
            report.contains("Personal override kept · Reader"),
            "{report}"
        );
        assert!(
            !report.contains("Changed board") && !report.contains("Reader disabled ->"),
            "{report}"
        );
        Ok(())
    }

    #[test]
    fn names_changed_leaf_settings_and_shared_dependencies() -> Result<()> {
        let report = changes(
            r#"p.setup({{"team/extra",dependencies={"team/lib"}}})"#,
            r#"p.setup({{"team/board",dependencies={"team/lib"}}})"#,
            r#"p.setup({{"team/board",opts={view={width=41}}}})"#,
        )?;
        assert!(report.contains("Kept lib"), "{report}");
        assert!(
            report.contains("Changed board · opts.view.width"),
            "{report}"
        );
        Ok(())
    }

    #[test]
    fn reports_routing_and_version_changes_even_when_the_owner_stays() -> Result<()> {
        let report = changes(
            "",
            r#"p.setup({{"team/board",tag="old"}})"#,
            r#"p.setup({{"team/board",tag="new"}})
               p.attach({script="route.lua"})
               p.reader(false)"#,
        )?;
        for part in [
            "Permissions changed",
            "Reader bundled -> disabled",
            "Changed board · requested",
        ] {
            assert!(report.contains(part), "{report}");
        }
        Ok(())
    }
}
