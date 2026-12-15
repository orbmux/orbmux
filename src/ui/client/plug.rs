//! Each pane owns its overlay and return path. The whole client shares one Lua worker.
mod manager_view;
use super::{
    command_line::{self, Invocation},
    *,
};
use crate::model::lifecycle::Status;
use crate::plugins::{
    events::{self, Tracker},
    graph::Source,
    manager::{self, Action, Plan},
    paths::Roots,
    runtime::{Job, Registry, Reply, Route, Runtime, StatusRight, Summary},
    store,
};
use manager_view::{Choice, ManagerView};
use std::{
    collections::HashSet,
    rc::Rc,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

pub(super) fn summary(row: &ThreadSummary, online: bool) -> Summary {
    Summary {
        execution_host: row.execution_host.clone(),
        thread_id: row.thread_id.clone(),
        session_host: row.session_host.clone(),
        session_id: row.session_id.clone(),
        thread_name: row.thread_name.clone(),
        session_name: row.session_name.clone(),
        status: match row.status {
            Status::Parked => "parked",
            Status::Working => "working",
            Status::WaitingForYou => "waiting_for_you",
            Status::TurnFinished => "turn_finished",
            Status::Failed => "failed",
            Status::Interrupted => "interrupted",
            Status::ReadyForReview => "ready_for_review",
            Status::Done => "done",
        }
        .into(),
        pending_request: row.pending_request.as_ref().map(|req| {
            match req.kind {
                RequestKind::Approval => "approval",
                RequestKind::Question => "question",
            }
            .into()
        }),
        provider: row.provider.clone(),
        online,
    }
}

struct ReturnTo {
    thread: Option<String>,
    selected: String,
    current: String,
    scroll: usize,
}

struct Panel {
    id: u64,
    title: String,
    rows: Vec<String>,
    selected: usize,
    // Preserve the reader behind the overlay and the panel behind its selection.
    return_to: Option<ReturnTo>,
    pending: bool,
}

impl Panel {
    fn update(&mut self, rows: Vec<String>) {
        self.selected = self
            .rows
            .get(self.selected)
            .and_then(|addr| rows.iter().position(|v| v == addr))
            .unwrap_or_else(|| self.selected.min(rows.len().saturating_sub(1)));
        self.rows = rows;
        self.pending = false;
    }

    fn frame(&self, visible: &[Summary], notice: &str, w: usize, h: usize, theme: Theme) -> Frame {
        let mut labels = Vec::new();
        for addr in &self.rows {
            if let Some(row) = visible.iter().find(|r| r.address() == *addr) {
                let offline = if row.online { "" } else { "offline · " };
                labels.push(format!(
                    "{offline}{} · {} / {} · {}",
                    row.thread_name,
                    row.execution_host,
                    row.session_name,
                    row.status.replace('_', " ")
                ));
            }
        }
        let count = if self.pending {
            "…".to_string()
        } else {
            labels.len().to_string()
        };
        let title = format!("{} · {count}", self.title);
        let mut details = vec![];
        if let Some(addr) = self.rows.get(self.selected) {
            details.push(addr.clone());
        } else if !self.pending {
            details.push("No matching threads".into());
        }
        if !notice.is_empty() {
            details.extend(layout::wrap(notice, w));
        }
        (
            layout::chooser(
                &[title],
                &labels,
                self.selected,
                &details,
                &["j/k select", "Enter open", "q close"],
                (w, h),
                theme,
            ),
            None,
        )
    }
}

#[derive(Default)]
pub(super) struct Pane {
    id: u64,
    revision: u64,
    registry: Rc<Registry>,
    status_right: Option<Rc<StatusRight>>,
    line: Option<String>,
    manager: Option<ManagerView>,
    panel: Option<Panel>,
    visible: Vec<Summary>,
    last_screen: Option<String>,
    changed: bool,
    newer: bool,
}

impl Pane {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            ..Self::default()
        }
    }

    fn route(&self) -> Route {
        Route {
            pane: self.id,
            revision: self.revision,
            generation: self.registry.generation.max(1),
        }
    }
    pub fn reset(&mut self) {
        self.revision += 1;
        self.last_screen = None;
        self.panel = None;
        self.visible.clear();
        self.changed = true;
    }
    pub fn observe(&mut self, visible: Vec<Summary>) {
        if visible != self.visible {
            self.visible = visible;
            self.changed = true;
        }
    }

    fn panel(&self) -> Option<&Panel> {
        self.panel.as_ref().filter(|p| p.return_to.is_none())
    }

    pub fn overlay(&self) -> bool {
        self.line.is_some() || self.full_screen()
    }
    pub fn full_screen(&self) -> bool {
        self.manager.is_some() || self.panel().is_some()
    }
    pub fn status_right(&self) -> Option<&StatusRight> {
        self.status_right.as_deref()
    }
    pub fn needs_list(&self) -> bool {
        self.panel.is_some() || self.registry.needs_threads
    }
    pub fn paste(&mut self, text: &str) {
        if let Some(line) = &mut self.line {
            line.extend(text.chars().filter(|c| !c.is_control()).take(1024));
        }
    }

    pub fn frame(&self, notice: &str, w: usize, h: usize, theme: Theme) -> Option<Frame> {
        if let Some(view) = &self.manager {
            return Some(view.frame(w, h, theme));
        }
        self.panel()
            .map(|panel| panel.frame(&self.visible, notice, w, h, theme))
    }

    pub fn command_frame(&self, frame: &mut Frame, w: usize) {
        let height = frame.0.len();
        if let (Some(input), Some(last)) = (&self.line, frame.0.last_mut()) {
            *last = clip(&format!(":{input}"), w);
            frame.1 = Some((height - 1, last.width().min(w.saturating_sub(1))));
        }
    }
}

impl Dashboard {
    fn navigation(&self) -> bool {
        !self.help
            && (matches!(self.screen, Screen::List)
                || matches!(&self.screen, Screen::Thread(r) if r.command_output.is_none() &&
                matches!(r.pilot_panel,PilotPanel::Closed) && (r.view.draft.is_none()||r.view.reply_parked)))
    }

    fn apply_plugin_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Open(route, id, title)
                if route == self.plug.route()
                    && self.navigation()
                    && self.plug.manager.is_none() =>
            {
                self.plug.panel = Some(Panel {
                    id,
                    title,
                    rows: vec![],
                    selected: 0,
                    return_to: None,
                    pending: true,
                });
                self.plug.changed = true;
                self.notice.clear();
            }
            Reply::Filtered(route, id, rows) if route == self.plug.route() => {
                if let Some(panel) = self.plug.panel.as_mut().filter(|p| p.id == id) {
                    let allowed: HashSet<_> =
                        self.plug.visible.iter().map(Summary::address).collect();
                    panel.update(
                        rows.into_iter()
                            .filter(|addr| allowed.contains(addr))
                            .collect(),
                    );
                }
            }
            Reply::Error(route, error) if route.is_none_or(|r| r == self.plug.route()) => {
                self.notice = error;
                if let Some(panel) = &mut self.plug.panel {
                    panel.pending = false;
                }
            }
            _ => {}
        }
    }

    async fn panel_key(&mut self, key: Key, api: &Api<'_>, config: &Config) -> Result<()> {
        self.notice.clear();
        let panel = self.plug.panel.as_mut().unwrap();
        match key {
            Key::Esc | Key::Char('q') | Key::Backspace => {
                self.plug.panel = None;
                self.plug.revision += 1;
            }
            Key::Up | Key::Char('k') => panel.selected = panel.selected.saturating_sub(1),
            Key::Down | Key::Char('j') => {
                panel.selected = (panel.selected + 1).min(panel.rows.len().saturating_sub(1))
            }
            Key::Enter => {
                let Some(addr) = panel.rows.get(panel.selected).cloned() else {
                    return Ok(());
                };
                self.refresh_list(api, config, self.list_mode).await?;
                let row = self
                    .plug
                    .visible
                    .iter()
                    .find(|s| s.address() == addr)
                    .ok_or_else(|| anyhow::anyhow!("Thread no longer visible"))?;
                ensure!(row.online, "{} is offline", row.execution_host);
                let previous = ReturnTo {
                    thread: match &self.screen {
                        Screen::Thread(r) => Some(r.key.clone()),
                        _ => None,
                    },
                    selected: self.selected.clone(),
                    current: self.current_thread.clone(),
                    scroll: self.scroll,
                };
                self.open(api, addr).await?;
                self.plug.panel.as_mut().unwrap().return_to = Some(previous);
            }
            _ => {}
        }
        Ok(())
    }
}

enum Outcome {
    Review(Plan),
    Report(Vec<String>),
    Reload,
}

struct Work {
    pane: u64,
    request: u64,
    result: mpsc::Receiver<Result<Outcome>>,
}

pub(super) struct Client {
    roots: Result<Roots>,
    runtime: Option<Runtime>,
    clean: bool,
    registry: Rc<Registry>,
    status_right: Option<Rc<StatusRight>>,
    tracker: Tracker,
    work: Vec<Work>,
    request: u64,
    reloading: Option<(u64, u64)>,
    lock_check: Option<mpsc::Receiver<Option<store::Lock>>>,
    next_check: Instant,
    newer: bool,
    pane_count: usize,
}

impl Client {
    pub fn start(clean: bool) -> Self {
        let roots = Roots::discover();
        let runtime = roots
            .as_ref()
            .ok()
            .map(|roots| Runtime::start(roots.clone(), clean));
        Self {
            roots,
            runtime,
            clean,
            registry: Rc::default(),
            status_right: None,
            tracker: Tracker::default(),
            work: vec![],
            request: 0,
            reloading: None,
            lock_check: None,
            next_check: Instant::now(),
            newer: false,
            pane_count: 0,
        }
    }

    pub fn configured(&self) -> bool {
        !self.clean
            && self.roots.as_ref().is_ok_and(|r| {
                r.config.join("init.lua").exists() || r.config.join("plugin").exists()
            })
    }
    pub fn leave_panel(&self, app: &mut Dashboard) {
        self.close(app);
        app.plug.panel = None;
        app.plug.revision += 1;
    }
    fn send(&self, job: Job) -> Result<()> {
        self.runtime
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Plug unavailable · check :Plug health"))?
            .submit(job)
    }

    pub fn close(&self, app: &Dashboard) {
        if let Some(panel) = &app.plug.panel {
            let _ = self.send(Job::Close(panel.id));
        }
    }

    fn manage(
        &mut self,
        app: &mut Dashboard,
        action: Action,
        name: Option<String>,
        confirmed: Option<Plan>,
    ) -> Result<()> {
        let roots = self
            .roots
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .clone();
        ensure!(self.work.len() < 4, "Plug is busy");
        let view = app.plug.manager.as_mut().unwrap();
        if self.clean {
            view.report(vec![
                "Clean mode · user Lua and plugins are disabled".into(),
                roots.config.display().to_string(),
            ]);
            return Ok(());
        }
        let (tx, result) = mpsc::sync_channel(1);
        self.request += 1;
        view.busy(self.request, action);
        let work = Work {
            pane: app.plug.id,
            request: self.request,
            result,
        };
        self.work.push(work);
        tokio::task::spawn_blocking(move || {
            let run = || -> Result<Outcome> {
                if let Some(plan) = confirmed {
                    manager::apply(&roots, plan)?;
                    return Ok(Outcome::Reload);
                }
                if action == Action::Health {
                    return Ok(Outcome::Report(manager::health(&roots)));
                }
                let plan = manager::preview(&roots, action, name.as_deref())?;
                if !plan.needs_confirmation()
                    && matches!(action, Action::Reload | Action::Install | Action::Restore)
                {
                    return Ok(Outcome::Reload);
                }
                Ok(Outcome::Review(plan))
            };
            let _ = tx.send(run());
        });
        Ok(())
    }

    fn finish_work(&mut self, panes: &mut Panes) {
        use mpsc::TryRecvError;
        for i in (0..self.work.len()).rev() {
            let result = match self.work[i].result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Plug worker stopped")),
            };
            let work = self.work.swap_remove(i);
            let app = panes
                .items
                .iter_mut()
                .map(|p| &mut p.app)
                .find(|a| a.plug.id == work.pane);
            let view = app
                .and_then(|app| app.plug.manager.as_mut())
                .filter(|v| v.request == work.request);
            match result {
                Ok(Outcome::Reload) => {
                    if let Err(e) = self.send(Job::Reload) {
                        if let Some(view) = view {
                            view.report(vec![e.to_string()]);
                        }
                    } else {
                        self.reloading = Some((work.pane, work.request));
                    }
                }
                Ok(Outcome::Review(plan)) => {
                    if let Some(view) = view {
                        view.review(plan)
                    }
                }
                Ok(Outcome::Report(lines)) => {
                    if let Some(view) = view {
                        view.report(lines)
                    }
                }
                Err(error) => {
                    if let Some(view) = view {
                        view.report(vec![format!("{error:#}")])
                    }
                }
            }
        }
    }

    fn registration(&mut self, panes: &mut Panes, mut info: Registry) {
        let reload = self.registry.generation > 0 && info.generation != self.registry.generation;
        self.status_right = info.status_right.take().map(Rc::new);
        self.registry = Rc::new(info);
        if reload {
            self.tracker = Tracker::default();
            self.newer = false;
            self.lock_check = None;
            self.next_check = Instant::now();
        }
        for pane in &mut panes.items {
            let app = &mut pane.app;
            app.plug.registry = self.registry.clone();
            if reload {
                app.plug.panel = None;
                app.plug.last_screen = None;
                app.plug.changed = true;
                app.plug.revision += 1;
                if let Some(view) = &mut app.plug.manager
                    && self.reloading == Some((app.plug.id, view.request))
                {
                    if view.stay_open {
                        view.list();
                    } else {
                        app.plug.manager = None;
                    }
                    app.notice = if let Some(error) = self.registry.diagnostics.first() {
                        format!("Reloaded · {error} · :Plug health")
                    } else {
                        "Reloaded".into()
                    };
                }
            }
            if let Some(view) = &mut app.plug.manager {
                view.refresh(self.registry.clone(), &app.settings);
            }
        }
        if reload {
            self.reloading = None;
        }
    }

    pub fn poll(&mut self, panes: &mut Panes) {
        self.finish_work(panes);
        let Some(runtime) = &mut self.runtime else {
            return;
        };
        for reply in runtime.poll() {
            let route = match reply {
                Reply::Registry(info) => {
                    self.registration(panes, info);
                    continue;
                }
                Reply::Status(status) => {
                    self.status_right = Some(Rc::new(status));
                    continue;
                }
                Reply::Error(None, _) => panes.active().plug.route(),
                Reply::Error(Some(route), _)
                | Reply::Open(route, ..)
                | Reply::Filtered(route, ..) => route,
            };
            let app = panes
                .items
                .iter_mut()
                .map(|p| &mut p.app)
                .find(|app| app.plug.route() == route);
            if let Reply::Open(_, id, _) = &reply
                && app
                    .as_ref()
                    .is_none_or(|a| !a.navigation() || a.plug.manager.is_some())
            {
                let _ = self.send(Job::Close(*id));
            } else if let Some(app) = app {
                app.apply_plugin_reply(reply);
            }
        }
        if self.clean || self.registry.generation == 0 {
            return;
        }
        let mut observe = self.pane_count != panes.items.len();
        self.pane_count = panes.items.len();
        if let Some(rx) = &self.lock_check
            && let Ok(lock) = rx.try_recv()
        {
            self.newer = lock.is_some_and(|lock| lock != self.registry.lock);
            self.lock_check = None;
        }
        if self.lock_check.is_none()
            && self.next_check <= Instant::now()
            && let Ok(roots) = &self.roots
        {
            self.next_check = Instant::now() + Duration::from_secs(2);
            let roots = roots.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            self.lock_check = Some(rx);
            tokio::task::spawn_blocking(move || {
                let _ = tx.send(store::read(&roots).ok());
            });
        }
        for pane in &mut panes.items {
            let app = &mut pane.app;
            let state = &mut app.plug;
            state.registry = self.registry.clone();
            state.status_right = self.status_right.clone();
            state.newer = self.newer;
            if let Some(view) = &mut state.manager {
                view.newer = self.newer;
            }
            if !self.registry.needs_threads {
                continue;
            }
            let current = match &app.screen {
                Screen::List => Some(String::new()),
                Screen::Thread(reader) => Some(reader.key.clone()),
                _ => None,
            };
            if state.last_screen != current {
                // A direct reader can acquire its first listener on reload,
                // before the next filtered list snapshot is available.
                let event = match &current {
                    None => None,
                    Some(key) if key.is_empty() => Some(events::Event::DashboardEnter),
                    Some(key) => state
                        .visible
                        .iter()
                        .find(|row| row.address() == *key)
                        .cloned()
                        .map(events::Event::ThreadEnter),
                };
                if current.is_none()
                    || event.is_some_and(|event| {
                        self.send(Job::Events(self.registry.generation, vec![event]))
                            .is_ok()
                    })
                {
                    state.last_screen = current;
                }
            }
            if std::mem::take(&mut state.changed) {
                observe = true;
                if let Some(panel) = state.panel() {
                    let id = panel.id;
                    // Retry next frame on backpressure, keeping only the latest rows.
                    state.changed = self
                        .send(Job::Filter(state.route(), id, state.visible.clone()))
                        .is_err();
                }
            }
        }
        if observe && self.registry.needs_threads {
            let rows = panes
                .items
                .iter()
                .map(|p| p.app.plug.visible.clone())
                .collect::<Vec<_>>();
            let mut next = self.tracker.clone();
            let events = next.observe(&rows);
            if events.is_empty()
                || self
                    .send(Job::Events(self.registry.generation, events))
                    .is_ok()
            {
                self.tracker = next;
            } else {
                panes.active().plug.changed = true;
            }
        }
    }

    pub fn poll_interval(&self, panes: &Panes) -> Duration {
        if self.registry.generation == 0
            || !self.work.is_empty()
            || self.reloading.is_some()
            || self.registry.needs_threads
            || panes.items.iter().any(|p| p.app.plug.overlay())
        {
            Duration::from_millis(32)
        } else {
            REFRESH
        }
    }

    fn invoke(&mut self, app: &mut Dashboard, input: &str) -> Result<()> {
        let invocation = command_line::parse(input)?;
        app.plug.revision += 1;
        app.notice.clear();
        if let Invocation::Command(name) = invocation {
            ensure!(!self.clean, "Clean mode · user Lua disabled");
            return self.send(Job::Invoke(app.plug.route(), name));
        }
        let roots = self.roots.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?;
        app.plug.manager = Some(ManagerView::new(
            roots,
            self.registry.clone(),
            &app.settings,
            self.newer,
            self.clean,
        ));
        if let Invocation::Manage(action, name) = invocation {
            self.manage(app, action, name, None)?;
        } else if let Some(view) = app.plug.manager.as_mut() {
            view.stay_open = true;
        }
        Ok(())
    }

    pub async fn key(
        &mut self,
        app: &mut Dashboard,
        api: &Api<'_>,
        config: &Config,
        key: KeyEvent,
    ) -> Result<bool> {
        if let Some(line) = &mut app.plug.line {
            match key.code {
                Key::Esc => app.plug.line = None,
                Key::Tab => command_line::complete(line, &self.registry),
                Key::Enter => {
                    let input = app.plug.line.take().unwrap();
                    self.invoke(app, &input)?;
                }
                _ if line.len() < 1024 || key.code == Key::Backspace => edit_text(line, key),
                _ => {}
            }
            return Ok(true);
        }
        if let Some(view) = &mut app.plug.manager {
            match view.key(key) {
                Choice::Stay => {}
                Choice::Close => app.plug.manager = None,
                Choice::Preview(action, name) => self.manage(app, action, name, None)?,
                Choice::Confirm(plan) => self.manage(app, plan.action, None, Some(plan))?,
            }
            return Ok(true);
        }
        if !app.navigation() {
            return Ok(false);
        }
        if key.code == Key::Char(':') {
            app.notice.clear();
            app.plug.line = Some(String::new());
            return Ok(true);
        }
        if app.plug.panel().is_some() {
            if matches!(key.code, Key::Esc | Key::Char('q') | Key::Backspace) {
                self.close(app);
            }
            app.panel_key(key.code, api, config).await?;
            return Ok(true);
        }
        if key.code == Key::Backspace
            && let Some(previous) = app.plug.panel.as_mut().and_then(|p| p.return_to.take())
        {
            if let Some(thread) = previous.thread {
                if let Err(error) = app.open(api, thread).await {
                    app.remember_reader();
                    app.screen = Screen::List;
                    app.notice = error.to_string();
                    return Ok(true);
                }
            } else {
                app.remember_reader();
                app.screen = Screen::List;
            }
            app.selected = previous.selected;
            app.current_thread = previous.current;
            app.scroll = previous.scroll;
            app.plug.changed = true;
            app.notice.clear();
            return Ok(true);
        }
        Ok(false)
    }
}

impl Pane {
    pub fn help(&self, settings: &Settings) -> Vec<String> {
        let mut keys = vec![":Plug manage client plugins".into()];
        for (lhs, binding) in &self.registry.keys {
            if terminal::reserved(settings, lhs).is_none() {
                keys.push(format!(
                    "{} {}",
                    settings.sequence(lhs.trim_start_matches("<prefix>")),
                    binding.desc
                ));
            }
        }
        for (command, binding) in &self.registry.commands {
            keys.push(format!(":{command} {}", binding.desc));
        }
        keys
    }
    pub fn modal(&self) -> bool {
        self.line.is_some() || self.manager.is_some()
    }
    pub fn newer(&self) -> bool {
        self.newer
    }
}

impl Client {
    pub fn mapped(
        &self,
        app: &mut Dashboard,
        reader_prefix: &mut ReaderPrefix,
        key: KeyEvent,
    ) -> bool {
        let Key::Char(c) = key.code else { return false };
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            || app.plug.overlay()
        {
            return false;
        }
        let lhs = format!("<prefix>{c}");
        if !self.registry.keys.contains_key(&lhs)
            || terminal::reserved(&app.settings, &lhs).is_some()
        {
            return false;
        }
        if let ReaderPrefix::Browsing(reader) = reader_prefix
            && reader.view.draft.is_some()
            && !reader.view.reply_parked
        {
            return false;
        }
        if !app.navigation() {
            return false;
        }
        if let ReaderPrefix::Browsing(reader) = std::mem::take(reader_prefix) {
            app.screen = Screen::Thread(reader);
        }
        app.plug.revision += 1;
        app.notice.clear();
        if let Err(e) = self.send(Job::Key(app.plug.route(), lhs)) {
            app.notice = e.to_string();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_filter_results_from_closed_panes_and_old_workspaces() {
        let config: Config = serde_json::from_str(
            r#"{"thread":"devbox/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
        )
        .unwrap();
        let make = || Dashboard::new(&config, Settings::default(), None, None, false);
        let mut panes = Panes::new(make());
        let stale = panes.active().plug.route();
        let mut replacement = make();
        let old_scope = replacement.plug.route();
        replacement.plug.reset();
        let route = replacement.plug.route();
        replacement.plug.visible.push(Summary {
            execution_host: "devbox".into(),
            thread_id: "default".into(),
            ..Summary::default()
        });
        replacement.apply_plugin_reply(Reply::Open(route, 7, "Current".into()));
        *panes.active() = replacement;
        for old in [
            stale,
            old_scope,
            Route {
                generation: 0,
                ..route
            },
        ] {
            panes.active().apply_plugin_reply(Reply::Filtered(
                old,
                7,
                vec!["devbox/default".into()],
            ));
            assert!(panes.active().plug.panel().unwrap().pending);
        }
        panes.active().apply_plugin_reply(Reply::Filtered(
            route,
            7,
            vec!["devbox/default".into(), "hidden/private".into()],
        ));
        assert_eq!(
            panes.active().plug.panel().unwrap().rows,
            ["devbox/default"]
        );
    }
}
