//! One worker per interactive client. No Lua values cross these channels.
mod api;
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
use anyhow::{Context, Result, ensure};
use api::{Action, Plugin, View};
use instances::Instances;
pub use instances::validate;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    time::Duration,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Summary {
    pub execution_host: String,
    pub thread_id: String,
    pub session_host: String,
    pub session_id: String,
    pub thread_name: String,
    pub session_name: String,
    // Only the invoking picker gets workspace labels. Events span panes.
    #[serde(skip_serializing)]
    pub workspace_name: String,
    pub status: String,
    pub provider: Option<String>,
    pub pending_request: Option<String>,
    pub online: bool,
}

impl Summary {
    pub fn address(&self) -> String {
        format!("{}/{}", self.execution_host, self.thread_id)
    }
}

#[derive(Clone, Debug)]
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
    Close(u64),
}

#[derive(Debug)]
pub enum Reply {
    Registry(Registry),
    Handled(Route),
    Open(Route, u64, String),
    Filtered(Route, u64, Vec<String>),
    PickerOpen(Route, u64, String, String, String),
    PickerRows(Route, u64, Vec<PickerRow>),
    Error(Option<Route>, String),
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub owner: String,
    pub desc: String,
}

#[derive(Clone, Debug, Default)]
pub struct Registry {
    pub generation: u64,
    pub commands: BTreeMap<String, Binding>,
    pub keys: BTreeMap<String, Binding>,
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
}

impl Runtime {
    pub fn start(roots: Roots, clean: bool) -> Self {
        let (jobs, queue) = mpsc::sync_channel(32);
        let (tx, replies) = mpsc::sync_channel(32);
        std::thread::spawn(move || {
            let mut worker = Worker {
                roots,
                clean,
                tx,
                info: Registry::default(),
                instances: Instances::default(),
                leases: Leases::default(),
                panels: BTreeMap::new(),
                next_id: 0,
            };
            worker.dispatch(Job::Reload);
            for job in queue {
                worker.dispatch(job);
            }
        });
        Self { jobs, replies }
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
    leases: Leases,
    panels: BTreeMap<u64, Panel>,
    next_id: u64,
}

impl Worker {
    fn dispatch(&mut self, job: Job) {
        let route = match &job {
            Job::Invoke(r, _) | Job::Key(r, _) | Job::Filter(r, ..) | Job::Pick(r, ..) => Some(*r),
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
        self.instances.bindings(&mut self.info);
        let _ = self.tx.send(Reply::Registry(self.info.clone()));
    }

    fn reload(&mut self) {
        self.info.generation += 1;
        self.panels.clear();
        if !self.clean {
            let declarations = config::read(&self.roots);
            match declarations
                .and_then(|input| Ok((graph::resolve(&input), store::acquire(&self.roots)?)))
            {
                Ok((graph, (lock, leases))) => {
                    self.info = Registry {
                        generation: self.info.generation,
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

    fn plugin(&self, owner: &str) -> Result<&Plugin> {
        self.instances
            .entries
            .get(owner)
            .and_then(|i| i.plugin.as_ref())
            .with_context(|| format!("{owner} unavailable"))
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
        let p = self.plugin(&owner)?;
        let (callback, _) = p
            .registrations
            .commands
            .get(name)
            .with_context(|| format!("{owner} did not register :{name}"))?;
        let view = p
            .invoke(callback)
            .with_context(|| format!("{owner} :{name}"))?;
        self.open(route, owner, view);
        Ok(())
    }

    fn key(&mut self, route: Route, lhs: &str) -> Result<()> {
        let owner = self
            .info
            .keys
            .get(lhs)
            .with_context(|| format!("Unknown key {lhs}"))?
            .owner
            .clone();
        self.activate(&owner)
            .with_context(|| format!("{lhs} ({owner})"))?;
        let instance = &self.instances.entries[&owner];
        if let Some(key) = instance.node.keys.iter().find(|k| k.lhs == lhs) {
            let command = config::rhs(&key.rhs)?.to_owned();
            return self.command(route, &command);
        }
        let p = self.plugin(&owner)?;
        let (action, _) = p
            .registrations
            .keys
            .get(lhs)
            .context("missing key registration")?;
        match action.clone() {
            Action::Command(name) => self.command(route, &name),
            Action::Call(callback) => {
                let view = p
                    .invoke(&callback)
                    .with_context(|| format!("{owner} {lhs}"))?;
                self.open(route, owner, view);
                Ok(())
            }
        }
    }

    fn open(&mut self, route: Route, owner: String, view: Option<View>) {
        let Some(view) = view else {
            let _ = self.tx.send(Reply::Handled(route));
            return;
        };
        self.next_id += 1;
        let id = self.next_id;
        let reply = match &view {
            View::Threads { title, .. } => Reply::Open(route, id, title.clone()),
            View::Picker {
                title,
                prompt,
                query,
                ..
            } => Reply::PickerOpen(route, id, title.clone(), prompt.clone(), query.clone()),
        };
        self.panels.retain(|_, panel| panel.pane != route.pane);
        self.panels.insert(
            id,
            Panel {
                pane: route.pane,
                owner,
                view,
            },
        );
        let _ = self.tx.send(reply);
    }

    fn refresh(&self, route: Route, id: u64, rows: &[Summary], query: Option<&str>) -> Result<()> {
        let panel = self.panels.get(&id).context("panel closed")?;
        ensure!(panel.pane == route.pane, "wrong panel");
        let plugin = self.plugin(&panel.owner)?;
        let reply = match (&panel.view, query) {
            (View::Threads { filter, .. }, None) => {
                let matches = plugin
                    .filter(filter, rows)
                    .with_context(|| format!("{} filter", panel.owner))?;
                Reply::Filtered(route, id, matches)
            }
            (View::Picker { items, .. }, Some(query)) => {
                let matches = plugin
                    .pick(items, rows, query)
                    .with_context(|| format!("{} thread_picker.items", panel.owner))?;
                Reply::PickerRows(route, id, matches)
            }
            _ => anyhow::bail!("wrong panel type"),
        };
        let _ = self.tx.send(reply);
        Ok(())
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
        for (owner, instance) in &self.instances.entries {
            if let Some(plugin) = &instance.plugin
                && let Err(e) = plugin.event(name, row)
            {
                errors.push(format!("{owner}: {e:#}"));
            }
        }
        ensure!(errors.is_empty(), "{name}: {}", errors.join(", "));
        Ok(())
    }
}
