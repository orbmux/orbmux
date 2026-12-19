//! Each pane owns its overlay and return path. The whole client shares one Lua worker.
mod buffers;
mod canvas;
pub(super) mod help;
mod manager_view;
mod palette;
mod picker;
pub(super) mod popup;
mod query;
mod statusline;
mod team;
use super::{
    command_line::{self, Invocation},
    *,
};
use crate::model::lifecycle::Status;
use crate::plugins::{
    config::Builtin,
    events::{self, Tracker},
    graph::Source,
    manager::{self, Action, Plan},
    paths::Roots,
    runtime::{Job, PickerRow, Registry, Reply, Route, Runtime, Summary},
    store,
};
use manager_view::{Choice, ManagerView};
use palette::Palette;
use query::Query;
use statusline::Statusline;
use std::{
    collections::HashSet,
    rc::Rc,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};
use team::TeamPreview;

pub(super) fn summary(row: &ThreadSummary, online: bool, workspace: &str) -> Summary {
    Summary {
        workspace_name: workspace.into(),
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
    picker: Option<Picker>,
}

#[derive(Default)]
struct Picker {
    prompt: String,
    query: Query,
    rows: Vec<PickerRow>,
    in_flight: Option<Route>,
}

impl Panel {
    fn new(id: u64, title: String, picker: Option<Picker>) -> Self {
        Self {
            id,
            title,
            picker,
            rows: vec![],
            selected: 0,
            return_to: None,
            pending: true,
        }
    }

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
        if let Some(picker) = &self.picker {
            return picker::frame(self, picker, notice, w, h, theme);
        }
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
    pub(super) id: u64,
    revision: u64,
    invoking: bool,
    registry: Rc<Registry>,
    line: Option<String>,
    help: Option<help::Help>,
    palette: Option<Palette>,
    team: Option<TeamPreview>,
    manager: Option<ManagerView>,
    statusline: Statusline,
    buffer: Option<buffers::Window>,
    browser: Option<buffers::Browser>,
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
        self.invoking = false;
        self.help = None;
        self.palette = None;
        self.team = None;
        self.last_screen = None;
        self.panel = None;
        self.buffer = None;
        self.browser = None;
        self.visible.clear();
        self.statusline.clear();
        self.changed = true;
    }
    pub fn observe(&mut self, visible: Vec<Summary>) {
        self.statusline.observe(&visible);
        if visible != self.visible {
            self.visible = visible;
            self.changed = true;
            if let Some(panel) = &mut self.panel
                && panel.picker.is_some()
                && panel.return_to.is_none()
            {
                self.revision += 1;
                panel.pending = true;
            }
        }
    }

    fn panel(&self) -> Option<&Panel> {
        self.panel.as_ref().filter(|p| p.return_to.is_none())
    }

    pub fn overlay(&self) -> bool {
        self.modal() || self.panel().is_some() || self.buffer_open()
    }
    pub fn buffer_open(&self) -> bool {
        self.buffer.is_some()
    }

    pub fn popup(&self, w: usize, h: usize) -> Option<popup::Popup> {
        if self.buffer.as_ref().is_some_and(|b| b.popup) && !self.dialog() {
            popup::Popup::fit(w, h)
        } else {
            None
        }
    }
    pub fn needs_list(&self) -> bool {
        self.panel.is_some() || !self.registry.graph.nodes.is_empty()
    }
    pub fn needs_workspace_names(&self) -> bool {
        // The first list snapshot can arrive before plugin registration.
        self.registry.generation == 0 || self.needs_list()
    }
    pub fn paste(&mut self, text: &str) -> Result<()> {
        if let Some(line) = &mut self.line {
            line.extend(text.chars().filter(|c| !c.is_control()).take(1024));
        } else if let Some(help) = &mut self.help {
            help.paste(text);
        } else if let Some(palette) = &mut self.palette {
            palette.edit(|query| query.insert(text));
        } else if !self.modal() {
            if let Some(window) = &self.buffer {
                window.paste(text)?;
            } else {
                self.edit_query(|picker| picker.query.insert(text));
            }
        }
        Ok(())
    }

    pub fn defer_input(&self, event: &Event) -> bool {
        if self.invoking {
            return matches!(event, Event::Paste(_) | Event::Key(_));
        }
        matches!(event, Event::Key(key) if query::selection(*key).is_some())
            && self
                .panel()
                .is_some_and(|p| p.picker.is_some() && p.pending)
    }

    fn edit_query(&mut self, edit: impl FnOnce(&mut Picker) -> bool) {
        if let Some(panel) = self.panel.as_mut().filter(|p| p.return_to.is_none())
            && let Some(picker) = &mut panel.picker
            && edit(picker)
        {
            self.revision += 1;
            // An edit selects the new top result. A catalog refresh preserves
            // the selected address, even when a plugin changes the order.
            panel.selected = 0;
            panel.pending = true;
            panel.rows.clear();
        }
    }

    pub fn frame(
        &mut self,
        client: &Client,
        notice: &str,
        hosts: &[HostInfo],
        w: usize,
        h: usize,
        theme: Theme,
    ) -> Option<Frame> {
        if let Some(help) = &mut self.help {
            return Some(help.frame(w, h, theme));
        }
        if let Some(team) = &mut self.team {
            return Some(team.frame(hosts, w, h, theme));
        }
        if let Some(palette) = &self.palette {
            return Some(palette.frame(w, h, theme));
        }
        if let Some(view) = &self.manager {
            return Some(view.frame(w, h, theme));
        }
        if let Some(browser) = &self.browser {
            return Some(browser.frame(&client.buffers, notice, w, h, theme));
        }
        let route = self.route();
        if let Some(window) = &mut self.buffer {
            if let Some(renderer) = &mut window.renderer
                && let Some(id) = window.panel
            {
                let input =
                    crate::plugins::runtime::canvas::Input::new(w, h, self.statusline.counts());
                renderer.request(route, input, |r| client.send(Job::Canvas(r, id, input)));
            }
            return Some(window.frame(notice, w, h, theme));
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

    fn open_panel(&mut self, route: Route, panel: Panel) {
        if route == self.plug.route() && self.navigation() && self.plug.manager.is_none() {
            self.plug.buffer = None;
            self.plug.panel = Some(panel);
            self.plug.changed = true;
            self.notice.clear();
        }
    }

    fn apply_plugin_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Open(route, id, title) => self.open_panel(route, Panel::new(id, title, None)),
            Reply::PickerOpen(route, id, title, prompt, query) => {
                let picker = Picker {
                    prompt,
                    query: Query {
                        cursor: query.len(),
                        text: query,
                    },
                    ..Picker::default()
                };
                self.open_panel(route, Panel::new(id, title, Some(picker)));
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
            Reply::PickerRows(route, id, mut rows) if route == self.plug.route() => {
                if let Some(panel) = self.plug.panel.as_mut().filter(|p| p.id == id)
                    && let Some(picker) = &mut panel.picker
                {
                    let allowed: HashSet<_> =
                        self.plug.visible.iter().map(Summary::address).collect();
                    rows.retain(|row| allowed.contains(&row.address));
                    let addresses = rows.iter().map(|row| row.address.clone()).collect();
                    picker.rows = rows;
                    panel.update(addresses);
                }
            }
            Reply::Error(route, error) if route.is_none_or(|r| r == self.plug.route()) => {
                self.notice = error;
                if route.is_some()
                    && let Some(panel) = &mut self.plug.panel
                {
                    panel.pending = false;
                    if let Some(picker) = &mut panel.picker {
                        picker.rows.clear();
                        panel.rows.clear();
                        panel.selected = 0;
                    }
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
    Health(Vec<String>),
    Reload,
}

struct Work {
    pane: u64,
    request: u64,
    result: mpsc::Receiver<Result<Outcome>>,
}

pub(super) struct Client {
    buffers: buffers::Store,
    roots: Result<Roots>,
    runtime: Option<Runtime>,
    clean: bool,
    registry: Rc<Registry>,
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
            buffers: buffers::Store::default(),
            roots,
            runtime,
            clean,
            registry: Rc::default(),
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
        app.plug.buffer = None;
        app.plug.revision += 1;
    }
    fn send(&self, job: Job) -> Result<()> {
        self.runtime
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Plug unavailable · check :Plug health"))?
            .submit(job)
    }

    pub fn close(&self, app: &Dashboard) {
        if let Some(id) = app.plug.buffer.as_ref().and_then(|b| b.panel) {
            let _ = self.send(Job::Close(id));
        }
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
                    return Ok(Outcome::Health(manager::health(&roots)));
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
                Ok(Outcome::Health(lines)) => {
                    if let Some(view) = view {
                        let mut report = self
                            .runtime
                            .as_ref()
                            .map(Runtime::callback_errors)
                            .unwrap_or_default();
                        report.extend(lines);
                        view.report(report)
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

    fn registration(&mut self, panes: &mut Panes, info: Registry) {
        let reload = self.registry.generation > 0 && info.generation != self.registry.generation;
        self.registry = Rc::new(info);
        if reload {
            self.tracker = Tracker::default();
            self.newer = false;
            self.lock_check = None;
            self.next_check = Instant::now();
        }
        for pane in &mut panes.items {
            let app = &mut pane.app;
            if reload || app.plug.registry.statusline != self.registry.statusline {
                app.plug.statusline.reload();
                if matches!(app.screen, Screen::Thread(_)) && !app.plug.needs_list() && reload {
                    app.plug.statusline.clear();
                }
            }
            app.plug.registry = self.registry.clone();
            if let Some(palette) = &mut app.plug.palette {
                palette.refresh(
                    &self.registry,
                    app.native_reader.is_none().then_some(&app.settings),
                );
            }
            if reload {
                app.plug.invoking = false;
                app.plug.panel = None;
                if let Some(window) = &mut app.plug.buffer {
                    window.detach();
                }
                app.plug.team = None;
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

    fn take_navigation(panes: &mut Panes, route: Route) -> Option<&mut Dashboard> {
        let app = panes
            .items
            .iter_mut()
            .map(|p| &mut p.app)
            .find(|app| app.plug.route() == route)?;
        let pending = std::mem::take(&mut app.plug.invoking);
        (pending && app.navigation() && !app.plug.modal()).then_some(app)
    }

    pub async fn poll(&mut self, panes: &mut Panes, api: &Api<'_>, config: &Config, area: Rect) {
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
                Reply::Canvas(route, id, result) => {
                    if let Some(pane) = panes.items.iter_mut().find(|p| p.app.plug.id == route.pane)
                        && let Some(window) = &mut pane.app.plug.buffer
                        && window.panel == Some(id)
                        && let Some(renderer) = &mut window.renderer
                    {
                        renderer.finish(route, result);
                    }
                    continue;
                }
                Reply::Statusline(route, result) => {
                    if let Some(pane) = panes.items.iter_mut().find(|p| p.app.plug.id == route.pane)
                    {
                        pane.app.plug.statusline.finish(route, result);
                    }
                    continue;
                }
                Reply::Navigate(route, action) => {
                    if let Some(app) = Self::take_navigation(panes, route)
                        && self.reloading.is_none()
                        && let Err(error) = self.navigate(app, api, config, action).await
                    {
                        app.notice = format!("{error:#}");
                    }
                    continue;
                }
                Reply::BufferOpen(route, id, spec) => {
                    if Self::take_navigation(panes, route).is_some()
                        && self.reloading.is_none()
                        && panes.active().plug.id == route.pane
                    {
                        self.open_buffer(panes, api, config, area, id, *spec).await;
                    } else {
                        let _ = self.send(Job::Close(id));
                    }
                    continue;
                }
                Reply::BufferEdit(route, id, revision, line) => {
                    if let Some(app) = Self::take_navigation(panes, route)
                        && self.reloading.is_none()
                        && let Some(window) = &app.plug.buffer
                        && window.panel == Some(id)
                        && let Some(line) = line
                        && let Err(error) = window.apply(revision, &line)
                    {
                        app.notice = error.to_string();
                    }
                    continue;
                }
                Reply::Error(None, _) => panes.active().plug.route(),
                Reply::Error(Some(route), _)
                | Reply::Handled(route)
                | Reply::PickerOpen(route, ..)
                | Reply::PickerRows(route, ..)
                | Reply::Open(route, ..)
                | Reply::Filtered(route, ..) => route,
            };
            let mut app = panes
                .items
                .iter_mut()
                .map(|p| &mut p.app)
                .find(|app| app.plug.id == route.pane);
            if let Some(app) = &mut app
                && let Some(picker) = app.plug.panel.as_mut().and_then(|p| p.picker.as_mut())
                && picker.in_flight == Some(route)
                && matches!(reply, Reply::PickerRows(..) | Reply::Error(Some(_), _))
            {
                picker.in_flight = None;
            }
            let mut app = app.filter(|a| a.plug.route() == route);
            if let Some(app) = &mut app
                && matches!(
                    reply,
                    Reply::Handled(_)
                        | Reply::Open(..)
                        | Reply::PickerOpen(..)
                        | Reply::Error(Some(_), _)
                )
            {
                app.plug.invoking = false;
            }
            if let Reply::Open(_, id, _) | Reply::PickerOpen(_, id, ..) = &reply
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
            state.newer = self.newer;
            if let Some(view) = &mut state.manager {
                view.newer = self.newer;
            }
            if self.registry.graph.nodes.is_empty() {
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
            let changed = std::mem::take(&mut state.changed);
            observe |= changed;
            let route = state.route();
            if let Some(panel) = state.panel.as_mut().filter(|p| p.return_to.is_none()) {
                if let Some(picker) = &mut panel.picker {
                    // Coalesce edits while a query is in flight. Only the
                    // latest reply clears pending, so stale replies and a
                    // full worker queue both retry without a catalog change.
                    if panel.pending
                        && picker.in_flight.is_none()
                        && self
                            .send(Job::Pick(
                                route,
                                panel.id,
                                state.visible.clone(),
                                picker.query.text.clone(),
                            ))
                            .is_ok()
                    {
                        picker.in_flight = Some(route);
                    }
                } else if changed {
                    state.changed = self
                        .send(Job::Filter(route, panel.id, state.visible.clone()))
                        .is_err();
                }
            }
        }
        if observe {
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
        if panes.items.iter().any(|p| {
            let state = &p.app.plug;
            state.invoking
                || state
                    .panel()
                    .is_some_and(|p| p.picker.is_some() && p.pending)
        }) {
            Duration::from_millis(6)
        } else if self.registry.generation == 0
            || !self.work.is_empty()
            || self.reloading.is_some()
            || !self.registry.graph.nodes.is_empty()
            || panes.items.iter().any(|p| p.app.plug.overlay())
        {
            Duration::from_millis(32)
        } else {
            REFRESH
        }
    }

    pub async fn navigate(
        &self,
        app: &mut Dashboard,
        api: &Api<'_>,
        config: &Config,
        action: Navigation,
    ) -> Result<()> {
        app.notice.clear();
        match action {
            Navigation::Compose => app.new_thread(api, config).await?,
            Navigation::PreviewTeam(team) => {
                let Some((session, name)) = app.current_session() else {
                    anyhow::bail!("Select a session to preview a team")
                };
                app.plug.team = Some(TeamPreview::new(team, config.host(), &session, name));
                return Ok(());
            }
            Navigation::NextThread(status) if !app.next_thread(api, config, status).await? => {
                let other = if matches!(app.screen, Screen::Thread(_)) {
                    "other "
                } else {
                    ""
                };
                app.notice = match status {
                    Status::WaitingForYou => format!("No {other}threads waiting for you"),
                    _ => format!("No {other}matches · {}", status.label()),
                };
                return Ok(());
            }
            Navigation::NextThread(_) => {}
        }
        self.leave_panel(app);
        Ok(())
    }

    async fn invoke(
        &mut self,
        app: &mut Dashboard,
        api: &Api<'_>,
        config: &Config,
        input: &str,
    ) -> Result<()> {
        let invocation = command_line::parse(input)?;
        app.notice.clear();
        let operation = match invocation {
            Invocation::Buffers => {
                app.plug.browser = Some(buffers::Browser::default());
                return Ok(());
            }
            Invocation::Help(query) => {
                app.plug.help = Some(help::Help::new(query));
                return Ok(());
            }
            Invocation::Commands => {
                // Browsing commands leaves the underlying panel's pending replies valid.
                let mut palette = Palette::default();
                palette.refresh(
                    &self.registry,
                    app.native_reader.is_none().then_some(&app.settings),
                );
                app.plug.palette = Some(palette);
                return Ok(());
            }
            Invocation::Navigate(action) => return self.navigate(app, api, config, action).await,
            Invocation::Command(name) => {
                ensure!(!self.clean, "Clean mode · user Lua disabled");
                app.plug.revision += 1;
                self.send(Job::Invoke(app.plug.route(), name))?;
                app.plug.invoking = true;
                return Ok(());
            }
            Invocation::Plug => None,
            Invocation::Manage(action, name) => Some((action, name)),
        };
        app.plug.revision += 1;
        let roots = self.roots.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?;
        app.plug.manager = Some(ManagerView::new(
            roots,
            self.registry.clone(),
            &app.settings,
            self.newer,
            self.clean,
        ));
        if let Some((action, name)) = operation {
            self.manage(app, action, name, None)?;
        } else if let Some(view) = app.plug.manager.as_mut() {
            view.stay_open = true;
        }
        Ok(())
    }

    pub async fn key(
        &mut self,
        panes: &mut Panes,
        api: &Api<'_>,
        config: &Config,
        key: KeyEvent,
    ) -> Result<bool> {
        let app = panes.active();
        if let Some(line) = &mut app.plug.line {
            match key.code {
                Key::Esc => app.plug.line = None,
                Key::Tab => command_line::complete(line, &self.registry),
                Key::Enter => {
                    let input = app.plug.line.take().unwrap();
                    self.invoke(app, api, config, &input).await?;
                }
                _ if line.len() < 1024 || key.code == Key::Backspace => edit_text(line, key),
                _ => {}
            }
            return Ok(true);
        }
        if let Some(help) = &mut app.plug.help {
            if help.key(key) {
                app.plug.help = None;
            }
            return Ok(true);
        }
        if let Some(palette) = &mut app.plug.palette {
            if query::cancel(key) {
                app.plug.palette = None;
            } else if let Some(command) = palette.key(key) {
                app.plug.palette = None;
                self.invoke(app, api, config, &command).await?;
            }
            return Ok(true);
        }
        if let Some(team) = &mut app.plug.team {
            if query::cancel(key) || key.code == Key::Char('q') {
                app.plug.team = None;
            } else {
                team.key(key.code);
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
        if app.plug.panel().is_some_and(|p| p.picker.is_some()) {
            if query::cancel(key) {
                self.leave_panel(app);
                app.notice.clear();
            } else if let Some(key) = query::selection(key) {
                app.panel_key(key, api, config).await?;
            } else {
                app.notice.clear();
                app.plug.edit_query(|picker| picker.query.edit(key));
            }
            return Ok(true);
        }
        if app.plug.browser.is_some() {
            self.browse_buffers(app, key.code);
            return Ok(true);
        }
        if app.plug.buffer_open() {
            self.buffer_key(panes, key)?;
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
            if let Some(panel) = &mut app.plug.panel
                && panel.picker.is_some()
            {
                panel.pending = true;
            }
            app.plug.changed = true;
            app.notice.clear();
            return Ok(true);
        }
        Ok(false)
    }
}

impl Pane {
    pub fn help(&self, settings: Option<&Settings>) -> Vec<String> {
        let mut keys: Vec<_> = command_line::commands(&self.registry)
            .map(|cmd| format!(":{} {}", cmd.name, cmd.desc))
            .collect();
        for (key, binding) in command_line::shortcuts(&self.registry, settings) {
            let desc = if binding.desc.is_empty()
                && let Some(target) = &binding.target
            {
                format!(":{target}")
            } else {
                binding.desc.clone()
            };
            keys.push(format!("{key} {desc}"));
        }
        keys
    }
    pub fn modal(&self) -> bool {
        self.line.is_some() || self.dialog()
    }

    fn dialog(&self) -> bool {
        self.browser.is_some()
            || self.help.is_some()
            || self.manager.is_some()
            || self.palette.is_some()
            || self.team.is_some()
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
        } else {
            app.plug.invoking = true;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_defers_selection_until_the_latest_query_and_snapshot_arrive() {
        let config: Config = serde_json::from_str(
            r#"{"thread":"devbox/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
        )
        .unwrap();
        let mut app = Dashboard::new(&config, Settings::default(), None, None, false);
        let summary = |id: &str| Summary {
            execution_host: "devbox".into(),
            thread_id: id.into(),
            ..Summary::default()
        };
        let row = |id: &str| PickerRow {
            address: summary(id).address(),
            label: id.into(),
            highlights: vec![],
            preview: vec![],
        };
        app.plug.observe(vec![summary("old"), summary("current")]);
        let initial = app.plug.route();
        app.apply_plugin_reply(Reply::PickerOpen(
            initial,
            7,
            "Pick".into(),
            "> ".into(),
            "".into(),
        ));
        app.plug.paste("current").unwrap();
        let edited = app.plug.route();
        app.plug.observe(vec![summary("current")]);
        let latest = app.plug.route();
        let enter = Event::Key(KeyEvent::new(Key::Enter, KeyModifiers::NONE));
        for stale in [initial, edited] {
            app.apply_plugin_reply(Reply::PickerRows(stale, 7, vec![row("old")]));
            assert!(app.plug.defer_input(&enter));
            assert!(!app.plug.defer_input(&Event::Paste("more".into())));
        }
        app.apply_plugin_reply(Reply::PickerRows(
            latest,
            7,
            vec![row("old"), row("current")],
        ));
        assert!(!app.plug.defer_input(&enter));
        let panel = app.plug.panel().unwrap();
        assert_eq!(panel.rows, ["devbox/current"]);
        assert_eq!(panel.picker.as_ref().unwrap().rows[0].label, "current");
    }

    #[test]
    fn navigation_requires_a_live_invocation_in_the_original_pane_and_scope() {
        let config: Config = serde_json::from_str(
            r#"{"thread":"devbox/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
        )
        .unwrap();
        let make = || Dashboard::new(&config, Settings::default(), None, None, false);
        let mut panes = Panes::new(make());
        let closed = panes.active().plug.route();
        *panes.active() = make();
        let old_workspace = panes.active().plug.route();
        panes.active().plug.reset();
        let before_reload = panes.active().plug.route();
        panes.active().plug.registry = Rc::new(Registry {
            generation: 2,
            ..Registry::default()
        });
        let current = panes.active().plug.route();
        panes.active().plug.invoking = true;
        for stale in [
            Route {
                pane: closed.pane,
                ..current
            },
            Route {
                revision: old_workspace.revision,
                ..current
            },
            before_reload,
        ] {
            assert!(Client::take_navigation(&mut panes, stale).is_none());
            assert!(panes.active().plug.invoking);
        }
        assert!(Client::take_navigation(&mut panes, current).is_some());
        assert!(Client::take_navigation(&mut panes, current).is_none());
        panes.active().plug.invoking = true;
        panes.active().help = true;
        assert!(Client::take_navigation(&mut panes, current).is_none());
        assert!(!panes.active().plug.invoking);
    }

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
