//! Only a user selection can dispatch a custom callback. Indexed pickers
//! resolve against the host snapshot, never an address or tab ID from Lua.
use super::{Reply, Route, Summary, View, Worker, api};
use anyhow::{Context, Result, ensure};
use mlua::{Table, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickerKind {
    #[default]
    Thread,
    Tab,
    Custom,
}

impl PickerKind {
    pub(super) fn api(self) -> &'static str {
        match self {
            Self::Thread => "thread_picker",
            Self::Tab => "tab_picker",
            Self::Custom => "picker",
        }
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PickerTab {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub workspace_name: String,
    #[serde(default)]
    pub session_name: String,
    #[serde(default)]
    pub active: bool,
    pub windows: usize,
}

#[derive(Clone, Copy)]
pub(super) enum Candidates<'a> {
    Threads(&'a [Summary]),
    Tabs(&'a [PickerTab]),
    Custom(&'a [Summary]),
}

impl Candidates<'_> {
    pub fn kind(self) -> PickerKind {
        match self {
            Self::Threads(_) => PickerKind::Thread,
            Self::Tabs(_) => PickerKind::Tab,
            Self::Custom(_) => PickerKind::Custom,
        }
    }

    pub fn limit(self) -> usize {
        match self {
            Self::Threads(rows) => rows.len(),
            Self::Tabs(tabs) => tabs.len(),
            Self::Custom(_) => 4096,
        }
    }

    pub fn identity_kind(self) -> &'static str {
        match self {
            Self::Threads(_) => "thread",
            Self::Tabs(_) => "tab",
            Self::Custom(_) => "picker id",
        }
    }

    pub fn identity(self, item: &Table) -> Result<String> {
        match self {
            Self::Threads(rows) => Ok(api::thread_at(rows, &item.raw_get("index")?)?.1.address()),
            Self::Tabs(tabs) => {
                let index = api::position(&item.raw_get("index")?)
                    .context("tab index must be a positive integer")?;
                Ok(tabs
                    .get(index - 1)
                    .context("tab index out of bounds")?
                    .id
                    .clone())
            }
            Self::Custom(_) => {
                let raw: Value = item.raw_get("id")?;
                let key = api::text(&raw).context("id")?;
                ensure!(
                    !key.trim().is_empty()
                        && key.len() <= 256
                        && !key.chars().any(char::is_control),
                    "id must be a nonblank line of at most 256 bytes"
                );
                Ok(key.to_string())
            }
        }
    }
}

impl Worker {
    pub(super) fn pick(
        &mut self,
        route: Route,
        id: u64,
        input: Candidates,
        query: &str,
    ) -> Result<()> {
        let panel = self.panels.get(&id).context("picker closed")?;
        ensure!(panel.pane == route.pane, "wrong panel");
        let View::Picker { kind, items, .. } = &panel.view else {
            anyhow::bail!("wrong panel type");
        };
        let input = match (kind, input) {
            (PickerKind::Custom, Candidates::Threads(rows)) => Candidates::Custom(rows),
            _ => input,
        };
        ensure!(input.kind() == *kind, "wrong picker source");
        let result = self
            .callbacks(&panel.owner)
            .and_then(|callbacks| callbacks.pick(items, input, query));
        if *kind == PickerKind::Custom {
            // Even a failed refresh replaces the previous set of choices.
            let choices = result
                .as_ref()
                .ok()
                .map(|rows| (route, rows.iter().map(|row| row.address.clone()).collect()));
            self.panels.get_mut(&id).unwrap().choices = choices;
        }
        let _ = self.tx.send(Reply::PickerRows(route, id, result?));
        Ok(())
    }

    pub(super) fn pick_select(&mut self, route: Route, id: u64, key: String) -> Result<()> {
        let panel = self.panels.get(&id).context("picker closed")?;
        ensure!(panel.pane == route.pane, "wrong panel");
        ensure!(
            panel
                .choices
                .as_ref()
                .is_some_and(|(r, keys)| *r == route && keys.contains(&key)),
            "stale picker selection"
        );
        // Consume before running Lua. Even a failed callback must not be replayed.
        let panel = self.panels.remove(&id).unwrap();
        let View::Picker {
            on_select: Some(select),
            ..
        } = panel.view
        else {
            anyhow::bail!("wrong picker source");
        };
        let request = self.callbacks(&panel.owner)?.select(&select, &key)?;
        self.finish(route, panel.owner, request, None, None);
        Ok(())
    }
}
