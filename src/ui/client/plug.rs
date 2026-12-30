//! Each pane owns its overlay and return path. The whole client shares one Lua worker.
mod attachment;
mod buffers;
mod canvas;
mod composer;
mod connections;
mod console;
mod dashboard;
mod diagnostics;
mod grants;
use dashboard::Root;
mod conversation;
pub(super) mod help;
mod manager_view;
mod palette;
mod picker;
pub(crate) mod playground;
pub(super) mod popup;
mod previews;
mod query;
mod reader;
mod regions;
mod reload;
mod statusline;
mod storage;
mod team;
use super::{
    command_line::{self, Invocation},
    *,
};
use crate::catalog::{public_request_kind, public_status, public_thread_name};
use crate::model::lifecycle::Status;
use crate::plugins::{
    config::{Builtin, TabAction, WindowAction},
    events::{self, Tracker},
    graph::Source,
    manager::{self, Action, Plan},
    paths::Roots,
    runtime::{
        DashboardInput, Job, PickerKind, PickerRow, Registry, Reply, Route, Runtime, Summary,
        dashboard as data,
    },
    store,
};
use manager_view::{Choice, ManagerView};
use palette::Palette;
use query::Query;
use statusline::Statusline;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};
use team::TeamPreview;

pub(super) fn summary(
    row: &ThreadSummary,
    online: bool,
    workspace: &str,
    public_name: Option<&String>,
) -> Summary {
    Summary {
        workspace_name: workspace.into(),
        last_user_message: None,
        last_agent_message: None,
        execution_host: row.execution_host.clone(),
        thread_id: row.thread_id.clone(),
        session_host: row.session_host.clone(),
        session_id: row.session_id.clone(),
        thread_name: public_thread_name(row, public_name),
        session_name: row.session_name.clone(),
        status: public_status(row.status).into(),
        pending_request: public_request_kind(row).map(String::from),
        provider: row.provider.clone(),
        online,
    }
}

struct ReturnTo {
    thread: Option<String>,
    position: Option<(String, usize)>,
    current: String,
}

struct Panel {
    id: u64,
    owner: String,
    title: String,
    rows: Vec<String>,
    selected: usize,
    awaiting_selection: bool,
    // Preserve the reader behind the overlay and the panel behind its selection.
    return_to: Option<ReturnTo>,
    pending: bool,
    picker: Option<Picker>,
}

#[derive(Default)]
struct Picker {
    kind: PickerKind,
    prompt: String,
    query: Query,
    rows: Vec<PickerRow>,
    in_flight: Option<Route>,
}

impl Panel {
    fn ignore_activation(&self, key: KeyEvent) -> bool {
        key.code == Key::Enter
            && self.kind() != PickerKind::Thread
            && (!key.modifiers.is_empty() || key.kind != KeyEventKind::Press)
    }

    fn kind(&self) -> PickerKind {
        self.picker.as_ref().map(|p| p.kind).unwrap_or_default()
    }

    fn new(id: u64, owner: String, title: String, picker: Option<Picker>) -> Self {
        Self {
            id,
            owner,
            title,
            picker,
            rows: vec![],
            selected: 0,
            awaiting_selection: false,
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

    fn reset_query_results(&mut self) {
        self.selected = 0;
        self.awaiting_selection = false;
        self.pending = true;
        self.rows.clear();
        if let Some(picker) = &mut self.picker {
            picker.rows.clear();
        }
    }

    fn update_picker(&mut self, rows: Vec<PickerRow>) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        // Query edits select the top result. On a live refresh, never
        // silently transfer Enter to a neighbor at the same rank.
        if let Some(previous) = self.rows.get(self.selected)
            && !rows.iter().any(|row| &row.address == previous)
        {
            self.awaiting_selection = true;
        }
        let addresses = rows.iter().map(|row| row.address.clone()).collect();
        picker.rows = rows;
        self.update(addresses);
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
    pub(in crate::ui::client) pinned: bool,
    connection_selection: Option<(u64, String, String, String)>,
    revision: u64,
    invoking: Option<String>,
    public_revision: u64,
    registry: Rc<Registry>,
    line: Option<query::CommandLine>,
    console: Option<console::View>,
    help: Option<help::Help>,
    diagnostics: Option<diagnostics::Overlay>,
    palette: Option<Palette>,
    team: Option<TeamPreview>,
    consent: Option<previews::Consent>,
    private: grants::State,
    storage: Option<storage::View>,
    conversation: conversation::State,
    composer: composer::Mount,
    previews: Option<previews::Snapshot>,
    manager: Option<ManagerView>,
    statusline: Statusline,
    buffer: Option<buffers::Window>,
    root: Root,
    pub(super) panel_size: (usize, usize),
    // The factory reply chooses between private row slots and a custom
    // canvas. Keep the first snapshot local until that decision arrives.
    pub(super) staged: Option<refresh::List>,
    // A valid same-provider reload keeps its live selection until we know
    // whether the new declaration still uses these slots.
    retained_rows: Option<PanelRows>,
    catalog: Option<std::sync::Arc<data::Snapshot>>,
    // Private titles never travel on a worker channel.
    titles: std::collections::BTreeMap<String, String>,
    // Identifies the factory to remount. A manual split inherits the
    // factory but gets its own pane ID and no configured focus name.
    pub(super) layout_name: Option<String>,
    layout_window: Option<String>,
    rebind: Option<Box<buffers::Window>>,
    browser: Option<buffers::Browser>,
    panel: Option<Panel>,
    visible: Vec<Summary>,
    last_screen: Option<String>,
    changed: bool,
    newer: bool,
}

impl Pane {
    fn resolve_titles(&self, layout: &mut crate::plugins::runtime::regions::Layout) {
        for slot in layout.titles.drain(..) {
            if let Some(title) = self.titles.get(&slot.address) {
                layout
                    .drawings
                    .push(crate::plugins::runtime::canvas::Drawing {
                        row: slot.row,
                        column: slot.column,
                        highlight: slot.highlight,
                        text: clip(title, slot.width),
                    });
            }
        }
    }

    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            // Even an initially empty pane changes the active tab's union.
            changed: true,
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
        self.clear_grants();
        self.conversation = Default::default();
        self.composer = Default::default();
        self.reset_dashboard();
        self.connection_selection = None;
        self.revision += 1;
        self.invoking = None;
        self.help = None;
        self.console = None;
        self.diagnostics = None;
        self.palette = None;
        self.team = None;
        self.consent = None;
        self.previews = None;
        self.last_screen = None;
        self.panel = None;
        self.buffer = None;
        self.browser = None;
        self.visible.clear();
        self.catalog = None;
        self.titles.clear();
        self.statusline.clear();
        self.changed = true;
    }
    pub fn observe(&mut self, visible: Vec<Summary>) {
        self.statusline.observe(&visible);
        if visible != self.visible {
            self.public_revision += 1;
            if let Some(previews) = &mut self.previews {
                previews.reconcile(&visible);
            }
            if let Some(regions) = self.buffer.as_mut().and_then(|b| b.regions.as_mut()) {
                regions.changed(&visible);
            }
            if let Root::Covered(window) = &mut self.root
                && let Some(regions) = &mut window.regions
            {
                regions.changed(&visible);
            }
            self.visible = visible;
            self.changed = true;
            if let Some(panel) = &mut self.panel
                && let Some(picker) = &mut panel.picker
            {
                if self.previews.is_some() {
                    // A previous label can contain a now-offline thread's text.
                    // Keep the address list for restoring selection only.
                    picker.rows.clear();
                }
                if panel.return_to.is_none() {
                    self.revision += 1;
                    panel.pending = true;
                }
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
        self.buffer.as_ref().is_some_and(|b| b.reader.is_none())
    }

    pub fn live_regions(&self) -> bool {
        self.buffer_open()
            && self
                .buffer
                .as_ref()
                .and_then(|b| b.regions.as_ref())
                .is_some_and(|r| r.live)
    }

    pub fn cancel_movement(&mut self) {
        if let Some(regions) = self.buffer.as_mut().and_then(|b| b.regions.as_mut()) {
            regions.cancel_movement();
        }
    }

    // Hidden panes never consume a reply. Clear their outstanding requests
    // and keep the mounted instances, cursors, filters and return paths.
    pub fn suspend(&mut self) {
        // check_scopes revokes suspended views and asks the worker to
        // unload their private Lua states before polling any replies.
        self.revision += 1;
        self.invoking = None;
        self.changed = true;
        self.statusline.reload();
        if let Some(previews) = &mut self.previews {
            previews.cancel();
        }
        if matches!(self.root, Root::Loading(_)) {
            self.root = Root::Idle;
        }
        if let Some(panel) = &mut self.panel {
            panel.pending = true;
            if let Some(picker) = &mut panel.picker {
                picker.in_flight = None;
                picker.rows.clear();
            }
        }
        let covered = match &mut self.root {
            Root::Covered(window) => Some(window.as_mut()),
            _ => None,
        };
        for window in self.buffer.iter_mut().chain(covered) {
            if let Some(regions) = &mut window.regions {
                regions.suspend();
            }
            if let Some(renderer) = &mut window.renderer {
                renderer.suspend();
            }
        }
    }

    pub fn reconcile_panel(&mut self) {
        if let Some(panel) = &mut self.panel
            && panel.kind() == PickerKind::Thread
            && let Some(address) = panel.rows.get(panel.selected)
            && !self.visible.iter().any(|row| row.address() == *address)
        {
            panel.awaiting_selection = true;
        }
    }

    pub fn popup(&self, w: usize, h: usize) -> Option<popup::Popup> {
        if self
            .buffer
            .as_ref()
            .is_some_and(|b| b.popup && b.reader.is_none())
            && !self.dialog()
        {
            popup::Popup::fit(w, h)
        } else {
            None
        }
    }
    pub fn composer_counts(&self) -> bool {
        self.registry.styles.composer.needs_counts()
    }

    pub fn needs_list(&self) -> bool {
        self.panel.is_some()
            || !self.registry.graph.nodes.is_empty()
            || self.registry.styles.reader.needs_counts()
            || self.composer_counts()
    }
    pub fn needs_workspace_names(&self) -> bool {
        // The first list snapshot can arrive before plugin registration.
        self.registry.generation == 0 || self.needs_list()
    }
    pub fn paste(&mut self, text: &str) -> Result<()> {
        if let Some(line) = &mut self.line {
            line.paste(text);
        } else if let Some(view) = &mut self.console {
            view.paste(text);
        } else if let Some(help) = &mut self.help {
            help.paste(text);
        } else if let Some(palette) = &mut self.palette {
            palette.edit(|query| query.insert(text));
        } else if !self.modal() || self.filtering() {
            if let Some(window) = self.buffer.as_mut().filter(|b| b.reader.is_none()) {
                window.paste(text)?;
            } else {
                self.edit_query(|picker| picker.query.insert(text));
            }
        }
        Ok(())
    }

    pub fn defer_input(&self, event: &Event) -> bool {
        if self.invoking.is_some()
            || matches!(self.root, Root::Loading(_))
            || self.console.as_ref().is_some_and(console::View::opening)
        {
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
            panel.reset_query_results();
        }
    }

    pub fn frame(
        &mut self,
        client: &Client,
        notice: &str,
        hosts: &[HostInfo],
        (w, h): (usize, usize),
        theme: Theme,
        home_hint: &str,
    ) -> Option<Frame> {
        if let Some(view) = &mut self.storage {
            return Some(view.frame(w, h, theme));
        }
        if let Some(dialog) = &mut self.conversation.dialog {
            return Some(dialog.frame(w, h, theme));
        }
        if let Some(dialog) = &mut self.private.review {
            return Some(dialog.frame(w, h, theme));
        }
        if let Some(dialog) = &mut self.consent {
            return Some(dialog.frame(w, h, theme));
        }
        if let Some(view) = &mut self.console {
            return Some(view.with_command_line(w, h, theme, &mut self.line));
        }
        if let Some(help) = &mut self.help {
            return Some(help.frame(w, h, theme));
        }
        if let Some(view) = &mut self.diagnostics {
            return Some(view.frame(w, h, theme));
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
        if self.buffer_open() {
            let exit_hint = if self.at_dashboard() {
                home_hint
            } else {
                "q close"
            };
            return self.window_frame(client, notice, (w, h), theme, exit_hint, false);
        }
        self.panel()
            .map(|panel| panel.frame(&self.visible, notice, w, h, theme))
    }

    pub fn window_frame(
        &mut self,
        client: &Client,
        notice: &str,
        (w, h): (usize, usize),
        theme: Theme,
        exit_hint: &str,
        background: bool,
    ) -> Option<Frame> {
        let route = self.route();
        let catalog = (background || self.at_dashboard())
            .then(|| self.catalog.clone())
            .flatten();
        let styles = self.styles();
        let fallback = Default::default();
        let style = if background || self.at_dashboard() {
            self.home_style(&styles).unwrap_or(&fallback)
        } else {
            &fallback
        };
        let status = if h >= 7 && !background && self.at_dashboard() {
            self.statusline(client, w, style, false)
        } else {
            None
        };
        let h = h - usize::from(status.is_some());
        let palette = canvas::Palette::new(style.theme(theme), style);
        let window = match &mut self.root {
            Root::Covered(window) if background => &mut **window,
            _ if background => return None,
            _ => self.buffer.as_mut()?,
        };
        if let Some(id) = window.panel {
            window.size = (w, h - usize::from(h > 1));
            if let Some(regions) = &mut window.regions {
                let rows = previews::rows(&self.previews, id, &self.visible);
                regions.request(route, w, h, rows, |r, mut input| {
                    input.dashboard = catalog;
                    client.send(Job::Regions(r, id, input))
                });
            }
            if let Some(renderer) = &mut window.renderer {
                let input =
                    crate::plugins::runtime::canvas::Input::new(w, h, self.statusline.counts());
                renderer.request(route, input, |r| client.send(Job::Canvas(r, id, input)));
            }
        }
        let mut frame = window.frame(notice, w, h, palette, exit_hint);
        if let Some(text) = status {
            frame.0.resize(h, String::new());
            frame.0.push(layout::paint(
                &layout::padded(&text, w),
                style
                    .status_style(theme)
                    .unwrap_or_else(|| theme.on_surface(theme.active_label).bold()),
            ));
        }
        // A Lua error can include the window, source and line number before
        // the actionable message. Keep that message visible in a split.
        if self.registry.dashboard_reload_error.as_deref() == Some(notice)
            && notice.width() + 10 > w
        {
            let lines = layout::wrap(notice, w);
            let count = lines.len().min(h.saturating_sub(1)).min(4);
            frame.0.resize(h, String::new());
            for (out, text) in frame.0[h - count..]
                .iter_mut()
                .zip(&lines[lines.len() - count..])
            {
                *out = layout::highlight(text, w);
            }
            frame.1 = frame.1.filter(|(row, _)| *row < h - count);
        }
        Some(frame)
    }

    pub fn command_frame(&self, frame: &mut Frame, w: usize, theme: Theme) {
        let height = frame.0.len();
        if let (Some(input), Some(last)) = (&self.line, frame.0.last_mut()) {
            let (line, column) = input.frame(w, theme);
            *last = line;
            frame.1 = Some((height - 1, column));
        }
    }
}

impl ClientWindow {
    fn navigation(&self) -> bool {
        !self.help
            && (matches!(self.screen, Screen::Home)
                || matches!(&self.screen, Screen::Thread(r) if r.command_output.is_none() &&
                matches!(r.pilot_panel,PilotPanel::Closed) && (r.unavailable || r.view.draft.is_none() || r.view.reply_parked)))
    }

    fn open_panel(&mut self, route: Route, panel: Panel) {
        if route == self.plug.route() && self.navigation() && self.plug.manager.is_none() {
            self.plug.cover_dashboard();
            self.plug.buffer = None;
            self.plug.panel = Some(panel);
            self.plug.changed = true;
            self.notice.clear();
        }
    }

    fn apply_plugin_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Open(route, id, title, owner) => {
                self.open_panel(route, Panel::new(id, owner, title, None))
            }
            Reply::PickerOpen(route, id, title, prompt, query, owner, kind) => {
                let picker = Picker {
                    kind,
                    prompt,
                    query: Query {
                        cursor: query.len(),
                        text: query,
                    },
                    ..Picker::default()
                };
                self.open_panel(route, Panel::new(id, owner, title, Some(picker)));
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
                if let Some(panel) = self.plug.panel.as_mut().filter(|p| p.id == id) {
                    if panel.kind() == PickerKind::Thread {
                        let allowed: HashSet<_> =
                            self.plug.visible.iter().map(Summary::address).collect();
                        rows.retain(|row| allowed.contains(&row.address));
                    }
                    panel.update_picker(rows);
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
            Key::Up | Key::Down | Key::Char('j' | 'k') if panel.awaiting_selection => {
                panel.awaiting_selection = panel.rows.is_empty();
                panel.selected = 0;
            }
            Key::Up | Key::Char('k') => panel.selected = panel.selected.saturating_sub(1),
            Key::Down | Key::Char('j') => {
                panel.selected = (panel.selected + 1).min(panel.rows.len().saturating_sub(1))
            }
            Key::Enter if panel.awaiting_selection => {
                self.notice = match panel.kind() {
                    PickerKind::Thread => "Thread no longer visible · select a row",
                    _ => "Result no longer visible · select a row",
                }
                .into();
            }
            Key::Enter if !panel.pending => {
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
                    position: self.list_position(),
                    current: self.current_thread.clone(),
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
    Review(Box<Plan>),
    Health(Vec<String>),
    Explanation(Vec<String>),
    Reload,
}

struct Work {
    pane: u64,
    request: u64,
    result: mpsc::Receiver<Result<Outcome>>,
}

impl Work {
    fn view<'a>(&self, tabs: &'a mut Tabs) -> Option<&'a mut ManagerView> {
        tabs.all()
            .flat_map(|panes| &mut panes.items)
            .map(|p| &mut p.app)
            .find(|a| a.plug.id == self.pane)
            .and_then(|app| app.plug.manager.as_mut())
            .filter(|v| v.request == self.request)
    }
}

pub(super) struct Client {
    console: console::Session,
    connections: connections::Tracker,
    buffers: buffers::Store,
    roots: Result<Roots>,
    runtime: Option<Runtime>,
    clean: bool,
    registry: Rc<Registry>,
    tracker: Tracker,
    work: Vec<Work>,
    request: u64,
    reloading: Option<(u64, u64)>,
    local_reload: Option<reload::Pending>,
    next_watch: Option<Instant>,
    lock_check: Option<mpsc::Receiver<Option<store::Lock>>>,
    next_check: Instant,
    newer: bool,
    pane_count: usize,
}

impl Client {
    pub async fn start(clean: bool, direct: bool) -> Result<Self> {
        let roots = Roots::discover();
        let runtime = roots.as_ref().ok().map(|roots| {
            if direct {
                Runtime::start_reader(roots.clone(), clean)
            } else {
                Runtime::start(roots.clone(), clean)
            }
        });
        // Resolve even an unconfigured home before the first snapshot. A
        // direct reader and --clean never wait for dashboard factories.
        let (runtime, registry) = match runtime {
            Some(runtime) if !clean => {
                let (runtime, initial) = tokio::task::spawn_blocking(move || {
                    let initial = runtime.initial();
                    (runtime, initial)
                })
                .await?;
                (Some(runtime), Rc::new(initial?))
            }
            None if !clean => (
                None,
                Rc::new(Registry {
                    reader: Some(Err(roots.as_ref().unwrap_err().to_string())),
                    composer: Some(Err(roots.as_ref().unwrap_err().to_string())),
                    dashboard: (!direct).then(|| Err(roots.as_ref().unwrap_err().to_string())),
                    ..Registry::default()
                }),
            ),
            runtime => (runtime, Rc::default()),
        };
        Ok(Self {
            console: console::Session::default(),
            connections: connections::Tracker::default(),
            buffers: buffers::Store::default(),
            roots,
            runtime,
            clean,
            registry,
            tracker: Tracker::default(),
            work: vec![],
            request: 0,
            reloading: None,
            local_reload: None,
            next_watch: Some(Instant::now()),
            lock_check: None,
            next_check: Instant::now(),
            newer: false,
            pane_count: 0,
        })
    }

    pub fn bind(&self, app: &mut ClientWindow) {
        app.plug.layout_name = None;
        app.plug.layout_window = None;
        app.plug.set_registry(self.registry.clone());
        if app.plug.dashboard_configured() {
            app.list = None;
        }
    }

    pub fn configured(&self) -> bool {
        !self.clean
            && self.roots.as_ref().is_ok_and(|r| {
                ["init.lua", "plugin", "lua/config", "lua/plugins"]
                    .iter()
                    .any(|entry| r.config.join(entry).exists())
            })
    }
    pub fn leave_panel(&self, app: &mut ClientWindow) {
        app.plug.cover_dashboard();
        self.close_overlay(app);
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

    pub fn close(&self, app: &ClientWindow) {
        self.close_overlay(app);
        if let Some(id) = app.plug.covered_panel() {
            let _ = self.send(Job::Close(id));
        }
    }

    pub fn close_tab(&self, panes: &Panes) -> Result<()> {
        if let Some(runtime) = &self.runtime {
            // A single queued operation also retires mounts whose replies
            // have not yet reached the client. Never partially close a tab.
            let ids = panes.items.iter().map(|pane| pane.app.plug.id).collect();
            runtime.submit(Job::ClosePanes(ids))?;
        }
        Ok(())
    }

    fn close_overlay(&self, app: &ClientWindow) {
        if let Some(id) = app.plug.buffer.as_ref().and_then(|b| b.panel) {
            let _ = self.send(Job::Close(id));
        }
        if let Some(panel) = &app.plug.panel {
            let _ = self.send(Job::Close(panel.id));
        }
    }

    fn manage(
        &mut self,
        app: &mut ClientWindow,
        action: Action,
        name: Option<String>,
        confirmed: Option<Box<Plan>>,
    ) -> Result<()> {
        let roots = self
            .roots
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .clone();
        ensure!(self.work.len() < 4, "Plug is busy");
        let view = app.plug.manager.as_mut().unwrap();
        if self.clean && action == Action::Explain {
            view.explanation(vec![
                "Clean mode · user Lua and plugins are disabled".into(),
            ]);
            return Ok(());
        }
        if self.clean {
            view.report(vec![
                "Clean mode · user Lua and plugins are disabled".into(),
                roots.config.display().to_string(),
            ]);
            return Ok(());
        }
        let (tx, result) = mpsc::sync_channel(1);
        self.request += 1;
        let inspection = if action == Action::Explain {
            let name = name.as_ref().context("Expected :Plug explain NAME")?;
            Some((
                name.clone(),
                manager::explain::LiveSelection::capture(&self.registry, name),
            ))
        } else {
            None
        };
        view.busy(self.request, action);
        let work = Work {
            pane: app.plug.id,
            request: self.request,
            result,
        };
        self.work.push(work);
        tokio::task::spawn_blocking(move || {
            let run = || -> Result<Outcome> {
                if let Some((name, client)) = inspection {
                    return Ok(Outcome::Explanation(manager::explain::read(
                        &roots,
                        &name,
                        Some(client),
                    )));
                }
                if action == Action::Health {
                    return Ok(Outcome::Health(manager::health(&roots)));
                }
                let plan = match confirmed {
                    Some(plan) if plan.awaiting_fetch() => manager::fetch(&roots, *plan)?,
                    Some(plan) => {
                        manager::apply(&roots, *plan)?;
                        return Ok(Outcome::Reload);
                    }
                    None => manager::preview(&roots, action, name.as_deref())?,
                };
                if !plan.needs_confirmation()
                    && matches!(action, Action::Reload | Action::Install | Action::Restore)
                {
                    return Ok(Outcome::Reload);
                }
                Ok(Outcome::Review(Box::new(plan)))
            };
            let _ = tx.send(run());
        });
        Ok(())
    }

    pub fn initial_tab_name(&self) -> String {
        self.registry.tabs.name.clone()
    }

    fn finish_work(&mut self, tabs: &mut Tabs) {
        use mpsc::TryRecvError;
        for i in (0..self.work.len()).rev() {
            // Validate each replacement against the panes left by its predecessor.
            if self.reloading.is_some() || self.local_reload.is_some() {
                break;
            }
            let result = match self.work[i].result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => continue,
                Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Plug worker stopped")),
            };
            let work = self.work.swap_remove(i);
            match result {
                Ok(Outcome::Reload) => {
                    if let Err(e) = self.send(reload::profile_job(tabs)) {
                        if let Some(view) = work.view(tabs) {
                            view.report(vec![e.to_string()]);
                        }
                    } else {
                        self.connections.cancel();
                        self.reloading = Some((work.pane, work.request));
                    }
                }
                Ok(Outcome::Review(plan)) => {
                    if let Some(view) = work.view(tabs) {
                        view.review(plan)
                    }
                }
                Ok(Outcome::Explanation(lines)) => {
                    if let Some(view) = work.view(tabs) {
                        view.explanation(lines);
                    }
                }
                Ok(Outcome::Health(lines)) => {
                    if let Some(view) = work.view(tabs) {
                        let report = self
                            .runtime
                            .as_ref()
                            .map(Runtime::callback_errors)
                            .unwrap_or_default();
                        view.health(report, lines)
                    }
                }
                Err(error) => {
                    if let Some(view) = work.view(tabs) {
                        view.report(vec![format!("{error:#}")])
                    }
                }
            }
        }
    }

    fn registration(&mut self, tabs: &mut Tabs, info: Registry, config: &Config) {
        let reload = self.registry.generation > 0 && info.generation != self.registry.generation;
        let failed_reload = info.dashboard_reload_error.is_some();
        let previous = std::mem::replace(&mut self.registry, Rc::new(info));
        if reload {
            self.tracker = Tracker::default();
            self.newer = false;
            self.lock_check = None;
            self.next_check = Instant::now();
        }
        for panes in tabs.all() {
            let state = &panes.active().plug;
            let old = state.registry.clone();
            let name = state
                .layout_name
                .as_ref()
                .filter(|name| {
                    self.registry
                        .attachment
                        .as_ref()
                        .is_some_and(|policy| policy.layouts.contains_key(*name))
                })
                .cloned();
            let registry = self.page_registry(name.as_deref());
            for pane in &mut panes.items {
                let app = &mut pane.app;
                if reload || failed_reload {
                    app.plug.clear_grants();
                }
                if !reload {
                    for owner in previous.loaded.keys() {
                        if !self.registry.loaded.contains_key(owner) {
                            app.retire_plugin(owner);
                        }
                    }
                }
                if reload || app.plug.registry.statusline != self.registry.statusline {
                    app.plug.statusline.reload();
                    if matches!(app.screen, Screen::Thread(_)) && !app.plug.needs_list() && reload {
                        app.plug.statusline.clear();
                    }
                }
                app.plug.layout_name.clone_from(&name);
                let retain_rows = reload
                    && app.plug.panels().is_some()
                    && old.dashboard == registry.dashboard
                    && old.layout == registry.layout;
                app.plug.set_registry(registry.clone());
                if !app.plug.uses_rows() {
                    let rows = app.list.take();
                    if retain_rows {
                        app.plug.retained_rows = rows;
                    }
                }
                if let Some(palette) = &mut app.plug.palette {
                    palette.refresh(
                        &registry,
                        app.native_reader.is_none().then_some(&app.settings),
                    );
                }
                if reload {
                    app.plug.invoking = None;
                    app.plug.consent = None;
                    app.plug.previews = None;
                    app.plug.panel = None;
                    if let Some(window) = &mut app.plug.buffer {
                        window.detach();
                    }
                    app.plug.team = None;
                    app.plug.last_screen = None;
                    app.plug.changed = true;
                    app.plug.revision += 1;
                }
                if (reload || failed_reload)
                    && let Some(view) = &mut app.plug.manager
                    && self.reloading == Some((app.plug.id, view.request))
                {
                    if view.stay_open {
                        view.list();
                    } else {
                        app.plug.manager = None;
                    }
                    app.notice = if let Some(error) = &self.registry.dashboard_reload_error {
                        error.clone()
                    } else if let Some(error) = self.registry.diagnostics.first() {
                        format!("Reloaded · {error} · :Plug health")
                    } else {
                        "Reloaded".into()
                    };
                }
                if let Some(view) = &mut app.plug.manager {
                    view.refresh(registry.clone(), &app.settings);
                }
            }
            if old.layout != registry.layout || old.recovering_layout != registry.recovering_layout
            {
                self.arrange(panes, config);
            }
        }
        if reload || failed_reload {
            self.reloading = None;
        }
    }

    fn take_navigation(panes: &mut Panes, route: Route) -> Option<&mut ClientWindow> {
        let app = panes
            .items
            .iter_mut()
            .map(|p| &mut p.app)
            .find(|app| app.plug.route() == route)?;
        let pending = app.plug.invoking.take().is_some();
        (pending && app.navigation() && !app.plug.modal()).then_some(app)
    }

    pub async fn poll(&mut self, tabs: &mut Tabs, api: &Api<'_>, config: &Config, area: Rect) {
        for pane in tabs.all().flat_map(|panes| &mut panes.items) {
            if let Some(view) = &mut pane.app.plug.storage {
                view.poll();
            }
        }
        if let Some(view) = &mut tabs.panes().active().plug.console
            && view.opening()
        {
            view.refresh();
        }
        for owner in self.console.updates() {
            for pane in tabs.all().flat_map(|panes| &mut panes.items) {
                pane.app.plug.redraw_plugin(&owner);
            }
        }
        self.finish_work(tabs);
        self.check_scopes(tabs);
        self.check_readers(tabs, config);
        self.connections.invalidate(tabs, self.registry.generation);
        let Some(runtime) = &mut self.runtime else {
            return;
        };
        for reply in runtime.poll() {
            let panes = tabs.panes();
            let route = match reply {
                Reply::Dev(ready, notice) => {
                    if let Some(message) = notice {
                        panes.active().notice = message;
                    } else {
                        self.next_watch = Some(Instant::now() + Duration::from_millis(150));
                    }
                    if let Some((name, version)) = ready
                        && self.local_reload.is_none()
                        && self.reloading.is_none()
                        && let Err(error) = self.start_local_reload(tabs, name, Some(version))
                    {
                        tabs.panes().active().notice = error.to_string();
                    }
                    continue;
                }
                Reply::LocalReload(update) => {
                    self.finish_local_reload(tabs, config, *update);
                    continue;
                }
                Reply::Draft(route, response) => {
                    let app = panes.active();
                    if route == app.plug.route()
                        && self.reloading.is_none()
                        && let Err(error) = app.finish_draft_job(self, api, config, *response).await
                    {
                        app.notice = error.to_string();
                    }
                    continue;
                }
                Reply::Storage(generation, owners) => {
                    if generation == self.registry.generation {
                        for pane in tabs.all().flat_map(|panes| &mut panes.items) {
                            for owner in &owners {
                                pane.app.plug.redraw_plugin(owner);
                            }
                        }
                    }
                    continue;
                }
                Reply::Connected(scope, panels, error) => {
                    self.connections.finish(panes, scope, panels, error);
                    continue;
                }
                Reply::Registry(info) => {
                    let had_dashboard = panes.active().plug.dashboard_configured();
                    self.registration(tabs, *info, config);
                    if had_dashboard && !tabs.panes().active().plug.dashboard_configured() {
                        for pane in &mut tabs.panes().items {
                            if matches!(pane.app.screen, Screen::Home) {
                                pane.app.poll_refresh(api, config, true).await;
                            }
                        }
                    }
                    continue;
                }
                Reply::Dashboard(route, id, spec) => {
                    let app = panes
                        .items
                        .iter_mut()
                        .map(|p| &mut p.app)
                        .find(|app| app.plug.id == route.pane);
                    if let Some(app) = app {
                        self.finish_dashboard(app, route, id, *spec, config);
                        if app.plug.panels().is_some() && app.list.is_none() {
                            app.poll_refresh(api, config, true).await;
                        }
                    } else {
                        let _ = self.send(Job::Close(id));
                    }
                    continue;
                }
                Reply::DashboardAction(route, source, request) => {
                    let foreground =
                        panes.active().plug.id == route.pane && !panes.closing && !tabs.closing;
                    let panes = tabs.panes();
                    if let Some(app) = Self::take_navigation(panes, route)
                        && foreground
                        && self.reloading.is_none()
                        && app.dashboard_foreground()
                    {
                        if !app
                            .plug
                            .catalog
                            .as_ref()
                            .is_some_and(|s| std::sync::Arc::ptr_eq(s, &source))
                        {
                            app.notice = "Dashboard target changed · try again".into();
                        } else if let Err(e) =
                            panes.dashboard_action(self, api, config, *request).await
                        {
                            panes.active().notice = e.to_string();
                        }
                    }
                    continue;
                }
                Reply::Regions(route, id, mut result) => {
                    let Some(pane) = panes.items.iter_mut().find(|p| p.app.plug.id == route.pane)
                    else {
                        continue;
                    };
                    if let Ok(layout) = &mut result {
                        pane.app.plug.resolve_titles(layout);
                    }
                    if let Some(window) = pane.app.plug.window_mut(id)
                        && let Some(regions) = &mut window.regions
                    {
                        regions.finish(route, result);
                    }
                    continue;
                }
                Reply::Canvas(route, id, result) => {
                    if let Some(pane) = panes.items.iter_mut().find(|p| p.app.plug.id == route.pane)
                        && let Some(window) = pane.app.plug.window_mut(id)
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
            if let Some(app) = &mut app
                && let Reply::Error(Some(_), error) = &reply
                && matches!(app.plug.root, Root::Loading(r) if r == route)
            {
                app.plug.staged = None;
                app.plug.root = Root::Failed(error.clone());
                continue;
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
                app.plug.invoking = None;
            }
            if let Reply::Open(_, id, ..) | Reply::PickerOpen(_, id, ..) = &reply
                && app
                    .as_ref()
                    .is_none_or(|a| !a.navigation() || a.plug.manager.is_some())
            {
                let _ = self.send(Job::Close(*id));
            } else if let Some(app) = app {
                app.apply_plugin_reply(reply);
            }
        }
        if !self.registry.watching.is_empty()
            && self.next_watch.is_some_and(|next| Instant::now() >= next)
            && self.local_reload.is_none()
            && self.reloading.is_none()
            && self.send(Job::PollDev).is_ok()
        {
            self.next_watch = None;
        }
        self.publish_connections(tabs);
        // Resolve names against the requesting pane, even if focus has moved.
        let mut tab_rows: HashMap<_, _> = tabs
            .active_panes()
            .items
            .iter()
            .filter_map(|pane| {
                let state = &pane.app.plug;
                let panel = state.panel()?;
                let picker = panel.picker.as_ref()?;
                (panel.pending && picker.kind == PickerKind::Tab && picker.in_flight.is_none())
                    .then(|| (state.id, tabs.picker_tabs(&state.visible)))
            })
            .collect();
        let closing = tabs.closing;
        let panes = tabs.panes();
        for (index, pane) in panes.items.iter_mut().enumerate() {
            if index != panes.focus || closing || panes.closing || pane.app.plug.modal() {
                pane.app.plug.cancel_movement();
            }
        }
        let can_act = !closing && !panes.closing && self.reloading.is_none();
        let app = panes.active();
        if can_act
            && app.plug.at_dashboard()
            && !app.plug.modal()
            && let Some(request) = app
                .plug
                .buffer
                .as_mut()
                .and_then(|w| w.regions.as_mut())
                .and_then(|r| r.take_action())
            && let Err(e) = panes.dashboard_action(self, api, config, request).await
        {
            panes.active().notice = e.to_string();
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
            self.mount_dashboard(app);
            let state = &mut app.plug;
            state.poll_previews(api).await;
            state.newer = self.newer;
            if let Some(view) = &mut state.manager {
                view.newer = self.newer;
            }
            if self.registry.graph.nodes.is_empty() {
                continue;
            }
            let current = match &app.screen {
                Screen::Home => Some(String::new()),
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
                    if panel.pending && picker.in_flight.is_none() {
                        let query = picker.query.text.clone();
                        let job = if picker.kind == PickerKind::Tab {
                            let Some(rows) = tab_rows.remove(&state.id) else {
                                continue;
                            };
                            Job::PickTabs(route, panel.id, rows, query)
                        } else {
                            let rows = previews::rows(&state.previews, panel.id, &state.visible);
                            Job::Pick(route, panel.id, rows.to_vec(), query)
                        };
                        if self.send(job).is_ok() {
                            picker.in_flight = Some(route);
                        }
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

    pub fn defer_input(&self, pane: &Pane, event: &Event) -> bool {
        // A manager dismissed before background work finished can leave an
        // editor active. Don't mutate it between the draft check and commit.
        ((self.reloading.is_some() || self.local_reload.is_some())
            && pane.manager.is_none()
            && matches!(event, Event::Paste(_) | Event::Key(_)))
            || pane.defer_input(event)
    }

    pub fn poll_interval(&self, panes: &Panes) -> Duration {
        if panes.items.iter().any(|p| {
            let state = &p.app.plug;
            state.console.as_ref().is_some_and(console::View::busy)
                || state.invoking.is_some()
                || state.private.busy()
                || state.conversation.busy()
                || state.loading_composer()
                || state
                    .buffer
                    .as_ref()
                    .and_then(|b| b.regions.as_ref())
                    .is_some_and(|r| r.pending())
                || state
                    .panel()
                    .is_some_and(|p| p.picker.is_some() && p.pending)
        }) {
            Duration::from_millis(6)
        } else if self.registry.generation == 0
            || !self.work.is_empty()
            || self.reloading.is_some()
            || self.local_reload.is_some()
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
        app: &mut ClientWindow,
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
        tabs: &mut Tabs,
        api: &Api<'_>,
        config: &Config,
        area: Rect,
        input: &str,
    ) -> Result<()> {
        let parsed = command_line::parse(input);
        let modal = &mut tabs.panes().active().plug.console;
        if let Some(view) = modal
            && !matches!(parsed, Ok(Invocation::Lua(_)))
        {
            if input.trim() == "q" {
                *modal = None;
            } else {
                view.error("Use :lua chunk, :Lua, :Lua NAME, :Lua reset or :q");
            }
            return Ok(());
        }
        let invocation = parsed?;
        if tabs.panes().active().plug.storage.is_some() {
            ensure!(
                matches!(
                    invocation,
                    Invocation::Storage(_)
                        | Invocation::CloseStorage
                        | Invocation::Tab(_)
                        | Invocation::Window(_)
                ),
                "Close shared storage with q first"
            );
        }
        if let Invocation::Manage(Action::Reload, Some(name)) = invocation {
            return self.start_local_reload(tabs, name, None);
        }
        let panes = tabs.panes();
        let app = panes.active();
        app.notice.clear();
        if app.plug.composer_blocked() {
            ensure!(
                matches!(
                    invocation,
                    Invocation::Manage(Action::Reload | Action::Health | Action::Install, None)
                        | Invocation::Manage(Action::Explain, Some(_))
                        | Invocation::Inspect
                        | Invocation::Lua(_)
                        | Invocation::Messages(_)
                ),
                "Close the composer with Esc or run :Plug reload"
            );
        }
        if app.composer().is_some() {
            ensure!(
                matches!(
                    invocation,
                    Invocation::DraftGrant(_)
                        | Invocation::Inspect
                        | Invocation::Lua(_)
                        | Invocation::Messages(_)
                        | Invocation::ReaderRevoke(_)
                        | Invocation::DraftRevoke(_)
                        | Invocation::Command(_)
                        | Invocation::Manage(Action::Reload | Action::Health, None)
                        | Invocation::Manage(Action::Explain, Some(_))
                ) || (app.plug.composer_blocked()
                    && matches!(invocation, Invocation::Manage(Action::Install, None))),
                "Use a draft command or close the composer with Esc"
            );
        }
        let operation = match invocation {
            Invocation::Storage(args) => {
                app.plug.storage = None;
                ensure!(
                    !self.clean && self.reloading.is_none() && self.local_reload.is_none(),
                    "Load the plugin before opening shared storage"
                );
                app.plug.storage = Some(storage::View::open(self, args)?);
                return Ok(());
            }
            Invocation::CloseStorage => {
                app.plug.storage = None;
                return Ok(());
            }
            Invocation::Lua(command) => {
                self.console.run(panes, area, command, |job| self.send(job));
                return Ok(());
            }
            Invocation::Inspect => return self.inspect(tabs),
            Invocation::Messages(filter) => {
                let rows = self
                    .runtime
                    .as_ref()
                    .map(Runtime::messages)
                    .unwrap_or_default();
                app.plug.diagnostics = Some(diagnostics::Overlay::messages(rows, filter));
                return Ok(());
            }
            Invocation::ReaderGrant(name) => return self.review_reader(app, config, name),
            Invocation::ReaderRevoke(name) => return app.revoke_reader(name),
            Invocation::DraftGrant(args) => return self.review_draft(app, api, config, args).await,
            Invocation::DraftRevoke(args) => return self.revoke_draft(app, args),
            Invocation::Drafts => return app.show_drafts(false),
            Invocation::DraftDiscard => return app.show_drafts(true),
            Invocation::Tab(action) => return tabs.action(action, self, api, config).await,
            Invocation::Window(action) => {
                return panes.window_action(action, area, api, config).await;
            }
            Invocation::Dev(name, enabled) => {
                ensure!(!self.clean, "Clean mode · user Lua disabled");
                ensure!(
                    self.reloading.is_none() && self.local_reload.is_none(),
                    "Wait for :Plug reload"
                );
                return self.send(Job::Dev(name, enabled));
            }
            Invocation::Previews(name) => {
                ensure!(self.reloading.is_none(), "Wait for :Plug reload");
                app.plug.consent = Some(previews::Consent::new(&self.registry, name)?);
                return Ok(());
            }
            Invocation::Revoke(name) => return self.revoke(tabs, name),
            Invocation::Buffers => {
                app.plug.browser = Some(buffers::Browser::default());
                return Ok(());
            }
            Invocation::Help(query) => {
                app.plug.help = Some(help::Help::for_window(query, app));
                return Ok(());
            }
            Invocation::Commands => {
                // Browsing commands leaves the underlying panel's pending replies valid.
                let mut palette = Palette::default();
                palette.refresh(
                    &app.plug.registry,
                    app.native_reader.is_none().then_some(&app.settings),
                );
                app.plug.palette = Some(palette);
                return Ok(());
            }
            Invocation::Navigate(action) => return self.navigate(app, api, config, action).await,
            Invocation::Command(name) => {
                ensure!(!self.clean, "Clean mode · user Lua disabled");
                if let Some(binding) = self.registry.commands.get(&name)
                    && (app.composer().is_some() || app.plug.private.granted(&binding.owner))
                {
                    return self
                        .invoke_draft(
                            app,
                            api,
                            config,
                            &binding.owner,
                            crate::plugins::runtime::drafts::Invocation::Command(name),
                        )
                        .await;
                }
                ensure!(app.composer().is_none(), "No draft grant for this command");
                app.plug.revision += 1;
                let owner = self
                    .registry
                    .commands
                    .get(&name)
                    .with_context(|| format!("Unknown command :{name}"))?
                    .owner
                    .clone();
                self.send(app.foreground(DashboardInput::Command(name)))?;
                app.plug.invoking = Some(owner);
                return Ok(());
            }
            Invocation::Plug => None,
            Invocation::Manage(action, name) => Some((action, name)),
        };
        app.plug.revision += 1;
        if !matches!(operation, Some((Action::Health | Action::Explain, _))) {
            self.end_draft_access(app);
        }
        let roots = self.roots.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?;
        app.plug.manager = Some(ManagerView::new(
            roots,
            app.plug.registry.clone(),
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
        tabs: &mut Tabs,
        api: &Api<'_>,
        config: &Config,
        area: Rect,
        key: KeyEvent,
    ) -> Result<bool> {
        let panes = tabs.panes();
        let app = panes.active();
        if let Some(line) = &mut app.plug.line {
            match key.code {
                Key::Esc => app.plug.line = None,
                Key::Tab => {
                    let mut input = std::mem::take(line);
                    let registry = app.plug.registry.clone();
                    input.complete(&registry, tabs.names());
                    tabs.panes().active().plug.line = Some(input);
                }
                Key::Enter if key.kind == KeyEventKind::Press => {
                    if let Some(input) = app.plug.line.take().unwrap().finish() {
                        self.invoke(tabs, api, config, area, &input).await?;
                    }
                }
                _ => line.edit(key),
            }
            return Ok(true);
        }
        if let Some(view) = &mut app.plug.storage {
            match key.code {
                Key::Esc | Key::Char('q') => app.plug.storage = None,
                Key::Char(':') => app.plug.line = Some(Default::default()),
                _ => view.key(key),
            }
            return Ok(true);
        }
        if let Some(view) = &mut app.plug.console {
            match view.key(key) {
                console::Effect::Stay => {}
                console::Effect::Close => app.plug.console = None,
                console::Effect::Command => app.plug.line = Some(Default::default()),
                console::Effect::Eval(source) => {
                    self.console
                        .run(panes, area, command_line::Lua::Eval(&source), |job| {
                            self.send(job)
                        })
                }
            }
            return Ok(true);
        }
        if app.plug.conversation.dialog.is_some() {
            return app.reader_review_key(key, api, config).await.map(|_| true);
        }
        if app.plug.private.review.is_some() {
            self.review_key(app, api, config, key).await?;
            return Ok(true);
        }
        if let Some(consent) = &mut app.plug.consent {
            if query::cancel(key) || matches!(key.code, Key::Char('n' | 'q')) {
                app.plug.consent = None;
            } else if consent.confirm(key) {
                let dialog = app.plug.consent.take().unwrap();
                ensure!(
                    self.reloading.is_none() && dialog.access.grant(),
                    "Plugin changed · review access again"
                );
                app.notice = format!("Excerpts enabled · {}", dialog.name);
            }
            return Ok(true);
        }
        if let Some(help) = &mut app.plug.help {
            if help.key(key) {
                app.plug.help = None;
            }
            return Ok(true);
        }
        if let Some(view) = &mut app.plug.diagnostics {
            if view.key(key, Some(self))? {
                app.plug.diagnostics = None;
            }
            return Ok(true);
        }
        if let Some(palette) = &mut app.plug.palette {
            if query::cancel(key) {
                app.plug.palette = None;
            } else if let Some(command) = palette.key(key) {
                app.plug.palette = None;
                if command == Builtin::LuaEval.name() {
                    let mut line = query::CommandLine::default();
                    line.paste("lua ");
                    app.plug.line = Some(line);
                } else {
                    self.invoke(tabs, api, config, area, &command).await?;
                }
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
            // Keep the reload dialog modal while the worker is validating
            // the new tree against the current windows with drafts.
            if self.reloading.is_some() {
                return Ok(true);
            }
            match view.key(key) {
                Choice::Stay => {}
                Choice::Close => app.plug.manager = None,
                Choice::Preview(action, name) => self.manage(app, action, name, None)?,
                Choice::Confirm(plan) => self.manage(app, plan.action, None, Some(plan))?,
            }
            return Ok(true);
        }
        if let Some(panel) = app.plug.panel().filter(|p| p.picker.is_some()) {
            if panel.ignore_activation(key) {
                return Ok(true);
            }
            if query::cancel(key) {
                self.leave_panel(app);
                app.notice.clear();
            } else if let Some(key) = query::selection(key) {
                if key == Key::Enter
                    && !panel.pending
                    && !panel.awaiting_selection
                    && panel.kind() != PickerKind::Thread
                {
                    let Some(id) = panel.rows.get(panel.selected).cloned() else {
                        return Ok(true);
                    };
                    if panel.kind() == PickerKind::Tab {
                        self.leave_panel(app);
                        let name = tabs.picker_tab_name(&id).context("Tab no longer open")?;
                        tabs.action(TabAction::Select(name), self, api, config)
                            .await?;
                    } else {
                        // Hand the accepted query to the worker before closing it. The
                        // callback may open a replacement view on this exact route.
                        let owner = panel.owner.clone();
                        self.send(Job::PickSelect(app.plug.route(), panel.id, id))?;
                        app.plug.panel = None;
                        app.plug.invoking = Some(owner);
                        app.notice.clear();
                    }
                } else {
                    app.panel_key(key, api, config).await?;
                }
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
            if app.plug.live_regions() && !app.plug.filtering() && key.code == Key::Enter {
                if key.modifiers.is_empty()
                    && key.kind == KeyEventKind::Press
                    && self.reloading.is_none()
                {
                    app.open_region(api)?;
                }
                return Ok(true);
            }
            return self.buffer_key(panes, key);
        }
        if key.code == Key::Char('o')
            && key.modifiers == KeyModifiers::CONTROL
            && (app.composer().is_some() || app.plug.composer_blocked())
        {
            app.notice.clear();
            app.plug.line = Some(Default::default());
            return Ok(true);
        }
        if !app.navigation() {
            return Ok(false);
        }
        if key.code == Key::Char(':') {
            app.notice.clear();
            app.plug.line = Some(Default::default());
            return Ok(true);
        }
        if app.plug.panel().is_some() {
            if matches!(key.code, Key::Esc | Key::Char('q') | Key::Backspace) {
                self.close_overlay(app);
            }
            app.panel_key(key.code, api, config).await?;
            return Ok(true);
        }
        if key.code == Key::Backspace
            && let Some(source) = app.return_to_regions(api, config).await
        {
            if let Some(index) = panes.items.iter().position(|p| p.app.plug.id == source) {
                panes.focus = index;
            }
            return Ok(true);
        }
        if key.code == Key::Backspace
            && let Some(previous) = app.plug.panel.as_mut().and_then(|p| p.return_to.take())
        {
            if let Some(thread) = previous.thread {
                if let Err(error) = app.open(api, thread).await {
                    app.remember_reader();
                    app.screen = Screen::Home;
                    app.notice = error.to_string();
                    return Ok(true);
                }
            } else {
                app.remember_reader();
                app.screen = Screen::Home;
            }
            app.restore_position(previous.position);
            app.current_thread = previous.current;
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
    fn plugin_chords_enabled(&self) -> bool {
        !self.composer_blocked() && (!self.overlay() || self.at_dashboard())
    }

    fn user_chord(settings: &Settings, key: KeyEvent) -> Option<String> {
        let Key::Char(c) = key.code else { return None };
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return None;
        }
        let lhs = format!("<prefix>{c}");
        if terminal::reserved(settings, &lhs).is_some() {
            return None;
        }
        Some(lhs)
    }

    pub fn tab_mapping(&self, settings: &Settings, key: KeyEvent) -> Option<TabAction> {
        self.registry
            .tabs
            .keys
            .get(&Self::user_chord(settings, key)?)
            .cloned()
    }

    pub fn window_mapping(&self, settings: &Settings, key: KeyEvent) -> Option<WindowAction> {
        self.registry
            .layout
            .as_ref()?
            .keys
            .get(&Self::user_chord(settings, key)?)
            .cloned()
    }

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
        self.line.is_some() || self.dialog() || self.filtering()
    }

    fn dialog(&self) -> bool {
        self.storage.is_some()
            || self.console.is_some()
            || self.private.review.is_some()
            || self.conversation.dialog.is_some()
            || self.consent.is_some()
            || self.browser.is_some()
            || self.help.is_some()
            || self.diagnostics.is_some()
            || self.manager.is_some()
            || self.palette.is_some()
            || self.team.is_some()
    }
    pub fn newer(&self) -> bool {
        self.newer
    }
}

impl Client {
    pub async fn mapped(
        &self,
        app: &mut ClientWindow,
        api: &Api<'_>,
        config: &Config,
        reader_prefix: &mut ReaderPrefix,
        key: KeyEvent,
    ) -> bool {
        let Key::Char(c) = key.code else { return false };
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            || !app.plug.plugin_chords_enabled()
        {
            return false;
        }
        let lhs = format!("<prefix>{c}");
        if !self.registry.keys.contains_key(&lhs)
            || terminal::reserved(&app.settings, &lhs).is_some()
        {
            return false;
        }
        let binding = &self.registry.keys[&lhs];
        if app.plug.private.granted(&binding.owner) {
            use crate::plugins::runtime::drafts::Invocation;
            let action = match &binding.target {
                Some(target) => Invocation::Command(target.clone()),
                None => Invocation::Key(lhs),
            };
            if let Err(e) = self
                .invoke_draft(app, api, config, &binding.owner, action)
                .await
            {
                app.notice = e.to_string();
            }
            return true;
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
        if let Err(e) = self.send(app.foreground(DashboardInput::Key(lhs))) {
            app.notice = e.to_string();
        } else {
            let owner = binding
                .target
                .as_ref()
                .and_then(|name| self.registry.commands.get(name))
                .unwrap_or(binding);
            app.plug.invoking = Some(owner.owner.clone());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_and_custom_pickers_require_a_plain_enter_press() {
        for kind in [PickerKind::Tab, PickerKind::Custom] {
            let picker = Picker {
                kind,
                ..Default::default()
            };
            let panel = Panel::new(1, String::new(), String::new(), Some(picker));
            assert!(!panel.ignore_activation(KeyEvent::new(Key::Enter, KeyModifiers::NONE)));
            assert!(panel.ignore_activation(KeyEvent::new(Key::Enter, KeyModifiers::ALT)));
            assert!(panel.ignore_activation(KeyEvent::new_with_kind(
                Key::Enter,
                KeyModifiers::NONE,
                KeyEventKind::Repeat
            )));
        }
    }

    #[test]
    fn picker_defers_selection_until_the_latest_query_and_snapshot_arrive() {
        let config: Config = serde_json::from_str(
            r#"{"thread":"devbox/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
        )
        .unwrap();
        let mut app = ClientWindow::new(&config, Settings::default(), None, None, false);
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
            "fixture.lua".into(),
            PickerKind::Thread,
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
    fn local_reload_drops_late_navigation_only_for_replaced_owners() {
        let config: Config = serde_json::from_str(
            r#"{"thread":"devbox/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
        )
        .unwrap();
        let mut panes = Panes::new(ClientWindow::new(
            &config,
            Settings::default(),
            None,
            None,
            false,
        ));
        for owner in ["other", "board"] {
            let state = &mut panes.active().plug;
            state.invoking = Some(owner.into());
            let route = state.route();
            state.cancel_owner("board");
            assert_eq!(
                Client::take_navigation(&mut panes, route).is_some(),
                owner == "other"
            );
        }
    }

    #[test]
    fn navigation_requires_a_live_invocation_in_the_original_pane_and_scope() {
        let config: Config = serde_json::from_str(
            r#"{"thread":"devbox/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
        )
        .unwrap();
        let make = || ClientWindow::new(&config, Settings::default(), None, None, false);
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
        panes.active().plug.invoking = Some("owner".into());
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
            assert!(panes.active().plug.invoking.is_some());
        }
        assert!(Client::take_navigation(&mut panes, current).is_some());
        assert!(Client::take_navigation(&mut panes, current).is_none());
        panes.active().plug.invoking = Some("owner".into());
        panes.active().help = true;
        assert!(Client::take_navigation(&mut panes, current).is_none());
        assert!(panes.active().plug.invoking.is_none());
    }

    #[test]
    fn reject_filter_results_from_closed_panes_and_old_workspaces() {
        let config: Config = serde_json::from_str(
            r#"{"thread":"devbox/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
        )
        .unwrap();
        let make = || ClientWindow::new(&config, Settings::default(), None, None, false);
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
        replacement.apply_plugin_reply(Reply::Open(
            route,
            7,
            "Current".into(),
            "fixture.lua".into(),
        ));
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
