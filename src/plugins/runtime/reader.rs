//! Reader requests never enter the event stream. A grant runs the selected
//! callback in a disposable VM, isolated from commands and other views.
use super::{Callbacks, Plugin, Worker, api, drafts, lua, plain};
use crate::ui::thread::{ReaderLayout, Region};
use anyhow::{Context, Result, ensure};
use mlua::{LuaSerdeExt, SerializeOptions, Value};
use serde::Serialize;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Sender,
};

#[derive(Serialize, PartialEq, Eq, Clone)]
pub(crate) struct View {
    pub address: String,
    pub revision: String,
    pub width: usize,
    pub height: usize,
    pub following: bool,
    pub anchor: Option<String>,
    pub line: usize,
    pub pending: Option<&'static str>,
    pub target: Option<String>,
    pub review: bool,
}

#[derive(Serialize)]
pub(crate) struct Entry {
    pub id: String,
    pub kind: &'static str,
    #[serde(skip)]
    pub text: Option<String>,
}

#[derive(PartialEq, Eq, Clone)]
pub(crate) struct Scope {
    pub address: String,
    pub session: String,
    pub workspace: String,
    pub directory: std::path::PathBuf,
}

impl Scope {
    pub fn valid(&self) -> bool {
        crate::workspaces::Projects::load_from(&self.directory).is_ok_and(|projects| {
            projects.owner(&self.session) == self.workspace
                && projects.granted_sessions(&self.workspace).is_ok()
        })
    }
}

pub(crate) struct Grant {
    pub scope: Scope,
    pub source: drafts::Review,
    live: AtomicBool,
}

impl Grant {
    pub fn new(source: drafts::Review, scope: Scope) -> Arc<Self> {
        Arc::new(Self {
            source,
            scope,
            live: AtomicBool::new(true),
        })
    }

    pub fn revoke(&self) {
        self.live.store(false, Ordering::Release);
    }

    pub fn active(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }
}

pub(crate) enum Job {
    Review(Sender<drafts::Review>),
    Render(
        View,
        Vec<Entry>,
        Option<Arc<Grant>>,
        Sender<Result<ReaderLayout, &'static str>>,
    ),
}

impl Worker {
    pub(super) fn reader_job(&self, job: Job) {
        let Some(Ok(choice)) = &self.info.reader else {
            return;
        };
        let name = &choice.plugin;
        match job {
            Job::Review(reply) => {
                if let Ok((identity, _)) = self.private_identity(name) {
                    let _ = reply.send(identity);
                }
            }
            Job::Render(view, entries, grant, reply) => {
                let result = if let Some(grant) = grant {
                    self.private_reader(&grant, name, &choice.view, &view, &entries)
                } else {
                    self.instances
                        .entries
                        .get(name)
                        .and_then(|owner| owner.plugin.as_ref())
                        .context("reader unloaded")
                        .and_then(|p| p.reader(&choice.view, &view, &entries, None))
                };
                // Errors can include any string the plugin saw. Never record
                // the error, even if the request has already been cancelled.
                if result.is_err() {
                    self.errors
                        .messages
                        .failure(name, "reader", "Reader callback failed");
                }
                let _ = reply.send(result.map_err(|_| "Reader callback failed"));
            }
        }
    }

    fn private_reader(
        &self,
        grant: &Grant,
        name: &str,
        callback: &str,
        view: &View,
        entries: &[Entry],
    ) -> Result<ReaderLayout> {
        if grant.scope.address != view.address || !grant.scope.valid() {
            grant.revoke();
        }
        ensure!(grant.active(), "revoked");
        let Some((_, roots)) = self
            .private_identity(name)
            .ok()
            .filter(|(review, _)| review == &grant.source)
        else {
            grant.revoke();
            anyhow::bail!("source changed");
        };
        let plugin = Plugin::load_with(
            &self.instances.entries[name].node,
            roots,
            grant.source.order,
            drafts::private_vm,
        )?;
        let result = plugin.reader(callback, view, entries, Some(grant));
        if !grant.scope.valid()
            || !self
                .private_identity(name)
                .is_ok_and(|(review, _)| review == grant.source)
        {
            grant.revoke();
        }
        ensure!(grant.active(), "revoked");
        result
    }
}

impl Callbacks<'_> {
    pub fn reader_check(&self, name: &str) -> Result<()> {
        let view = View {
            address: "fixture/thread".into(),
            revision: "fixture".into(),
            width: 80,
            height: 24,
            following: true,
            anchor: None,
            line: 0,
            review: false,
            target: None,
            pending: None,
        };
        self.plugin.reader(name, &view, &[], None).map(|_| ())
    }
}

impl Plugin {
    pub(super) fn reader(
        &self,
        name: &str,
        view: &View,
        entries: &[Entry],
        grant: Option<&Grant>,
    ) -> Result<ReaderLayout> {
        let callback = self
            .registrations
            .readers
            .get(name)
            .context("unknown reader")?;
        let vm = &self.lua;
        lua::reset_budget(vm)?;
        let options = SerializeOptions::new().serialize_none_to_null(false);
        let input = vm.to_value_with(view, options)?.as_table().unwrap().clone();
        input.raw_set("entries", vm.to_value(entries)?)?;
        let bodies: std::collections::HashMap<_, _> = entries
            .iter()
            .filter_map(|entry| Some((entry.id.as_str(), entry.text.as_deref()?)))
            .collect();
        let value = vm.scope(|scope| {
            input.raw_set(
                "text",
                scope.create_function(|_, id: mlua::String| {
                    let Some(access) = grant.filter(|g| g.active()) else {
                        return Ok(None);
                    };
                    let id = id.to_str()?;
                    let Some(&text) = bodies.get(&*id) else {
                        return Ok(None);
                    };
                    // Workspace membership can change while the private VM is
                    // starting, before the next client-side invalidation.
                    if !access.scope.valid() {
                        access.revoke();
                    }
                    Ok(access.active().then_some(text))
                })?,
            )?;
            callback.function.call::<Value>(input)
        })?;
        let mut layout = ReaderLayout::default();
        let mut seen = std::collections::HashSet::new();
        for row in api::array(value, 12)? {
            let region = if let Value::Table(table) = row {
                Region::Text(plain(&api::text(&table.raw_get::<Value>("text")?)?))
            } else {
                let name = api::text(&row)?;
                ensure!(seen.insert(name.to_string()), "duplicate reader region");
                match &*name {
                    "header" => Region::Header,
                    "divider" => Region::Divider,
                    "status" => Region::Status,
                    "transcript" => continue,
                    _ => anyhow::bail!("unknown reader region"),
                }
            };
            if seen.contains("transcript") {
                layout.below.push(region)
            } else {
                layout.above.push(region)
            }
        }
        ensure!(seen.contains("transcript"), "missing transcript region");
        lua::check_budget(vm)?;
        Ok(layout)
    }
}
