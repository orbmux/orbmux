//! One worker per interactive client. No Lua values cross these channels.
mod api;
mod buffers;
mod callbacks;
pub mod canvas;
mod diagnostics;
pub(super) mod fixture;
mod instances;
mod source;
#[cfg(test)]
mod tests;

use super::{
    config,
    events::Event,
    graph::{self, Graph, Node, Source},
    leases::Leases,
    lua,
    paths::Roots,
    store,
    trust::{self, Identity},
};
use crate::model::{Provider, lifecycle::Status};
use anyhow::{Context, Result, ensure};
use api::{Action, Plugin, Request, View};
pub use buffers::{BufferKey, BufferSpec};
use callbacks::Callbacks;
use diagnostics::CallbackErrors;
use instances::Instances;
pub use instances::validate;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    time::Duration,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Summary {
    pub execution_host: String,
    pub thread_id: String,
    #[serde(default)]
    pub session_host: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub thread_name: String,
    #[serde(default)]
    pub session_name: String,
    // Only the invoking picker gets workspace labels. Events span panes.
    #[serde(default, skip_serializing)]
    pub workspace_name: String,
    #[serde(default = "parked")]
    pub status: String,
    pub provider: Option<String>,
    pub pending_request: Option<String>,
    #[serde(default = "online")]
    pub online: bool,
}

fn parked() -> String {
    "parked".into()
}

fn online() -> bool {
    true
}

impl Summary {
    pub fn address(&self) -> String {
        format!("{}/{}", self.execution_host, self.thread_id)
    }
}

/// Snapshot of one pane. Formatting never needs the underlying thread data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct StatusCounts {
    pub parked: usize,
    pub working: usize,
    pub waiting_for_you: usize,
    pub turn_finished: usize,
    pub failed: usize,
    pub interrupted: usize,
    pub ready_for_review: usize,
    pub done: usize,
}

impl StatusCounts {
    pub fn from_rows(rows: &[Summary]) -> Self {
        let mut counts = Self::default();
        for row in rows.iter().filter(|row| row.online) {
            match row.status.as_str() {
                "parked" => counts.parked += 1,
                "working" => counts.working += 1,
                "waiting_for_you" => counts.waiting_for_you += 1,
                "turn_finished" => counts.turn_finished += 1,
                "failed" => counts.failed += 1,
                "interrupted" => counts.interrupted += 1,
                "ready_for_review" => counts.ready_for_review += 1,
                "done" => counts.done += 1,
                _ => {}
            }
        }
        counts
    }
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct PickerRow {
    pub address: String,
    pub label: String,
    /// One-based Unicode character positions in the sanitized label, in increasing order.
    pub highlights: Vec<usize>,
    pub preview: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    pub pane: u64,
    pub generation: u64,
    pub revision: u64,
}

pub enum Job {
    Reload,
    Invoke(Route, String),
    Key(Route, String),
    Event(Event),
    Events(u64, Vec<Event>),
    Filter(Route, u64, Vec<Summary>),
    Pick(Route, u64, Vec<Summary>, String),
    BufferKey(Route, u64, BufferKey),
    MoveBuffer(Route, u64, u64),
    Canvas(Route, u64, canvas::Input),
    Statusline(Route, StatusCounts, usize),
    Close(u64),
}

#[derive(serde::Serialize)]
pub struct TeamMember {
    pub work: String,
    pub host: Option<String>,
    pub provider: Option<Provider>,
}

pub struct Team {
    pub developer: TeamMember,
    pub reviewer: TeamMember,
}

pub enum Navigation {
    NextThread(Status),
    Compose,
    PreviewTeam(Box<Team>),
}

impl std::fmt::Debug for Navigation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NextThread(status) => f.debug_tuple("NextThread").field(&status.label()).finish(),
            Self::Compose => f.write_str("Compose"),
            Self::PreviewTeam(_) => f.write_str("PreviewTeam"),
        }
    }
}

#[derive(Debug)]
pub enum Reply {
    Registry(Registry),
    Handled(Route),
    Navigate(Route, Navigation),
    Open(Route, u64, String),
    Filtered(Route, u64, Vec<String>),
    PickerOpen(Route, u64, String, String, String),
    PickerRows(Route, u64, Vec<PickerRow>),
    BufferOpen(Route, u64, Box<BufferSpec>),
    BufferEdit(Route, u64, u64, Option<String>),
    Canvas(Route, u64, Result<canvas::Canvas, String>),
    Statusline(Route, Result<String, String>),
    Error(Option<Route>, String),
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub owner: String,
    pub desc: String,
    /// Only a shortcut with an explicit <cmd> target identifies a command.
    pub target: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub generation: u64,
    pub placements: BTreeMap<String, config::Placement>,
    pub commands: BTreeMap<String, Binding>,
    pub keys: BTreeMap<String, Binding>,
    pub statusline: Option<String>,
    pub diagnostics: Vec<String>,
    pub pending: Vec<PathBuf>,
    pub loaded: BTreeMap<String, Duration>,
    pub deferred: Vec<String>,
    pub graph: Graph,
    pub lock: store::Lock,
}

pub struct Runtime {
    jobs: SyncSender<Job>,
    replies: Receiver<Reply>,
    errors: CallbackErrors,
}

impl Runtime {
    pub fn start(roots: Roots, clean: bool) -> Self {
        let (jobs, queue) = mpsc::sync_channel(32);
        let (tx, replies) = mpsc::sync_channel(32);
        let errors = CallbackErrors::default();
        let worker_errors = errors.clone();
        std::thread::spawn(move || {
            let mut worker = Worker {
                roots,
                clean,
                tx,
                info: Registry::default(),
                instances: Instances::default(),
                errors: worker_errors,
                leases: Leases::default(),
                panels: BTreeMap::new(),
                next_id: 0,
            };
            worker.dispatch(Job::Reload);
            for job in queue {
                worker.dispatch(job);
            }
        });
        Self {
            jobs,
            replies,
            errors,
        }
    }

    pub fn callback_errors(&self) -> Vec<String> {
        self.errors.report()
    }

    pub fn submit(&self, job: Job) -> Result<()> {
        self.jobs
            .try_send(job)
            .map_err(|e| anyhow::anyhow!("Plug worker: {e}"))
    }

    pub fn poll(&mut self) -> Vec<Reply> {
        self.replies.try_iter().collect()
    }
}

const MAX_TEXT: usize = 512;

fn plain(text: &str) -> String {
    super::git::plain(text, MAX_TEXT)
}

struct Panel {
    pane: u64,
    owner: String,
    view: View,
}

struct Worker {
    roots: Roots,
    clean: bool,
    tx: SyncSender<Reply>,
    info: Registry,
    instances: Instances,
    errors: CallbackErrors,
    leases: Leases,
    panels: BTreeMap<u64, Panel>,
    next_id: u64,
}

impl Worker {
    fn dispatch(&mut self, job: Job) {
        let route = match &job {
            Job::Invoke(r, _)
            | Job::Key(r, _)
            | Job::Filter(r, ..)
            | Job::Pick(r, ..)
            | Job::BufferKey(r, ..)
            | Job::MoveBuffer(r, ..)
            | Job::Canvas(r, ..)
            | Job::Statusline(r, ..) => Some(*r),
            _ => None,
        };
        if route.is_some_and(|r| r.generation != self.info.generation) {
            return;
        }
        let result = match job {
            Job::Reload => {
                self.reload();
                Ok(())
            }
            Job::Invoke(route, name) => self.command(route, &name),
            Job::Key(route, key) => self.key(route, &key),
            Job::Event(event) => self.event(event),
            Job::Events(generation, events) => {
                if generation == self.info.generation {
                    for event in events {
                        self.dispatch(Job::Event(event));
                    }
                }
                Ok(())
            }
            Job::Filter(route, id, rows) => self.refresh(route, id, &rows, None),
            Job::Pick(route, id, rows, query) => self.refresh(route, id, &rows, Some(&query)),
            Job::BufferKey(route, id, input) => self.buffer_key(route, id, input),
            Job::MoveBuffer(route, id, destination) => {
                // Only the client can allocate a sibling. This job precedes
                // all render and key jobs for its new, unique pane ID.
                if let Some(panel) = self.panels.get_mut(&id)
                    && panel.pane == route.pane
                    && matches!(panel.view, View::Buffer(_))
                {
                    panel.pane = destination;
                }
                Ok(())
            }
            Job::Canvas(route, id, input) => {
                let result = self
                    .render(route, id, input)
                    .map_err(|e| plain(&format!("{e:#}")));
                let _ = self.tx.send(Reply::Canvas(route, id, result));
                Ok(())
            }
            Job::Statusline(route, counts, width) => {
                // A failed renderer must not clear a pending command or picker.
                let result = self
                    .statusline(counts, width)
                    .map_err(|e| plain(&format!("{e:#}")));
                let _ = self.tx.send(Reply::Statusline(route, result));
                Ok(())
            }
            Job::Close(id) => {
                self.panels.remove(&id);
                Ok(())
            }
        };
        if let Err(e) = result {
            let _ = self.tx.send(Reply::Error(route, plain(&format!("{e:#}"))));
        }
    }

    fn announce(&mut self) {
        self.errors.retain_active(&self.instances);
        self.instances.bindings(&mut self.info);
        let _ = self.tx.send(Reply::Registry(self.info.clone()));
    }

    fn reload(&mut self) {
        self.info.generation += 1;
        self.panels.clear();
        if !self.clean {
            let declarations = config::read(&self.roots);
            match declarations.and_then(|input| Ok((input, store::acquire(&self.roots)?))) {
                Ok((input, (lock, leases))) => {
                    let graph = graph::resolve(&input);
                    self.info = Registry {
                        generation: self.info.generation,
                        placements: input.placements,
                        diagnostics: graph.diagnostics.iter().map(|d| plain(d)).collect(),
                        graph,
                        lock,
                        ..Registry::default()
                    };
                    self.instances.replace(&self.roots, &mut self.info, &leases);
                    // Dropping the previous leases here is safe because a retained
                    // group must refer to the same approved snapshot paths.
                    self.leases = leases;
                }
                Err(error) => {
                    let diagnostic = plain(&format!("Reload failed: {error:#}"));
                    if !self.info.diagnostics.contains(&diagnostic) {
                        self.info.diagnostics.push(diagnostic);
                    }
                }
            }
        }
        self.announce();
    }

    fn activate(&mut self, owner: &str) -> Result<()> {
        if self.info.loaded.contains_key(owner) {
            return Ok(());
        }
        let mut result = self.instances.activate(owner);
        if let Some(entry) = self.info.lock.plugins.get(owner) {
            result = result.with_context(|| {
                format!(
                    "{owner} {} failed, use :Plug log for rollback",
                    entry.commit
                )
            });
        }
        if let Err(err) = &result {
            self.instances.disable_failed(&self.info.graph);
            let error = plain(&format!("{owner}: {err:#}"));
            store::log(&self.roots, &error);
            self.info.diagnostics.push(error);
        }
        self.announce();
        result
    }

    fn callbacks(&self, owner: &str) -> Result<Callbacks<'_>> {
        let plugin = self
            .instances
            .entries
            .get(owner)
            .and_then(|i| i.plugin.as_ref())
            .with_context(|| format!("{owner} unavailable"))?;
        Ok(Callbacks {
            plugin,
            errors: &self.errors,
        })
    }

    fn command(&mut self, route: Route, name: &str) -> Result<()> {
        let owner = self
            .info
            .commands
            .get(name)
            .with_context(|| format!("Unknown command :{name}"))?
            .owner
            .clone();
        self.activate(&owner)
            .with_context(|| format!(":{name} ({owner})"))?;
        let request = self.callbacks(&owner)?.command(name)?;
        self.finish(route, owner, request);
        Ok(())
    }

    fn key(&mut self, route: Route, lhs: &str) -> Result<()> {
        let binding = self
            .info
            .keys
            .get(lhs)
            .with_context(|| format!("Unknown key {lhs}"))?;
        let owner = binding.owner.clone();
        let target = binding.target.clone();
        self.activate(&owner)
            .with_context(|| format!("{lhs} ({owner})"))?;
        if let Some(command) = target {
            return self.command(route, &command);
        }
        let request = self.callbacks(&owner)?.key(lhs)?;
        self.finish(route, owner, request);
        Ok(())
    }

    fn finish(&mut self, route: Route, owner: String, request: Option<Request>) {
        let reply = match request {
            None => Reply::Handled(route),
            Some(Request::Navigate(action)) => Reply::Navigate(route, action),
            Some(Request::Open(view)) => self.open(route, owner, view),
        };
        let _ = self.tx.send(reply);
    }

    fn open(&mut self, route: Route, owner: String, mut view: View) -> Reply {
        self.next_id += 1;
        let id = self.next_id;
        let reply = match &mut view {
            View::Buffer(d) => Reply::BufferOpen(
                route,
                id,
                Box::new(BufferSpec {
                    owner: owner.clone(),
                    source: self.instances.entries[&owner].buffer_source(),
                    name: d.name.clone(),
                    editable: d.editable,
                    render: d.render.is_some(),
                    text: std::mem::take(&mut d.text),
                    mappings: d.descriptions(),
                }),
            ),
            View::Threads { title, .. } => Reply::Open(route, id, title.clone()),
            View::Picker {
                title,
                prompt,
                query,
                ..
            } => Reply::PickerOpen(route, id, title.clone(), prompt.clone(), query.clone()),
        };
        // The client may reject a buffer or place it in a sibling. Keep
        // the old callbacks until the client closes the replaced view.
        if !matches!(view, View::Buffer(_)) {
            self.panels.retain(|_, panel| panel.pane != route.pane);
        }
        self.panels.insert(
            id,
            Panel {
                pane: route.pane,
                owner,
                view,
            },
        );
        reply
    }

    fn buffer(&self, route: Route, id: u64) -> Result<(Callbacks<'_>, &buffers::Declaration)> {
        let panel = self.panels.get(&id).context("buffer closed")?;
        ensure!(panel.pane == route.pane, "wrong pane");
        let View::Buffer(decl) = &panel.view else {
            anyhow::bail!("wrong view type")
        };
        Ok((self.callbacks(&panel.owner)?, decl))
    }

    fn render(&self, route: Route, id: u64, input: canvas::Input) -> Result<canvas::Canvas> {
        let (callbacks, decl) = self.buffer(route, id)?;
        callbacks.render(decl.render.as_ref().context("no canvas renderer")?, input)
    }

    fn buffer_key(&self, route: Route, id: u64, input: BufferKey) -> Result<()> {
        let (callbacks, decl) = self.buffer(route, id)?;
        let result = callbacks.buffer_key(decl, &input)?;
        let _ = self
            .tx
            .send(Reply::BufferEdit(route, id, input.revision, result));
        Ok(())
    }

    fn refresh(&self, route: Route, id: u64, rows: &[Summary], query: Option<&str>) -> Result<()> {
        let panel = self.panels.get(&id).context("panel closed")?;
        ensure!(panel.pane == route.pane, "wrong panel");
        let callbacks = self.callbacks(&panel.owner)?;
        let reply = match (&panel.view, query) {
            (View::Threads { filter, .. }, None) => {
                let matches = callbacks.filter(filter, rows)?;
                Reply::Filtered(route, id, matches)
            }
            (View::Picker { items, .. }, Some(query)) => {
                let matches = callbacks.pick(items, rows, query)?;
                Reply::PickerRows(route, id, matches)
            }
            _ => anyhow::bail!("wrong panel type"),
        };
        let _ = self.tx.send(reply);
        Ok(())
    }

    fn statusline(&self, counts: StatusCounts, width: usize) -> Result<String> {
        let owner = self
            .info
            .statusline
            .as_deref()
            .context("no statusline registered")?;
        self.callbacks(owner)?.statusline(counts, width)
    }

    fn event(&mut self, event: Event) -> Result<()> {
        let (name, row) = event.parts();
        let owners: Vec<_> = self
            .info
            .deferred
            .iter()
            .filter(|owner| {
                self.instances.entries[*owner]
                    .node
                    .event
                    .iter()
                    .any(|e| e == name)
            })
            .cloned()
            .collect();
        let mut errors = vec![];
        for owner in owners {
            if self.instances.entries.contains_key(&owner)
                && let Err(e) = self.activate(&owner)
            {
                errors.push(format!("{owner}: {e:#}"));
            }
        }
        for instance in self.instances.entries.values() {
            let Some(plugin) = &instance.plugin else {
                continue;
            };
            for (event, callback) in &plugin.registrations.events {
                if event == name
                    && let Err(error) = plugin.event(callback, row)
                {
                    errors.push(
                        self.errors
                            .capture(plugin, name, callback, error, None)
                            .to_string(),
                    );
                    break;
                }
            }
        }
        ensure!(errors.is_empty(), "{name}: {}", errors.join(", "));
        Ok(())
    }
}
