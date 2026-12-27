//! A reviewed storage view never participates in the ordinary plugin registry.
//! Each pane owns one cancellation flag and one pair of bounded channels. Even
//! two views of the same script cannot exchange Lua values or late replies.
use super::super::{
    CallbackErrors, Callbacks, Identity, Node, Plugin, Roots, Source, Worker, drafts,
    regions::{Input, Item, Layout},
    source::Frozen,
    store, trust,
};
pub(crate) use super::direct::Review;
use super::{direct, identity, offline::Journal, shared::Scope};
use anyhow::{Context, Result, ensure};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    time::{Duration, Instant, UNIX_EPOCH},
};

const CLOSED: &str = "Storage access ended · review the grant again";
const INVALID: &str = "Storage source changed · reload the plugin and review access";
const BAD_VIEW: &str = "Shared view failed · use a named read-only region view";
type Outcome<T> = std::result::Result<T, &'static str>;

#[derive(Clone)]
pub(super) struct Lease {
    live: Arc<AtomicBool>,
    writable: Arc<AtomicBool>,
    expires: Arc<AtomicU64>,
    last_check: Arc<Mutex<Option<Instant>>>,
}

impl Lease {
    fn new() -> Self {
        Self {
            live: Arc::new(AtomicBool::new(true)),
            writable: Arc::new(AtomicBool::new(false)),
            expires: Arc::new(AtomicU64::new(u64::MAX)),
            last_check: Arc::default(),
        }
    }

    pub fn writable(&self) -> bool {
        self.writable.load(Ordering::Acquire)
    }
    pub fn active(&self) -> bool {
        self.live.load(Ordering::Acquire)
            && UNIX_EPOCH
                .elapsed()
                .is_ok_and(|d| d.as_secs() < self.expires.load(Ordering::Acquire))
            && self
                .last_check
                .lock()
                .is_ok_and(|last| last.is_none_or(|t| t.elapsed() < Duration::from_secs(2)))
    }
    pub fn refresh(&self, writable: bool) {
        if !writable {
            self.writable.store(false, Ordering::Release);
        }
        *self.last_check.lock().unwrap() = Some(Instant::now());
    }
    fn retire(&self) {
        self.live.store(false, Ordering::Release);
    }
}

pub(crate) enum Action {
    Accept { write: bool, size: (usize, usize) },
    Resize(usize, usize),
    Key(char),
}

pub(crate) enum Event {
    Review(Box<Review>, Vec<String>, bool),
    Failed(&'static str),
}

// One mailbox per reviewed pane. Redraws can replace a pending layout but
// never lose the acknowledgement of a key or resize, or invent one.
pub(crate) struct Frame {
    pub layout: Layout,
    pub acknowledged: bool,
    pub status: String,
}

#[derive(Clone, Default)]
struct Latest(Arc<Mutex<Option<Frame>>>);

impl Latest {
    fn replace(&self, mut frame: Frame) {
        let mut pending = self.0.lock().unwrap();
        frame.acknowledged |= pending.as_ref().is_some_and(|p| p.acknowledged);
        *pending = Some(frame);
    }
    fn take(&self) -> Option<Frame> {
        self.0.lock().unwrap().take()
    }
}

pub(crate) struct Session {
    latest: Latest,
    lease: Lease,
    actions: SyncSender<Action>,
    pub events: Receiver<Event>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.lease.retire();
    }
}

impl Session {
    pub fn open(name: String, view: String, profile: PathBuf, generation: u64) -> (Self, Open) {
        let lease = Lease::new();
        let latest = Latest::default();
        let (actions, rx) = mpsc::sync_channel(2);
        let (tx, events) = mpsc::sync_channel(3);
        (
            Self {
                latest: latest.clone(),
                lease: lease.clone(),
                actions,
                events,
            },
            Open {
                latest,
                name,
                view,
                profile,
                generation,
                lease,
                tx,
                rx,
            },
        )
    }
    pub fn active(&self) -> bool {
        self.lease.active()
    }
    pub fn take_frame(&self) -> Option<Frame> {
        self.latest.take().filter(|_| self.active())
    }
    pub fn close(&self) {
        self.lease.retire();
        self.latest.take();
    }
    pub fn writable(&self) -> bool {
        self.lease.writable()
    }
    pub fn send(&self, action: Action) -> bool {
        self.active() && self.actions.try_send(action).is_ok()
    }
}

pub(crate) struct Open {
    latest: Latest,
    name: String,
    view: String,
    profile: PathBuf,
    generation: u64,
    lease: Lease,
    tx: SyncSender<Event>,
    rx: Receiver<Action>,
}

// Keep the exact owner and dependency approvals. A named or global reload
// invalidates the live flag through Instance::drop, including staged replies.
struct Sources {
    roots: Roots,
    owner: Node,
    source: Source,
    id: String,
    labels: Vec<String>,
    approvals: Vec<(String, Identity)>,
    paths: Vec<(PathBuf, PathBuf)>,
    frozen: Vec<Frozen>,
}

impl Sources {
    fn valid(&self) -> bool {
        if identity::identifier(&self.roots, &self.source, false)
            .as_ref()
            .ok()
            != Some(&self.id)
        {
            return false;
        }
        if self
            .paths
            .iter()
            .any(|(path, reviewed)| path.canonicalize().as_ref().ok() != Some(reviewed))
        {
            return false;
        }
        if self.approvals.is_empty() {
            return true;
        }
        let Ok(current) = trust::read(&self.roots) else {
            return false;
        };
        self.approvals.iter().all(|(name, id)| {
            current.contains(id)
                && match id {
                    Identity::Local(_) => true,
                    Identity::Distribution { .. } => false,
                    Identity::Git { source, commit } => {
                        store::read(&self.roots).is_ok_and(|lock| {
                            lock.plugins
                                .get(name)
                                .is_some_and(|pin| pin.source == *source && pin.commit == *commit)
                        })
                    }
                }
        })
    }
}

impl Worker {
    fn storage_sources(&mut self, req: &Open) -> Result<Sources> {
        ensure!(
            req.generation == self.info.generation && req.lease.active(),
            "retired request"
        );
        let (review, roots) = self.private_identity(&req.name)?;
        let entry = &self.instances.entries[&req.name];
        let source = entry.buffer_source();
        let owner = entry.node.clone();
        let id = identity::identifier(&self.roots, &source, false)?;
        let mut approvals = Vec::new();
        let mut paths = Vec::new();
        for name in std::iter::once(&req.name).chain(&owner.dependencies) {
            let entry = self
                .instances
                .entries
                .get_mut(name)
                .context("missing dependency")?;
            entry.track_storage(&req.lease.live)?;
            let resolved = entry.buffer_source();
            match (&entry.node.source, &resolved) {
                (Source::Local(alias), Source::Local(path))
                | (Source::Personal(alias), Source::Personal(path)) => {
                    paths.push((alias.clone(), path.clone()))
                }
                _ => (),
            }
            match resolved {
                Source::Git(source) => approvals.push((
                    name.clone(),
                    Identity::Git {
                        source,
                        commit: entry.commit().context("missing revision")?.into(),
                    },
                )),
                Source::Local(path) => approvals.push((name.clone(), Identity::Local(path))),
                Source::Personal(_) => (),
                Source::Bundled => anyhow::bail!("bundled provider"),
            }
        }
        let frozen = roots
            .into_iter()
            .map(|r| r.freeze())
            .collect::<Result<_>>()?;
        Ok(Sources {
            roots: self.roots.clone(),
            owner,
            source,
            id,
            approvals,
            paths,
            labels: review.sources,
            frozen,
        })
    }

    pub(in crate::plugins::runtime) fn open_storage_view(&mut self, mut req: Open) {
        let Ok(sources) = self.storage_sources(&req) else {
            req.fail("Load and approve the plugin, then run orbmux plug storage-id NAME");
            return;
        };
        if req.profile.is_relative() {
            req.profile = self.roots.config.join(&req.profile);
        }
        // Never block the normal Lua worker on network access, and never
        // move a Lua function to another thread.
        let _ = std::thread::Builder::new()
            .name("plugin-storage".into())
            .spawn(move || {
                if let Err(message) = req.run(sources) {
                    req.fail(message)
                }
            });
    }
}

impl Open {
    fn fail(&self, message: &'static str) {
        let _ = self.tx.try_send(Event::Failed(message));
        self.lease.retire();
    }

    fn send(&self, event: Event) -> Outcome<()> {
        if !self.lease.active() {
            return Err(CLOSED);
        }
        self.tx.try_send(event).map_err(|_| CLOSED)
    }

    fn run(&self, mut sources: Sources) -> Outcome<()> {
        let mut client = match direct::Client::load(&self.profile, &sources.id) {
            Ok(client) => client,
            Err(error) => {
                Journal::inaccessible(&sources.roots, &self.profile, &sources.id)?;
                return Err(error);
            }
        };
        client.guard(self.lease.live.clone());
        let journal = Journal::new(&sources.roots, &self.profile, &client);
        let check = |client: &direct::Client| -> Outcome<(bool, bool)> {
            match client.check() {
                Ok(write) => Ok((write, false)),
                Err(direct::OFFLINE) => {
                    journal.inspect(None)?;
                    let saved = journal.cached()?;
                    if saved.rows.is_empty() {
                        return Err(super::offline::NO_CACHE);
                    }
                    Ok((saved.writable, true))
                }
                Err(message) => {
                    if self.lease.active() {
                        journal.deny()?;
                    }
                    Err(message)
                }
            }
        };
        let (writable, offline) = check(&client)?;
        journal.inspect((!offline).then_some(writable))?;
        let mut review = client.review();
        review.writable &= writable;
        self.lease
            .expires
            .store(review.expires_at, Ordering::Release);
        self.lease
            .writable
            .store(review.writable, Ordering::Release);
        self.send(Event::Review(
            Box::new(review),
            std::mem::take(&mut sources.labels),
            offline,
        ))?;
        let (write, mut size) = match self.rx.recv_timeout(Duration::from_secs(120)) {
            Ok(Action::Accept { write, size }) => (write, size),
            _ => return Err(CLOSED),
        };
        if !self.lease.active() || !sources.valid() {
            if self.lease.active() {
                journal.deny()?;
            }
            return Err(INVALID);
        }
        let roots = std::mem::take(&mut sources.frozen)
            .into_iter()
            .map(Frozen::open)
            .collect();
        let owner = sources.owner.clone();
        let lease = self.lease.clone();
        client.review_source(move || {
            if !lease.active() || !sources.valid() {
                return false;
            }
            // One bounded HTTP exchange at a time. A local validation
            // heartbeat keeps the worker responsive through a lost reply.
            lease.refresh(true);
            true
        });
        let (writable, offline) = check(&client)?;
        self.lease.refresh(write && writable);
        let journal = if offline || client.receipts() {
            if !offline {
                journal.authorize(writable)?;
            }
            Some(journal)
        } else {
            // A legacy peer supports connected-only operations.
            journal.deny()?;
            None
        };
        let scope = Scope::new(client, self.lease.clone(), journal, offline);
        let plugin = Plugin::load_with(&owner, roots, 1, || {
            let vm = drafts::private_vm()?;
            vm.set_app_data(scope);
            Ok(vm)
        })
        .map_err(|_| BAD_VIEW)?;
        // No logger, global events, exported actions, debugger, local store,
        // lifecycle hooks, draft permissions or private thread summaries.
        let callbacks = Callbacks {
            plugin: &plugin,
            errors: &CallbackErrors::default(),
        };
        let decl = callbacks.named_view(&self.view).map_err(|_| BAD_VIEW)?;
        if decl.regions.is_none() || decl.threads || decl.filter || decl.panels.is_some() {
            return Err(BAD_VIEW);
        }
        let verify = || -> Outcome<()> {
            if !self.lease.active() {
                return Err(CLOSED);
            }
            plugin
                .lua
                .app_data_mut::<Scope>()
                .ok_or(CLOSED)?
                .check()
                .map_err(|_| CLOSED)
        };
        let mut layout: Option<(Option<String>, Vec<Item>)> = None;
        // A loading frame may have no selectable regions. Select the first
        // real row once, without reselecting a filtered-out item later.
        let mut initial = true;
        let mut key = None;
        let mut acknowledged = true;
        let mut deadline = Instant::now() + super::INTERVAL;
        let view = decl.view_id.ok_or(BAD_VIEW)?;
        loop {
            if acknowledged {
                verify()?;
            }
            let mut input = Input {
                dashboard: None,
                width: size.0,
                height: size.1,
                initial,
                selected: layout.as_ref().and_then(|(selection, _)| selection.clone()),
                movement: None,
                threads: vec![],
                query: None,
            };
            if let (Some(k), Some((_, items))) = (key.take(), &layout)
                && decl.mapping(k).is_ok()
            {
                callbacks
                    .move_region(&decl, &mut input, k, items)
                    .map_err(|_| BAD_VIEW)?;
            }
            let next = callbacks.regions(&decl, input).map_err(|_| BAD_VIEW)?;
            verify()?;
            initial &= next.regions.is_empty();
            layout = Some((next.selected.clone(), next.regions.clone()));
            let status = plugin
                .lua
                .app_data_ref::<Scope>()
                .ok_or(CLOSED)?
                .sync_status();
            self.latest.replace(Frame {
                layout: next,
                acknowledged,
                status,
            });
            acknowledged = false;
            loop {
                // A fixed deadline keeps keyboard traffic from starving a
                // subscription. One worker handles every key of this view.
                let added = plugin
                    .lua
                    .app_data_ref::<Scope>()
                    .ok_or(CLOSED)?
                    .has_new_watches();
                if added || Instant::now() >= deadline {
                    let redraw = Scope::poll(&plugin.lua, view).map_err(|error| {
                        if error == direct::UNSUPPORTED {
                            error
                        } else {
                            CLOSED
                        }
                    })?;
                    deadline = Instant::now() + super::INTERVAL;
                    if redraw {
                        break;
                    }
                }
                match self
                    .rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                {
                    Ok(Action::Key(k)) => {
                        acknowledged = true;
                        key = Some(k);
                        break;
                    }
                    Ok(Action::Resize(w, h)) => {
                        acknowledged = true;
                        size = (w, h);
                        break;
                    }
                    Err(RecvTimeoutError::Timeout) => continue,
                    _ => return Err(CLOSED),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: usize, acknowledged: bool) -> Frame {
        Frame {
            layout: Layout {
                action: None,
                titles: vec![],
                width,
                height: 1,
                selected: None,
                private_selection: false,
                regions: vec![],
                drawings: vec![],
            },
            acknowledged,
            status: String::new(),
        }
    }

    #[test]
    fn coalescing_keeps_one_frame_and_only_real_acknowledgements() {
        let open = || Session::open("cards".into(), "board".into(), "peer.json".into(), 1);
        let (pane, worker) = open();
        for n in 1..=1000 {
            worker.latest.replace(frame(n, n == 1));
        }
        let newest = pane.take_frame().unwrap();
        assert_eq!(newest.layout.width, 1000);
        assert!(newest.acknowledged);
        assert!(pane.take_frame().is_none());
        worker.latest.replace(frame(1001, false));
        assert!(!pane.take_frame().unwrap().acknowledged);

        let (replacement, _live) = open();
        pane.close();
        worker.latest.replace(frame(1002, true));
        assert!(pane.take_frame().is_none());
        assert!(replacement.take_frame().is_none());
    }
}
