//! A composer returns a layout. It never runs in an authorized draft VM and
//! has no operation, keystroke, selection, document or register channel.
use super::{Callbacks, Plugin, Worker, api, config, lua, plain};
use crate::ui::thread::{ComposerLayout, ComposerRow};
use anyhow::{Context, Result, ensure};
use mlua::{LuaSerdeExt, Table, Value};
use serde::Serialize;
use std::sync::mpsc::Sender;

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
pub(crate) struct View {
    pub kind: &'static str,
    pub width: usize,
    pub height: usize,
}

pub(crate) struct Job {
    pub view: View,
    pub reply: Sender<Result<ComposerLayout, &'static str>>,
}

impl Worker {
    pub(super) fn composer_job(&self, job: Job) {
        let Some(Ok(choice)) = &self.info.composer else {
            return;
        };
        let result = self
            .instances
            .entries
            .get(&choice.plugin)
            .and_then(|owner| owner.plugin.as_ref())
            .context("composer unloaded")
            .and_then(|p| p.composer(&choice.view, job.view));
        if result.is_err() {
            self.errors
                .messages
                .failure(&choice.plugin, "composer", "Composer callback failed");
        }
        let _ = job
            .reply
            .send(result.map_err(|_| "Composer callback failed"));
    }
}

impl Callbacks<'_> {
    pub fn composer_check(&self, name: &str) -> Result<()> {
        self.composer_fixture(name, 80, 24)
    }

    pub fn composer_fixture(&self, name: &str, width: usize, height: usize) -> Result<()> {
        for kind in ["new", "prompt", "reply", "answer"] {
            self.plugin.composer(
                name,
                View {
                    kind,
                    width,
                    height,
                },
            )?;
        }
        Ok(())
    }
}

impl Plugin {
    pub(super) fn composer(&self, name: &str, view: View) -> Result<ComposerLayout> {
        let callback = self
            .registrations
            .composers
            .get(name)
            .context("unknown composer")?;
        lua::reset_budget(&self.lua)?;
        let result = callback.function.call::<Table>(self.lua.to_value(&view)?)?;
        config::fields(&result, &["rows", "vim"], 0)?;
        let vim = match result.raw_get::<Value>("vim")? {
            Value::Nil => false,
            Value::Boolean(flag) => flag,
            _ => anyhow::bail!("expected a boolean for vim"),
        };
        let mut rows = Vec::new();
        let mut editor = false;
        let mut controls = false;
        for value in api::array(result.raw_get("rows")?, 12)? {
            let item = if let Value::Table(row) = value {
                ensure!(
                    config::fields(&row, &["text", "control"], 0)? == 1,
                    "expected one composer row field"
                );
                let control = row.raw_get::<Value>("control")?;
                if control.is_nil() {
                    ComposerRow::Text(plain(&api::text(&row.raw_get("text")?)?))
                } else {
                    let key = api::text(&control)?;
                    ComposerRow::Control(
                        ["send", "draft", "provider", "external", "commands", "close"]
                            .into_iter()
                            .find(|&c| c == &*key)
                            .context("unknown composer control")?,
                    )
                }
            } else {
                match &*api::text(&value)? {
                    "editor" => {
                        ensure!(!editor, "duplicate editor");
                        editor = true;
                        ComposerRow::Editor
                    }
                    "controls" => {
                        ensure!(!controls, "duplicate controls");
                        controls = true;
                        ComposerRow::Controls
                    }
                    _ => anyhow::bail!("unknown composer region"),
                }
            };
            rows.push(item);
        }
        ensure!(editor, "missing editor region");
        lua::check_budget(&self.lua)?;
        Ok(ComposerLayout { rows, vim })
    }
}
