//! One worker per interactive client. No Lua values cross these channels.
mod api;
pub mod attachment;
mod buffers;
mod callbacks;
pub mod canvas;
pub(crate) mod composer;
pub mod connections;
pub(crate) mod dashboard;
pub(crate) mod debug;
mod dev;
mod diagnostics;
mod distributions;
mod draft_api;
pub(crate) mod drafts;
mod exposed;
pub(super) mod fixture;
pub(crate) mod inspect;
mod instances;
mod lifecycle;
mod location;
mod payload;
mod pickers;
pub(crate) mod playground;
mod previews;
pub(crate) mod reader;
pub mod regions;
pub(crate) mod reload;
mod source;
pub(crate) mod storage;
#[cfg(test)]
mod tests;

use super::{
    BUNDLED_COMPOSER_ID, BUNDLED_DASHBOARD_ID, BUNDLED_READER_ID, config,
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
pub use diagnostics::Message;
use instances::Instances;
pub use instances::validate;
pub use location::Location;
use pickers::Candidates;
pub use pickers::{PickerKind, PickerTab};
pub use previews::Access;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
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
    // Pickers and live regions get the invoking pane's workspace labels. Events span panes.
    #[serde(default, skip_serializing)]
    pub workspace_name: String,
    // Excerpts enter Lua only through the per-instance pane projection.
    #[serde(default, skip_serializing)]
    pub last_user_message: Option<String>,
    #[serde(default, skip_serializing)]
    pub last_agent_message: Option<String>,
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
    pub fn get(&self, name: &str) -> Option<usize> {
        Some(match name {
            "parked" => self.parked,
            "working" => self.working,
            "waiting_for_you" => self.waiting_for_you,
            "turn_finished" => self.turn_finished,
            "failed" => self.failed,
            "interrupted" => self.interrupted,
            "ready_for_review" => self.ready_for_review,
            "done" => self.done,
            _ => return None,
        })
    }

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

pub enum DashboardInput {
    Command(String),
    Key(String),
    Buffer(u64, BufferKey),
}

// An exposed Lua function can retain a host function from registration.
// Check the execution context when entering the host, even for nested calls.
fn deny_debug(lua: &mlua::Lua) -> mlua::Result<()> {
    if exposed::active(lua) {
        return Err(mlua::Error::runtime(
            "host operations are unavailable during live evaluation",
        ));
    }
    Ok(())
}

pub enum Job {
    StorageView(Box<storage::view::Open>),
    Console(debug::Request),
    Inspect(Route, Option<u64>, mpsc::Sender<inspect::Snapshot>),
    VerifyLocation(Route, Box<Location>, mpsc::Sender<Result<(PathBuf, usize)>>),
    Foreground(Route, Arc<dashboard::Snapshot>, DashboardInput),
    Draft(Route, Box<drafts::Job>),
    Reader(Route, Box<reader::Job>),
    Composer(Route, composer::Job),
    Attached(attachment::Request),
    PrepareAttachment(attachment::Preparation),
    Connect(Arc<connections::Scope>, Vec<connections::Signal>),
    Reload,
    ReloadKeeping(Vec<Option<String>>, Box<reload::Request>),
    ReloadLocal(Box<reload::Request>),
    Dev(String, bool),
    PollDev,
    Reap,
    Dashboard(Route),
    Window(Route, String),
    Invoke(Route, String),
    Key(Route, String),
    Event(Event),
    Events(u64, Vec<Event>),
    Filter(Route, u64, Vec<Summary>),
    Pick(Route, u64, Vec<Summary>, String),
    PickTabs(Route, u64, Vec<PickerTab>, String),
    PickSelect(Route, u64, String),
    BufferKey(Route, u64, BufferKey),
    MoveBuffer(Route, u64, u64),
    Canvas(Route, u64, canvas::Input),
    Regions(Route, u64, regions::Input),
    Statusline(Route, StatusCounts, usize),
    Close(u64),
    ClosePanes(Vec<u64>),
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
    Storage(u64, Vec<String>),
    DashboardAction(Route, Arc<dashboard::Snapshot>, Box<dashboard::Request>),
    Draft(Route, Box<drafts::Response>),
    Connected(Arc<connections::Scope>, Vec<u64>, Option<String>),
    Registry(Box<Registry>),
    LocalReload(Box<reload::Update>),
    Dev(Option<(String, [u8; 32])>, Option<String>),
    Dashboard(Route, u64, Box<BufferSpec>),
    Handled(Route),
    Navigate(Route, Navigation),
    Open(Route, u64, String, String),
    Filtered(Route, u64, Vec<String>),
    PickerOpen(Route, u64, String, String, String, String, PickerKind),
    PickerRows(Route, u64, Vec<PickerRow>),
    BufferOpen(Route, u64, Box<BufferSpec>),
    BufferEdit(Route, u64, u64, Option<String>),
    Canvas(Route, u64, Result<canvas::Canvas, String>),
    Regions(Route, u64, Result<regions::Layout, String>),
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
    pub dashboard: Option<Result<config::Dashboard, String>>,
    pub reader: Option<Result<config::Dashboard, String>>,
    pub composer: Option<Result<config::Dashboard, String>>,
    pub layout: Option<config::Layout>,
    pub styles: Arc<config::Styles>,
    pub tabs: config::TabConfig,
    pub attachment: Option<config::Attachment>,
    pub(crate) attachment_source: Option<String>,
    pub attachment_errors: BTreeMap<String, String>,
    pub connections: Option<config::Connections>,
    pub(crate) connections_source: Option<String>,
    // A revoked factory removes its callbacks immediately. The client keeps
    // the old windows (and any private input) until a valid replacement.
    pub recovering_layout: bool,
    // A failed replacement leaves the current panels and routes valid.
    pub dashboard_reload_error: Option<String>,
    // The short notice is cleared after announce(). Inspectors still need
    // to distinguish a rejected profile and individual groups kept alive.
    pub(crate) rejected_profile: bool,
    pub(crate) retained: BTreeSet<String>,
    pub placements: BTreeMap<String, config::Placement>,
    pub commands: BTreeMap<String, Binding>,
    pub keys: BTreeMap<String, Binding>,
    pub handlers: BTreeMap<String, Vec<String>>,
    pub statusline: Option<String>,
    pub diagnostics: Vec<String>,
    pub watching: BTreeSet<String>,
    pub pending: Vec<PathBuf>,
    pub loaded: BTreeMap<String, Duration>,
    pub previews: BTreeMap<String, Access>,
    pub deferred: Vec<String>,
    pub graph: Graph,
    pub lock: store::Lock,
}

impl Registry {
    fn thread_roles(&self) -> impl Iterator<Item = &config::Dashboard> {
        [&self.reader, &self.composer]
            .into_iter()
            .filter_map(|choice| choice.as_ref()?.as_ref().ok())
    }

    fn keeps_windows(&self, input: &config::Declarations, keep: &[Option<String>]) -> bool {
        let mut ordinary = Vec::new();
        for slot in keep {
            if let Some((page, window)) = slot.as_deref().and_then(|s| s.split_once('/')) {
                let Some(next) = input.attachment.as_ref().and_then(|p| p.layouts.get(page)) else {
                    return false;
                };
                // Manual splits survive only if there is no rearrangement.
                if window.is_empty() {
                    if self.attachment_errors.contains_key(page)
                        || self.attachment.as_ref().and_then(|p| p.layouts.get(page)) != Some(next)
                    {
                        return false;
                    }
                } else if !next.windows().iter().any(|(name, _)| *name == window) {
                    return false;
                }
            } else {
                ordinary.push(slot.as_deref());
            }
        }
        let next = input.layout.as_ref();
        if ordinary.is_empty() || (!self.recovering_layout && self.layout.as_ref() == next) {
            return true;
        }
        // The first transition can carry one unnamed draft into the focus.
        if !self.recovering_layout && self.layout.is_none() && ordinary == [None] {
            return true;
        }
        let Some(next) = next else { return false };
        let windows = next.windows();
        ordinary
            .into_iter()
            .all(|required| windows.iter().any(|(name, _)| Some(*name) == required))
    }

    // A standalone dashboard has no window name. Keep declaration order for
    // deterministic factory calls even when the panes mount in another order.
    pub(crate) fn homes(&self) -> Vec<(Option<&str>, &config::Dashboard)> {
        if let Some(layout) = &self.layout {
            layout
                .windows()
                .into_iter()
                .map(|(name, choice)| (Some(name), choice))
                .collect()
        } else if let Some(Ok(choice)) = &self.dashboard {
            vec![(None, choice)]
        } else {
            Vec::new()
        }
    }
}

pub struct Runtime {
    jobs: SyncSender<Job>,
    replies: Receiver<Reply>,
    errors: CallbackErrors,
}

impl Runtime {
    pub fn start(roots: Roots, clean: bool) -> Self {
        Self::spawn(roots, clean, false)
    }

    pub fn start_reader(roots: Roots, clean: bool) -> Self {
        Self::spawn(roots, clean, true)
    }

    fn spawn(roots: Roots, clean: bool, direct_reader: bool) -> Self {
        let (jobs, queue) = mpsc::sync_channel(32);
        let (tx, replies) = mpsc::sync_channel(32);
        let errors = CallbackErrors::default();
        let worker_errors = errors.clone();
        std::thread::spawn(move || {
            let mut worker = Worker::new(roots, clean, direct_reader, tx, worker_errors);
            worker.dispatch(Job::Reload);
            let mut deadline = Instant::now() + storage::INTERVAL;
            loop {
                let refresh = Instant::now() >= deadline;
                let Some(changed) = worker.storage_updates(refresh) else {
                    let Ok(job) = queue.recv() else { break };
                    worker.dispatch(job);
                    continue;
                };
                if refresh {
                    deadline = Instant::now() + storage::INTERVAL;
                }
                if !changed.is_empty()
                    && worker
                        .tx
                        .send(Reply::Storage(worker.info.generation, changed))
                        .is_err()
                {
                    break;
                }
                match queue.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(job) => worker.dispatch(job),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
            worker
                .instances
                .unload(&worker.roots, &worker.info, &worker.leases);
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

    /// The worker announces its initial registry before processing any jobs.
    pub fn initial(&self) -> Result<Registry> {
        match self
            .replies
            .recv()
            .context("Plug worker stopped during startup")?
        {
            Reply::Registry(info) => Ok(*info),
            _ => anyhow::bail!("missing initial Plug registry"),
        }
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

// On first launch the recovery screen can explain the selected factory.
// Reload notices have one line and need the actual callback error first.
fn factory_check<T>(generation: u64, role: &str, result: Result<T>) -> Result<T> {
    if generation == 0 {
        result.with_context(|| {
            format!("Check orb.ui.{role} and the configured view, then :Plug reload")
        })
    } else {
        result
    }
}

struct Panel {
    pane: u64,
    owner: String,
    view: View,
    // A custom selection belongs to one accepted query in one pane.
    choices: Option<(Route, BTreeSet<String>)>,
    // None is an overlay, "" is the standalone root. Named attachment
    // windows keep their layout prefix so identical local names stay apart.
    dashboard: Option<String>,
}

struct Worker {
    dev: dev::Watches,
    private: BTreeMap<String, drafts::Private>,
    scope: Option<Arc<connections::Scope>>,
    roots: Roots,
    clean: bool,
    direct_reader: bool,
    prepared: BTreeMap<Option<String>, buffers::Declaration>,
    active_layouts: BTreeSet<String>,
    tx: SyncSender<Reply>,
    info: Registry,
    instances: Instances,
    errors: CallbackErrors,
    leases: Leases,
    panels: BTreeMap<u64, Panel>,
    next_id: u64,
}

impl Worker {
    fn new(
        roots: Roots,
        clean: bool,
        direct_reader: bool,
        tx: SyncSender<Reply>,
        errors: CallbackErrors,
    ) -> Self {
        Self {
            dev: dev::Watches::default(),
            private: BTreeMap::new(),
            scope: None,
            roots,
            clean,
            direct_reader,
            prepared: BTreeMap::new(),
            active_layouts: BTreeSet::new(),
            tx,
            info: Registry::default(),
            instances: Instances::with_messages(errors.messages.clone()),
            errors,
            leases: Leases::default(),
            panels: BTreeMap::new(),
            next_id: 0,
        }
    }

    fn dispatch(&mut self, job: Job) {
        if !matches!(
            job,
            Job::Reload | Job::ReloadKeeping(..) | Job::ReloadLocal(_)
        ) {
            self.retire_distribution_callbacks();
        }
        if !matches!(job, Job::Reload | Job::ReloadKeeping(..)) {
            self.retire_previews(false);
        }
        self.retire_drafts(matches!(job, Job::Reload | Job::ReloadKeeping(..)));
        let route = match &job {
            Job::Inspect(r, ..)
            | Job::VerifyLocation(r, ..)
            | Job::Composer(r, _)
            | Job::Reader(r, _)
            | Job::Draft(r, _)
            | Job::Foreground(r, ..)
            | Job::Dashboard(r)
            | Job::Window(r, _)
            | Job::Invoke(r, _)
            | Job::Key(r, _)
            | Job::Filter(r, ..)
            | Job::Pick(r, ..)
            | Job::PickTabs(r, ..)
            | Job::PickSelect(r, ..)
            | Job::BufferKey(r, ..)
            | Job::MoveBuffer(r, ..)
            | Job::Canvas(r, ..)
            | Job::Regions(r, ..)
            | Job::Statusline(r, ..) => Some(*r),
            _ => None,
        };
        if route.is_some_and(|r| r.generation != self.info.generation) {
            return;
        }
        let result = match job {
            Job::StorageView(request) => {
                self.open_storage_view(*request);
                Ok(())
            }
            Job::Console(request) => {
                self.console(request);
                Ok(())
            }
            Job::Inspect(route, panel, tx) => {
                let _ = tx.send(self.inspect(route.pane, panel));
                Ok(())
            }
            Job::VerifyLocation(_, location, tx) => {
                let _ = tx.send(self.verify_location(&location));
                Ok(())
            }
            Job::Composer(_, job) => {
                self.composer_job(job);
                Ok(())
            }
            Job::Reader(_, job) => {
                self.reader_job(*job);
                Ok(())
            }
            Job::Draft(route, job) => {
                self.draft_job(route, *job);
                Ok(())
            }
            Job::Attached(request) => {
                request.run(self);
                Ok(())
            }
            Job::PrepareAttachment(request) => {
                request.run(self);
                Ok(())
            }
            Job::Connect(scope, signals) => {
                self.connect(scope, signals);
                Ok(())
            }
            Job::Reap => Ok(()),
            Job::Dev(name, enabled) => self.toggle_watch(name, enabled),
            Job::PollDev => {
                self.poll_dev(std::time::Instant::now());
                Ok(())
            }
            Job::Reload => {
                self.reload(&[]);
                Ok(())
            }
            Job::ReloadKeeping(keep, request) => {
                self.reload_profile(&keep, &request);
                Ok(())
            }
            Job::ReloadLocal(request) => {
                self.reload_local(*request);
                Ok(())
            }
            Job::Dashboard(route) => self.mount_dashboard(route, None),
            Job::Window(route, name) => self.mount_dashboard(route, Some(name)),
            Job::Foreground(route, snapshot, input) => match input {
                DashboardInput::Command(name) => self.command(route, &name, Some(snapshot)),
                DashboardInput::Key(lhs) => self.key(route, &lhs, Some(snapshot)),
                DashboardInput::Buffer(id, key) => self.buffer_key(route, id, key, Some(snapshot)),
            },
            Job::Invoke(route, name) => self.command(route, &name, None),
            Job::Key(route, key) => self.key(route, &key, None),
            Job::Event(event) => self.event(event),
            Job::Events(generation, events) => {
                if generation == self.info.generation {
                    for event in events {
                        self.dispatch(Job::Event(event));
                    }
                }
                Ok(())
            }
            Job::Filter(route, id, rows) => self.filter(route, id, &rows),
            Job::Pick(route, id, rows, query) => {
                self.pick(route, id, Candidates::Threads(&rows), &query)
            }
            Job::PickTabs(route, id, tabs, query) => {
                self.pick(route, id, Candidates::Tabs(&tabs), &query)
            }
            Job::PickSelect(route, id, key) => self.pick_select(route, id, key),
            Job::BufferKey(route, id, input) => self.buffer_key(route, id, input, None),
            Job::MoveBuffer(route, id, destination) => {
                // Only the client can allocate a sibling. This job precedes
                // all render and key jobs for its new, unique pane ID.
                if let Some(panel) = self.panels.get_mut(&id)
                    && panel.pane == route.pane
                    && panel.dashboard.is_none()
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
            Job::Regions(route, id, mut input) => {
                let result = self
                    .buffer(route, id)
                    .and_then(|(callbacks, decl)| {
                        input.prepare(decl);
                        let mut action = None;
                        if let Some((key, items)) = input.movement.take() {
                            ((), action) = self.mapped(id, callbacks.plugin, || {
                                dashboard::run(
                                    &callbacks.plugin.lua,
                                    input.dashboard.clone(),
                                    true,
                                    || callbacks.move_region(decl, &mut input, key, &items),
                                )
                            })?;
                        }
                        let mut layout = callbacks.regions(decl, input)?;
                        layout.action = action.map(Box::new);
                        Ok(layout)
                    })
                    .map_err(|e| plain(&format!("{e:#}")));
                let _ = self.tx.send(Reply::Regions(route, id, result));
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
            Job::ClosePanes(ids) => {
                let mut removed = BTreeSet::new();
                for panel in self.panels.values().filter(|p| ids.contains(&p.pane)) {
                    if let Some((page, _)) =
                        panel.dashboard.as_deref().and_then(|s| s.split_once('/'))
                    {
                        removed.insert(page.to_owned());
                    }
                }
                self.panels.retain(|_, panel| !ids.contains(&panel.pane));
                for page in removed {
                    let prefix = format!("{page}/");
                    if !self.panels.values().any(|panel| {
                        panel
                            .dashboard
                            .as_ref()
                            .is_some_and(|s| s.starts_with(&prefix))
                    }) {
                        self.active_layouts.remove(&page);
                        self.prepared.retain(|slot, _| {
                            !slot.as_ref().is_some_and(|s| s.starts_with(&prefix))
                        });
                    }
                }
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
        let _ = self.tx.send(Reply::Registry(Box::new(self.info.clone())));
        self.info.dashboard_reload_error = None;
    }

    fn reload(&mut self, keep: &[Option<String>]) {
        self.reload_profile(keep, &Default::default());
    }

    fn reload_profile(&mut self, keep: &[Option<String>], request: &reload::Request) {
        if !self.clean
            && let Err(error) = self.load_configuration(keep, request)
        {
            self.errors.messages.reload("client", false);
            let detail = format!("Reload failed: {error:#}");
            let diagnostic = plain(&detail);
            if !self.info.diagnostics.contains(&diagnostic) {
                self.info.diagnostics.push(diagnostic.clone());
            }
            if self.info.generation != 0 {
                // Preserve the full path in health diagnostics. In the short
                // notice, show the reason before a narrow window clips it.
                if !self.info.graph.reviewed.is_empty() {
                    // A rejected update can also race another disk change.
                    // Verify the live leases even if the old lock is back.
                    self.reject_configuration(None);
                }
                let notice = if let Some(recovery) = self.update_recovery() {
                    if !self.info.diagnostics.contains(&recovery) {
                        self.info.diagnostics.insert(0, recovery.clone());
                    }
                    format!("Reload failed · {recovery} · :Plug health")
                } else if !self.info.graph.distributions.is_empty()
                    && error.chain().nth(1).is_some()
                {
                    format!("Reload failed: {} · {error}", error.root_cause())
                } else {
                    let path = format!("{}: ", self.roots.config.join("init.lua").display());
                    detail.replacen(&path, "", 1)
                };
                self.info.rejected_profile = true;
                self.info.dashboard_reload_error = Some(plain(&notice));
                self.announce();
                return;
            }
            // A malformed profile must never implicitly enable a bundle.
            self.info.reader = Some(Err(diagnostic.clone()));
            self.info.composer = Some(Err(diagnostic.clone()));
            if !self.direct_reader {
                self.info.dashboard = Some(Err(diagnostic));
            }
        } else if self.info.generation != 0 {
            self.errors.messages.reload("client", true);
        }
        self.scope = None;
        self.info.generation += 1;
        self.panels.clear();
        self.announce();
    }

    fn reject_configuration(&mut self, graph: Option<&Graph>) {
        self.retire_previews(true);
        let revoked = self
            .instances
            .revoke_against(&self.roots, &self.info, &self.leases, graph);
        for name in &revoked {
            if let Some(access) = self.info.previews.get(name) {
                access.retire();
            }
        }
        self.remove_retired(false);
        self.retire_changed(&revoked);
    }

    fn load_configuration(
        &mut self,
        keep: &[Option<String>],
        request: &reload::Request,
    ) -> Result<()> {
        let input = config::read(&self.roots).map_err(|error| {
            self.reject_configuration(None);
            config::profile_error(error)
        })?;
        let graph = graph::resolve(&input);
        if let Some(message) = graph.selection_error() {
            self.reject_configuration(graph.interface_error.is_none().then_some(&graph));
            anyhow::bail!("{message}");
        }
        // Reject edits that would discard a draft before retiring live VMs.
        // A grant explicitly revoked by the user still takes effect.
        if !self.direct_reader && !self.info.keeps_windows(&input, keep) {
            self.retire_previews(false);
            return Err(anyhow::anyhow!("keep windows with drafts open")
                .context(config::InvalidHome("layout")));
        }
        self.retire_previews(true);
        let home = config::InvalidHome(if input.layout.is_some() {
            "layout"
        } else {
            "dashboard"
        });
        let (lock, leases) = store::acquire(&self.roots).map_err(|error| {
            let error = config::profile_error(error);
            if !self.direct_reader && (input.dashboard.is_some() || input.layout.is_some()) {
                error.context(home)
            } else if input.reader.is_some() {
                error.context(config::InvalidHome("reader"))
            } else if input.composer.is_some() {
                error.context(config::InvalidHome("composer"))
            } else {
                error
            }
        })?;
        if let Some(resolved) = &input.resolved_lock {
            anyhow::ensure!(
                resolved == &lock,
                "distribution lock changed · retry :Plug reload"
            );
        }
        // Resolve the role before preparing any VM. A layout supplies its
        // own homes, and direct readers never need a dashboard.
        let provider = |choice, label: &str, bundled: &str| {
            let view = label.to_ascii_lowercase();
            match choice {
                Some(config::ProviderChoice::Plugin(choice)) => Ok(choice),
                Some(config::ProviderChoice::Disabled) => {
                    Err(format!("{label} disabled by plug.{view}(false)"))
                }
                None => Ok(config::Dashboard {
                    plugin: bundled.into(),
                    view,
                }),
            }
        };
        let mut info = Registry {
            generation: self.info.generation,
            dashboard: (!self.direct_reader && input.layout.is_none())
                .then(|| provider(input.dashboard, "Dashboard", BUNDLED_DASHBOARD_ID)),
            reader: Some(provider(input.reader, "Reader", BUNDLED_READER_ID)),
            composer: Some(provider(input.composer, "Composer", BUNDLED_COMPOSER_ID)),
            styles: Arc::new(input.styles),
            layout: input.layout.filter(|_| !self.direct_reader),
            tabs: if self.direct_reader {
                config::TabConfig::default()
            } else {
                input.tabs
            },
            attachment: input.attachment.filter(|_| !self.direct_reader),
            attachment_source: input.attachment_source,
            connections: input.connections.filter(|_| !self.direct_reader),
            connections_source: input.connections_source,
            placements: input.placements,
            diagnostics: graph.diagnostics.iter().map(|d| plain(d)).collect(),
            graph,
            lock,
            ..Registry::default()
        };
        let mut active = self.active_layouts.clone();
        active.retain(|page| {
            info.attachment
                .as_ref()
                .is_some_and(|p| p.layouts.contains_key(page))
        });
        let updating = self.changing_distribution(&info.lock);
        let (mut next, failed) = self
            .instances
            .prepare(&self.roots, &mut info, &leases, &active);
        for (role, label, slot) in [
            ("reader", "Reader", &mut info.reader),
            ("composer", "Composer", &mut info.composer),
        ] {
            let Some(Ok(choice)) = slot else { continue };
            let check = next
                .provider_owner(&choice.plugin, &info.graph, &info.diagnostics, &failed)
                .and_then(|plugin| {
                    let callbacks = Callbacks {
                        plugin,
                        errors: &self.errors,
                    };
                    if updating {
                        // Check the fixtures and live dimensions together below.
                        return Ok(());
                    }
                    let result = match role {
                        "reader" => callbacks.reader_check(&choice.view),
                        "composer" => callbacks.composer_check(&choice.view),
                        _ => unreachable!(),
                    };
                    factory_check(info.generation, role, result)
                })
                .with_context(|| format!("{label} {}/{}", choice.plugin, choice.view));
            if let Err(error) = check {
                if updating || self.retain_previous_home(&next) {
                    return Err(error.context(config::InvalidHome(role)));
                }
                let message = plain(&format!("{error:#}"));
                info.diagnostics.push(message.clone());
                *slot = Some(Err(message));
            }
        }
        let prepared = if matches!(info.dashboard, Some(Err(_))) {
            Ok(BTreeMap::new())
        } else {
            next.prepare_homes(&info, &failed, &self.errors, None)
        };
        let mut prepared = match prepared {
            Ok(all) => all,
            Err(error) => {
                if updating || self.retain_previous_home(&next) {
                    return Err(error.context(home));
                }
                let message = plain(&format!("{error:#}"));
                info.diagnostics.push(message.clone());
                info.layout = None;
                info.recovering_layout = self.info.layout.is_some() || self.info.recovering_layout;
                info.dashboard = Some(Err(message));
                BTreeMap::new()
            }
        };
        // A dormant alternative must not run a factory or prevent an
        // ordinary reload. A visible one gets the same atomic replacement.
        for page in &active {
            match next.prepare_homes(&info, &failed, &self.errors, Some(page)) {
                Ok(all) => prepared.extend(all),
                Err(_) => {
                    let message = "OrbAttached layout unavailable";
                    if updating || self.retain_previous_home(&next) {
                        return Err(anyhow::anyhow!(message).context(config::InvalidHome("layout")));
                    }
                    info.attachment_errors.insert(page.clone(), message.into());
                    info.diagnostics.push(message.into());
                }
            }
        }
        if updating {
            if let Some(owner) = failed
                .iter()
                .find(|name| info.graph.distributions.contains_key(*name))
            {
                anyhow::bail!("Failed to load {owner}");
            }
            next.bindings(&mut info);
            self.draw_profile(&next, request, &info, &prepared)?;
            // Draw callbacks can outlive consent. Discard the whole candidate
            // if the disk revision or any grant changed during staging.
            ensure!(
                store::read(&self.roots)? == info.lock,
                "distribution changed · retry :Plug reload"
            );
            ensure!(
                next.revoke_against(&self.roots, &info, &leases, None)
                    .is_empty(),
                "approval changed · review :Plug install"
            );
        }
        let retired = self.instances.replace(next, failed, &mut info);
        if let Some(links) = &info.connections
            && !self
                .instances
                .entries
                .get(&links.script)
                .is_some_and(|entry| {
                    entry
                        .node
                        .source
                        .routes_for(info.connections_source.as_deref())
                        && entry.plugin.is_some()
                })
        {
            info.diagnostics.push(plain(&format!(
                "plug.connect: routing script {} unavailable",
                links.script
            )));
            info.connections = None;
        }
        self.prepared = prepared;
        self.active_layouts = active;
        info.diagnostics
            .extend(retired.unload(&self.roots, &self.info, &self.leases));
        self.info = info;
        self.leases = leases;
        self.configure_watches();
        Ok(())
    }

    fn retain_previous_home(&mut self, next: &Instances) -> bool {
        if self.info.generation == 0 {
            return false;
        }
        self.instances.retain_eligible(next, &self.info.graph);
        let eligible = &self.instances.entries;
        self.panels
            .retain(|_, panel| eligible.contains_key(&panel.owner));
        // Disabled roles have no owners and can always be retained.
        self.info
            .thread_roles()
            .all(|old| eligible.contains_key(&old.plugin))
            && self
                .info
                .homes()
                .iter()
                .all(|(_, old)| eligible.contains_key(&old.plugin))
            && self.active_layouts.iter().all(|page| {
                self.info.page_homes(Some(page)).is_ok_and(|homes| {
                    homes
                        .iter()
                        .all(|(_, old)| eligible.contains_key(&old.plugin))
                })
            })
    }

    fn mount_dashboard(&mut self, route: Route, window: Option<String>) -> Result<()> {
        let page = window
            .as_deref()
            .and_then(|s| s.split_once('/'))
            .map(|(page, _)| page);
        ensure!(
            page.is_none_or(|name| self.active_layouts.contains(name))
                || self.prepared.contains_key(&window),
            "OrbAttached layout not prepared"
        );
        let (_, choice) = self
            .info
            .page_homes(page)?
            .into_iter()
            .find(|(name, _)| *name == window)
            .context("no matching configured dashboard window")?;
        ensure!(
            !self.callbacks(&choice.plugin)?.plugin.previews.retired(),
            "dashboard owner unavailable"
        );
        let decl = match self.prepared.remove(&window) {
            Some(decl) => decl,
            None => {
                let callbacks = self.callbacks(&choice.plugin)?;
                let decl = if page.is_some() {
                    callbacks.attachment_dashboard(&choice.view)?
                } else {
                    callbacks.dashboard(&choice.view)?
                };
                decl.styled(&self.info.styles, window.as_deref())?
            }
        };
        if let Some(page) = page {
            self.active_layouts.insert(page.to_owned());
        }
        let reply = self.open(
            route,
            choice.plugin.clone(),
            View::Buffer(Box::new(decl)),
            Some(window.unwrap_or_default()),
        );
        let _ = self.tx.send(reply);
        Ok(())
    }

    fn activate(&mut self, owner: &str) -> Result<()> {
        if self
            .instances
            .entries
            .get(owner)
            .is_some_and(|entry| entry.plugin.is_some())
        {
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

    fn command(
        &mut self,
        route: Route,
        name: &str,
        snapshot: Option<Arc<dashboard::Snapshot>>,
    ) -> Result<()> {
        let owner = self
            .info
            .commands
            .get(name)
            .with_context(|| format!("Unknown command :{name}"))?
            .owner
            .clone();
        self.activate(&owner)
            .with_context(|| format!(":{name} ({owner})"))?;
        let callbacks = self.callbacks(&owner)?;
        let (request, action) = callbacks.command(name, snapshot.clone())?;
        self.finish(route, owner, request, snapshot, action);
        Ok(())
    }

    fn key(
        &mut self,
        route: Route,
        lhs: &str,
        snapshot: Option<Arc<dashboard::Snapshot>>,
    ) -> Result<()> {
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
            return self.command(route, &command, snapshot);
        }
        let callbacks = self.callbacks(&owner)?;
        let (request, action) = callbacks.key(lhs, snapshot.clone())?;
        self.finish(route, owner, request, snapshot, action);
        Ok(())
    }

    fn finish(
        &mut self,
        route: Route,
        owner: String,
        request: Option<Request>,
        snapshot: Option<Arc<dashboard::Snapshot>>,
        action: Option<dashboard::Request>,
    ) {
        if let (Some(data), Some(action)) = (snapshot, action) {
            let _ = self
                .tx
                .send(Reply::DashboardAction(route, data, Box::new(action)));
            return;
        }
        let reply = match request {
            None => Reply::Handled(route),
            Some(Request::Navigate(action)) => Reply::Navigate(route, action),
            Some(Request::Open(view)) => self.open(route, owner, view, None),
        };
        let _ = self.tx.send(reply);
    }

    fn buffer_spec(&self, owner: &str, d: &mut buffers::Declaration) -> BufferSpec {
        BufferSpec {
            owner: owner.to_owned(),
            source: self.instances.entries[owner].buffer_source(),
            name: d.name.clone(),
            editable: d.editable,
            render: d.render.is_some(),
            regions: d.regions.is_some(),
            threads: d.threads,
            filter: d.filter,
            panels: d.panels.take(),
            text: std::mem::take(&mut d.text),
            mappings: d.descriptions(),
        }
    }

    fn open(
        &mut self,
        route: Route,
        owner: String,
        mut view: View,
        dashboard: Option<String>,
    ) -> Reply {
        self.next_id += 1;
        let id = self.next_id;
        let reply = match &mut view {
            View::Buffer(d) => {
                let spec = Box::new(self.buffer_spec(&owner, d));
                if dashboard.is_some() {
                    Reply::Dashboard(route, id, spec)
                } else {
                    Reply::BufferOpen(route, id, spec)
                }
            }
            View::Threads { title, .. } => Reply::Open(route, id, title.clone(), owner.clone()),
            View::Picker {
                title,
                prompt,
                query,
                kind,
                ..
            } => Reply::PickerOpen(
                route,
                id,
                title.clone(),
                prompt.clone(),
                query.clone(),
                owner.clone(),
                *kind,
            ),
        };
        // A pane owns one dashboard independently of any overlay. Ordinary
        // buffer placement may target a sibling, so wait for an explicit close.
        if dashboard.is_some() || !matches!(view, View::Buffer(_)) {
            self.panels.retain(|_, panel| {
                panel.dashboard.is_some() != dashboard.is_some() || panel.pane != route.pane
            });
        }
        self.panels.insert(
            id,
            Panel {
                pane: route.pane,
                owner,
                view,
                choices: None,
                dashboard,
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

    fn buffer_key(
        &self,
        route: Route,
        id: u64,
        input: BufferKey,
        snapshot: Option<Arc<dashboard::Snapshot>>,
    ) -> Result<()> {
        let (callbacks, decl) = self.buffer(route, id)?;
        let (result, action) = self.mapped(id, callbacks.plugin, || {
            dashboard::run(&callbacks.plugin.lua, snapshot.clone(), true, || {
                callbacks.buffer_key(decl, &input)
            })
        })?;
        if let (Some(data), Some(action)) = (snapshot, action) {
            ensure!(
                result.is_none(),
                "Choose one dashboard action or buffer edit"
            );
            let _ = self
                .tx
                .send(Reply::DashboardAction(route, data, Box::new(action)));
            return Ok(());
        }
        let _ = self
            .tx
            .send(Reply::BufferEdit(route, id, input.revision, result));
        Ok(())
    }

    fn filter(&self, route: Route, id: u64, rows: &[Summary]) -> Result<()> {
        let panel = self.panels.get(&id).context("panel closed")?;
        ensure!(panel.pane == route.pane, "wrong panel");
        let callbacks = self.callbacks(&panel.owner)?;
        let View::Threads { filter, .. } = &panel.view else {
            anyhow::bail!("wrong panel type");
        };
        let matches = callbacks.filter(filter, rows)?;
        let _ = self.tx.send(Reply::Filtered(route, id, matches));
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
