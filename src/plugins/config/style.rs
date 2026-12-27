//! Declarative overrides are validated before the worker swaps generations.
//! Keys refer to the view's original mappings. No user callback sees input.
use super::{MAX_WINDOWS, dashboard_name, fields, list, text};
use crate::ui::terminal;
use anyhow::{Context, Result, bail, ensure};
use clap::builder::styling::Style;
use mlua::{Table, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Styles {
    pub dashboard: ViewStyle,
    pub(super) dashboard_set: bool,
    pub windows: BTreeMap<String, ViewStyle>,
    pub reader: ViewStyle,
    pub composer: ViewStyle,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewStyle {
    pub highlights: BTreeMap<String, Style>,
    pub statusline: Option<Vec<Segment>>,
    pub keys: BTreeMap<char, Option<char>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Segment {
    Text(String),
    Count(String),
    Formatter,
}

impl Styles {
    pub(super) fn parse(spec: &Table) -> Result<Self> {
        fields(spec, &["dashboard", "windows", "reader", "composer"], 0)?;
        let mut styles = Self::default();
        for (role, style) in [
            ("dashboard", &mut styles.dashboard),
            ("reader", &mut styles.reader),
            ("composer", &mut styles.composer),
        ] {
            if let Some(view) = spec.raw_get::<Option<Table>>(role).context(role)? {
                styles.dashboard_set |= role == "dashboard";
                *style = ViewStyle::parse(&view, role == "dashboard").context(role)?;
            }
        }
        if let Some(windows) = spec.raw_get::<Option<Table>>("windows")? {
            for pair in windows.pairs::<Value, Value>() {
                let (name, view) = pair?;
                let name = text(&name)?;
                // One ordinary layout plus at most 16 attachment layouts.
                ensure!(
                    styles.windows.len() < 17 * MAX_WINDOWS,
                    "too many styled windows"
                );
                if let Some((page, slot)) = name.split_once('/') {
                    dashboard_name(page).context("invalid attachment layout name")?;
                    dashboard_name(slot).context("invalid style window name")?;
                } else {
                    dashboard_name(&name).context("invalid style window name")?;
                }
                let view = view
                    .as_table()
                    .with_context(|| format!("expected style table for {name}"))?;
                let style =
                    ViewStyle::parse(view, true).with_context(|| format!("windows.{name}"))?;
                styles.windows.insert(name, style);
            }
        }
        Ok(styles)
    }

    pub(super) fn merge(&mut self, next: &Self) -> Result<()> {
        self.dashboard_set |= next.dashboard_set;
        self.dashboard.merge(&next.dashboard)?;
        self.reader.merge(&next.reader)?;
        self.composer.merge(&next.composer)?;
        for (window, style) in &next.windows {
            self.windows
                .entry(window.clone())
                .or_default()
                .merge(style)?;
        }
        Ok(())
    }

    pub fn home(&self, window: Option<&str>) -> Option<&ViewStyle> {
        match window {
            Some(name) => self.windows.get(name),
            None => Some(&self.dashboard),
        }
    }
}

fn character(key: &str) -> Result<char> {
    let c = key
        .parse::<char>()
        .with_context(|| format!("reserved or invalid local key {key:?}"))?;
    ensure!(!matches!(c, 'q' | ':'), "reserved local key {key:?}");
    Ok(c)
}

impl ViewStyle {
    fn merge(&mut self, next: &Self) -> Result<()> {
        self.highlights.extend(next.highlights.clone());
        self.keys.extend(&next.keys);
        ensure!(self.keys.len() <= 64, "too many local keys");
        if next.statusline.is_some() {
            self.statusline.clone_from(&next.statusline);
        }
        Ok(())
    }

    fn parse(view: &Table, dashboard: bool) -> Result<Self> {
        fields(view, &["highlights", "keys", "statusline"], 0)?;
        let mut style = Self::default();
        if let Some(keys) = view.raw_get::<Option<Table>>("keys")? {
            ensure!(
                dashboard,
                "keys are reserved for the host in readers and composers"
            );
            for entry in keys.pairs::<Value, Value>() {
                ensure!(style.keys.len() < 64, "too many local keys");
                let (key, target) = entry?;
                let key = character(&text(&key)?)?;
                let target = match target {
                    Value::Boolean(false) => None,
                    other => Some(character(&text(&other)?)?),
                };
                style.keys.insert(key, target);
            }
        }
        if let Some(highlights) = view.raw_get::<Option<Table>>("highlights")? {
            for entry in highlights.pairs::<Value, Value>() {
                let (name, spec) = entry?;
                let name = text(&name)?;
                ensure!(
                    matches!(name.as_str(), "Title" | "Accent" | "StatusLine")
                        || (dashboard
                            && matches!(
                                name.as_str(),
                                "Normal" | "Comment" | "Visual" | "Success" | "Warning" | "Error"
                            )),
                    "unknown highlight {name}"
                );
                let spec = text(&spec)?;
                let value = terminal::checked_style(&spec)
                    .with_context(|| format!("invalid {name} highlight {spec:?}"))?;
                style.highlights.insert(name, value);
            }
        }
        match view.raw_get::<Value>("statusline")? {
            Value::Nil => {}
            Value::Boolean(false) => style.statusline = Some(Vec::new()),
            value => {
                let mut segments = Vec::new();
                let mut formatter = false;
                for item in list(value).context("statusline")? {
                    ensure!(segments.len() < 16, "too many status segments");
                    let segment = if let Some(spec) = item.as_table() {
                        ensure!(
                            fields(spec, &["formatter", "count"], 0)? == 1,
                            "expected one status field"
                        );
                        match spec.raw_get::<Value>("formatter")? {
                            Value::Boolean(true) if !formatter => {
                                formatter = true;
                                Segment::Formatter
                            }
                            Value::Nil => {
                                let count = text(&spec.raw_get("count")?)?;
                                ensure!(
                                    crate::plugins::runtime::StatusCounts::default()
                                        .get(&count)
                                        .is_some(),
                                    "unknown status count {count}"
                                );
                                Segment::Count(count)
                            }
                            _ => bail!("expected one formatter = true segment"),
                        }
                    } else {
                        let label = text(&item)?;
                        ensure!(label.len() <= 256, "status text too long");
                        Segment::Text(label)
                    };
                    segments.push(segment);
                }
                style.statusline = Some(segments);
            }
        }
        Ok(style)
    }
}
