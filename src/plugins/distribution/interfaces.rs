//! Filenames are public selectors. They must resolve to one executable
//! owner before any precedence rule can apply or any Lua script can run.
use super::{BTreeMap, Declarations, Path, PathBuf, Result, Source, config, ensure};
use anyhow::Context;
use config::{ProviderChoice, Spec};

pub(in crate::plugins) fn scripts(
    source: &str,
    files: &BTreeMap<PathBuf, Vec<u8>>,
    input: &mut Declarations,
) -> Result<()> {
    for path in files
        .keys()
        .filter(|p| p.starts_with("plugin") && p.extension().is_some_and(|ext| ext == "lua"))
    {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("invalid script name")?;
        ensure!(
            path.parent() == Some(Path::new("plugin"))
                && !name.contains(char::is_control)
                && config::valid_owner(name),
            "expected plugin/NAME.lua · rename {}",
            path.display()
        );
        input.specs.push(Spec::new(
            name.to_owned(),
            Source::Script {
                source: source.into(),
                path: path.clone(),
            },
            input.root.join(path),
        ));
    }
    Ok(())
}

pub(super) fn check_owners(input: &Declarations) -> Result<()> {
    let mut owners = BTreeMap::<&str, &Spec>::new();
    for spec in input
        .layers
        .iter()
        .chain([input])
        .flat_map(|root| &root.specs)
    {
        if let Some(other) = owners.insert(spec.name(), spec)
            && (matches!(other.source, Source::Script { .. })
                || matches!(spec.source, Source::Script { .. }))
        {
            anyhow::bail!(
                "ambiguous owner {} · {} and {} · rename a script or remove a declaration",
                spec.name(),
                other.origin.display(),
                spec.origin.display()
            );
        }
    }

    // Only the root selecting the routing policy can supply its handler.
    // A view in another distribution may still be a named target.
    let check = |role: &str, name: &str, publisher: Option<&str>| -> Result<()> {
        let owner = owners.get(name);
        if publisher.is_some() || owner.is_some_and(|o| matches!(o.source, Source::Script { .. })) {
            ensure!(
                owner.is_some_and(|s| s.source.routes_for(publisher)),
                "plug.{role} in {} · put plugin/{name} in the same configuration as the policy (found {})",
                publisher.unwrap_or("personal init.lua"),
                owner.map_or_else(|| "no owner".into(), |s| s.origin.display().to_string())
            );
        }
        Ok(())
    };
    if let Some(policy) = &input.attachment {
        check("attach", &policy.script, input.attachment_source.as_deref())?;
    }
    if let Some(policy) = &input.connections {
        check(
            "connect",
            &policy.script,
            input.connections_source.as_deref(),
        )?;
    }
    Ok(())
}

// A provider may be declared by a different distribution, or disabled
// locally. Check only winning references against the finished graph.
pub(in crate::plugins) fn check_providers(
    input: &Declarations,
    graph: &crate::plugins::graph::Graph,
) -> Result<()> {
    let check = |slot: &str, role: &str, view: &config::Dashboard| -> Result<()> {
        let owner = &view.plugin;
        if matches!(
            owner.as_str(),
            crate::plugins::BUNDLED_READER_ID
                | crate::plugins::BUNDLED_COMPOSER_ID
                | crate::plugins::BUNDLED_DASHBOARD_ID
        ) {
            return Ok(());
        }
        let file = input.interface_files.get(slot).unwrap_or(&input.root);
        let node = graph.get(owner).with_context(|| {
            format!(
                "{role} needs {owner} in {} · declare the provider or change the selection",
                file.display()
            )
        })?;
        ensure!(
            node.enabled && node.error.is_none(),
            "{role} in {} needs {owner} · check {} and enable the provider",
            file.display(),
            node.origin.display()
        );
        Ok(())
    };
    for (slot, role, choice) in [
        ("home", "dashboard", &input.dashboard),
        ("reader", "reader", &input.reader),
        ("composer", "composer", &input.composer),
    ] {
        if let Some(ProviderChoice::Plugin(view)) = choice {
            check(slot, role, view)?;
        }
    }
    if let Some(layout) = &input.layout {
        for (window, view) in layout.windows() {
            check("home", window, view)?;
        }
    }
    if let Some(policy) = &input.attachment {
        for (page, layout) in &policy.layouts {
            for (window, view) in layout.windows() {
                check("attach", &format!("{page}/{window}"), view)?;
            }
        }
    }
    Ok(())
}

pub(in crate::plugins) fn review_interfaces(input: &Declarations, lines: &mut Vec<String>) {
    for layer in &input.layers {
        for spec in &layer.specs {
            if let Source::Script { source, path } = &spec.source {
                lines.push(format!("Script {source}/{}", path.display()));
            }
        }
    }
    for (role, choice) in [
        ("Dashboard", &input.dashboard),
        ("Reader", &input.reader),
        ("Composer", &input.composer),
    ] {
        match choice {
            Some(ProviderChoice::Plugin(view)) => {
                lines.push(format!("{role} {}/{}", view.plugin, view.view))
            }
            Some(ProviderChoice::Disabled) => lines.push(format!("{role} disabled")),
            None => (),
        }
    }
    if let Some(layout) = &input.layout {
        for (window, view) in layout.windows() {
            lines.push(format!("Window {window} · {}/{}", view.plugin, view.view));
        }
    }
    if let Some(policy) = &input.attachment {
        lines.push(format!(
            "Attachment · {}/plugin/{} chooses the foreground view",
            input.attachment_source.as_deref().unwrap_or("personal"),
            policy.script
        ));
        for (name, layout) in &policy.layouts {
            for (window, view) in layout.windows() {
                lines.push(format!("  {name}/{window} · {}/{}", view.plugin, view.view));
            }
        }
    }
    if let Some(policy) = &input.connections {
        lines.push(format!(
            "Connections · {}/plugin/{} routes window events and calls exports",
            input.connections_source.as_deref().unwrap_or("personal"),
            policy.script
        ));
        if let Some(reader) = &policy.reader {
            lines.push(format!("  Reader window {reader}"));
        }
        for (from, to) in &policy.allow {
            lines.push(format!("  Allow {from} -> {to}"));
        }
    }
}
