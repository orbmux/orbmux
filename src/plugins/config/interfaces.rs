//! Compose one interface after resolving all configuration roots. In
//! particular, a style or connection can target a window provided later.
use super::{Declarations, Layout, Styles};
use anyhow::{Context, Result, ensure};
use mlua::Lua;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Origins {
    pub current: PathBuf,
    pub files: BTreeMap<&'static str, PathBuf>,
}

// Record where each call was made, including calls inside local imports.
pub(super) fn enter(lua: &Lua, path: &Path) {
    lua.app_data_mut::<Origins>().unwrap().current = path.to_owned();
}

pub(super) fn record(lua: &Lua, slot: &'static str) {
    let mut origins = lua.app_data_mut::<Origins>().unwrap();
    let file = origins.current.clone();
    origins.files.insert(slot, file);
}

fn window(layout: Option<&Layout>, name: &str) -> bool {
    layout.is_some_and(|layout| layout.windows().iter().any(|(slot, _)| *slot == name))
}

fn origin(input: &Declarations, slot: &str) -> String {
    input
        .interface_files
        .get(slot)
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "default configuration".into())
}

fn validate_styles(input: &Declarations, root: &Declarations) -> Result<()> {
    ensure!(
        !root.styles.dashboard_set || input.layout.is_none(),
        "plug.style in {} · use windows for a named layout from {}",
        origin(root, "style"),
        origin(input, "home")
    );
    for name in root.styles.windows.keys() {
        let (layout, slot, kind) = match name.split_once('/') {
            Some((page, slot)) => (
                input.attachment.as_ref().and_then(|a| a.layouts.get(page)),
                slot,
                "attach",
            ),
            None => (input.layout.as_ref(), name.as_str(), "home"),
        };
        ensure!(
            window(layout, slot),
            "unknown window {name} in plug.style at {} · check the layout in {}",
            origin(root, "style"),
            origin(input, kind)
        );
    }
    Ok(())
}

pub(in crate::plugins) fn compose_interfaces(input: &mut Declarations) -> Result<()> {
    // Start from the personal root. Fill only missing choices, working
    // backwards. An empty tabs declaration or disabled role is explicit.
    for layer in input.layers.iter().rev() {
        for (&slot, file) in &layer.interface_files {
            if input.interface_files.contains_key(slot) {
                continue;
            }
            match slot {
                "home" => {
                    input.dashboard.clone_from(&layer.dashboard);
                    input.layout.clone_from(&layer.layout);
                }
                "reader" => input.reader.clone_from(&layer.reader),
                "composer" => input.composer.clone_from(&layer.composer),
                "tabs" => input.tabs.clone_from(&layer.tabs),
                "attach" => {
                    input.attachment.clone_from(&layer.attachment);
                    input.attachment_source = Some(layer.root.to_string_lossy().into_owned());
                }
                "connect" => {
                    input.connections.clone_from(&layer.connections);
                    input.connections_source = Some(layer.root.to_string_lossy().into_owned());
                }
                _ => continue, // Maps combine across all roots.
            }
            input.interface_files.insert(slot, file.clone());
        }
        for (name, placement) in &layer.placements {
            input.placements.entry(name.clone()).or_insert(*placement);
        }
        ensure!(input.placements.len() <= 1024, "too many placement rules");
    }

    if let Some(connections) = &input.connections {
        for target in &connections.windows {
            ensure!(
                window(input.layout.as_ref(), target),
                "unknown window {target} in plug.connect at {} · check the layout in {}",
                origin(input, "connect"),
                origin(input, "home")
            );
        }
    }

    let mut styles = Styles::default();
    for root in input.layers.iter().chain([&*input]) {
        validate_styles(input, root)?;
        styles
            .merge(&root.styles)
            .with_context(|| format!("plug.style at {}", origin(root, "style")))?;
    }
    input.styles = styles;
    Ok(())
}
