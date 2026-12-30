//! A dashboard is the pane's home view. A command may cover it with a
//! temporary buffer, but closing that buffer must restore the same view.
use super::{
    Client, ClientWindow, Config, Frame, Job, Pane, Panes, Registry, Route, Screen, buffers, layout,
};
use crate::plugins::runtime::{BufferSpec, dashboard::panels::Panels};
use std::rc::Rc;

#[derive(Default)]
pub(super) enum Root {
    #[default]
    Idle,
    Loading(Route),
    // The active window uses the normal buffer input and rendering paths.
    Mounted,
    // These are host-rendered slots. They have no editable document or
    // worker callbacks to receive the operator's private row content.
    Panels(u64, Box<Panels>),
    Covered(Box<buffers::Window>),
    Failed(String),
}

impl Pane {
    pub(in crate::ui::client) fn dashboard_configured(&self) -> bool {
        self.registry.dashboard.is_some() || self.registry.layout.is_some()
    }

    pub(in crate::ui::client) fn panels(&self) -> Option<&Panels> {
        match &self.root {
            Root::Panels(_, pages) => Some(pages),
            _ => None,
        }
    }

    pub(in crate::ui::client) fn uses_rows(&self) -> bool {
        !self.dashboard_configured() || self.panels().is_some()
    }

    pub(in crate::ui::client) fn awaiting_home(&self) -> bool {
        self.dashboard_configured() && matches!(self.root, Root::Idle | Root::Loading(_))
    }

    pub(in crate::ui::client) fn inherit_registry(&mut self, other: &Self) {
        self.registry = other.registry.clone();
        self.layout_name.clone_from(&other.layout_name);
        self.layout_window.clone_from(&other.layout_window);
    }

    pub(in crate::ui::client) fn set_registry(&mut self, registry: Rc<Registry>) {
        if self.registry.generation != registry.generation
            || self.registry.dashboard != registry.dashboard
            || self.registry.layout != registry.layout
        {
            if let Some(old) = self.home(&self.registry)
                && Some(old) == self.home(&registry)
                && !self
                    .registry
                    .previews
                    .get(&old.plugin)
                    .is_some_and(|grant| grant.retired())
            {
                self.cover_dashboard();
                if let Root::Covered(window) = std::mem::take(&mut self.root) {
                    self.rebind = Some(window);
                }
            } else {
                self.reset_dashboard();
            }
        }
        self.registry = registry;
    }

    pub(super) fn home<'a>(
        &self,
        registry: &'a Registry,
    ) -> Option<&'a crate::plugins::config::Dashboard> {
        registry
            .homes()
            .into_iter()
            .find_map(|(name, choice)| (name == self.layout_window.as_deref()).then_some(choice))
    }

    pub(super) fn owns_home(&self, owner: &str) -> bool {
        self.home(&self.registry)
            .is_some_and(|choice| choice.plugin == owner)
    }

    pub(super) fn reset_dashboard(&mut self) {
        if matches!(self.root, Root::Mounted) {
            self.buffer = None;
        }
        self.staged = None;
        self.retained_rows = None;
        self.rebind = None;
        self.root = Root::Idle;
    }

    pub(super) fn cover_dashboard(&mut self) {
        if matches!(self.root, Root::Mounted)
            && let Some(mut window) = self.buffer.take()
        {
            window.reader = None;
            if let Some(regions) = &mut window.regions {
                regions.cancel_movement();
            }
            self.root = Root::Covered(Box::new(window));
        }
    }

    pub(super) fn covered_panel(&self) -> Option<u64> {
        match &self.root {
            Root::Covered(window) => window.panel,
            Root::Panels(id, _) => Some(*id),
            _ => None,
        }
    }

    // A non-movement draw can finish while a command covers the root.
    // The renderer still checks the exact request route before using it.
    pub(super) fn window_mut(&mut self, id: u64) -> Option<&mut buffers::Window> {
        if let Root::Covered(window) = &mut self.root
            && window.panel == Some(id)
        {
            return Some(window);
        }
        self.buffer.as_mut().filter(|w| w.panel == Some(id))
    }

    pub(in crate::ui::client) fn dashboard_session(&self) -> Option<(String, &str)> {
        let window = match &self.root {
            Root::Mounted => self.buffer.as_ref()?,
            Root::Covered(window) => window,
            _ => return None,
        };
        let target = window.regions.as_ref()?.target(&self.visible).ok()??;
        let thread = self.visible.iter().find(|row| row.address() == target)?;
        Some((
            format!("{}/{}", thread.session_host, thread.session_id),
            &thread.session_name,
        ))
    }

    pub(in crate::ui::client) fn at_dashboard(&self) -> bool {
        matches!(self.root, Root::Mounted) && self.buffer_open()
    }

    pub(in crate::ui::client) fn recovery_frame(
        &self,
        w: usize,
        h: usize,
        exit_hint: &str,
    ) -> Frame {
        let error = match &self.root {
            Root::Failed(error) => error,
            _ => match &self.registry.dashboard {
                Some(Err(error)) => error,
                _ => return (vec![String::new(); h], None),
            },
        };
        let mut lines = layout::wrap(
            &format!(
                "Dashboard unavailable\n{error}\n:Plug reload to retry · orbmux --clean for recovery · {exit_hint}"
            ),
            w,
        );
        lines.truncate(h);
        (lines, None)
    }

    pub(in crate::ui::client) fn mounting(&self) -> bool {
        matches!(self.root, Root::Loading(_))
    }

    // Run after frame construction, which submits a drawing at the real
    // terminal dimensions. Don't paint a blank editor before that first reply.
    pub(in crate::ui::client) fn waiting_for_dashboard(&self) -> bool {
        self.mounting()
            || self.at_dashboard()
                && self.buffer.as_ref().is_some_and(|window| {
                    window
                        .regions
                        .as_ref()
                        .is_some_and(|regions| regions.pending())
                        || window
                            .renderer
                            .as_ref()
                            .is_some_and(|renderer| renderer.result.is_none())
                })
    }
}

impl Client {
    // The first window has already loaded a scoped snapshot. Seed new
    // siblings from that snapshot so the whole layout can appear together.
    pub(in crate::ui::client) fn arrange(&self, panes: &mut Panes, config: &Config) {
        let registry = panes.active().plug.registry.clone();
        let Some(layout) = &registry.layout else {
            // Recovery may follow a revocation while a sibling is composing.
            // Keep those windows alive until a valid configuration is chosen.
            if !registry.recovering_layout
                && panes
                    .items
                    .iter()
                    .any(|pane| pane.app.plug.layout_window.is_some())
            {
                let mut app = panes.items.remove(panes.focus).app;
                app.plug.layout_window = None;
                *panes = Panes::new(app);
            }
            return;
        };
        if panes.items.iter().all(|pane| pane.name.is_none()) {
            // The first transition can carry a single unnamed draft into
            // the new focus, even if another pane initiated the reload.
            let first = panes
                .items
                .iter()
                .position(|p| p.app.has_private_input())
                .unwrap_or(panes.focus);
            panes.items[first].name = Some(layout.focus.clone());
            // A temporary split has become a permanent slot in the layout.
            if let Some(window) = &mut panes.items[first].app.plug.buffer {
                window.return_to = None;
            }
        }
        let names = layout.windows();
        let mut existing = std::collections::HashMap::new();
        for &(name, _) in &names {
            if !panes.items.iter().any(|p| p.name.as_deref() == Some(name)) {
                existing.insert(name.to_string(), panes.active().layout_sibling(config));
            }
        }
        for pane in panes.items.drain(..) {
            if let Some(name) = pane.name {
                existing.insert(name, pane.app);
            }
        }
        let windows = names
            .into_iter()
            .map(|(name, _)| {
                let mut app = existing.remove(name).expect("prepared named window");
                app.plug.layout_window = Some(name.to_string());
                app
            })
            .collect();
        panes.install(layout, windows);
    }

    pub(super) fn mount_dashboard(&self, app: &mut ClientWindow) {
        let state = &mut app.plug;
        if !state.dashboard_configured() {
            return;
        }
        if !matches!(app.screen, Screen::Home)
            || state.buffer.is_some()
            || state.panel.is_some()
            || state.modal()
            || app.help
        {
            return;
        }
        state.root = match std::mem::take(&mut state.root) {
            Root::Covered(window) => {
                state.buffer = Some(*window);
                Root::Mounted
            }
            Root::Idle => {
                let route = state.route();
                let job = match (&state.registry.dashboard, &state.layout_window) {
                    (Some(Err(error)), _) => {
                        state.staged = None;
                        state.root = Root::Failed(error.clone());
                        return;
                    }
                    (Some(Ok(_)), _) => Job::Dashboard(route),
                    (None, Some(name)) => Job::Window(
                        route,
                        match &state.layout_name {
                            Some(layout) => format!("{layout}/{name}"),
                            None => name.clone(),
                        },
                    ),
                    (None, None) => return,
                };
                match self.send(job) {
                    Ok(()) => Root::Loading(route),
                    Err(error) => Root::Failed(error.to_string()),
                }
            }
            other => other,
        };
    }

    pub(super) fn finish_dashboard(
        &mut self,
        app: &mut ClientWindow,
        route: Route,
        id: u64,
        mut spec: BufferSpec,
        config: &Config,
    ) {
        if matches!(app.plug.root, Root::Loading(r) if r == route) {
            let state = &mut app.plug;
            state.root = Root::Idle;
            if state.route() == route
                && matches!(app.screen, Screen::Home)
                && !state.overlay()
                && state.buffer.is_none()
            {
                let staged = state.staged.take();
                let rows = state.retained_rows.take();
                if let Some(pages) = spec.panels.take() {
                    state.root = Root::Panels(id, pages);
                    app.list = rows.or_else(|| app.list.take());
                    if let Some(list) = staged
                        && let Err(error) = app.apply_list(config, app.list_mode, list)
                    {
                        app.connection_error = error.to_string();
                    }
                    return;
                }
                app.list = None;
                match self.buffers.open(id, spec) {
                    Ok(mut window) => {
                        if let Some(mut old) = state.rebind.take() {
                            window.restore_view(&mut old);
                        }
                        state.buffer = Some(window);
                        state.root = Root::Mounted;
                        return;
                    }
                    Err(error) => state.root = Root::Failed(error.to_string()),
                }
            }
        }
        let _ = self.send(Job::Close(id));
    }
}

impl ClientWindow {
    pub(in crate::ui::client) fn has_private_input(&self) -> bool {
        fn composing(screen: &Screen) -> bool {
            match screen {
                Screen::New { draft, .. } => draft.has_text(),
                Screen::Thread(reader) => reader.composer.as_ref().map_or_else(
                    || reader.view.draft.as_ref().is_some_and(|s| !s.is_empty()),
                    |draft| draft.has_text(),
                ),
                Screen::Provider { previous, .. } | Screen::RenameThread { previous, .. } => {
                    composing(previous)
                }
                _ => false,
            }
        }
        composing(&self.screen)
            || self.reader_views.values().any(|saved| {
                saved.view.draft.as_ref().is_some_and(|s| !s.is_empty())
                    || saved.composer.as_ref().is_some_and(|d| d.has_text())
            })
    }

    fn layout_sibling(&self, config: &Config) -> Self {
        let mut app = self.sibling(config);
        app.hosts.clone_from(&self.hosts);
        app.sessions.records.clone_from(&self.sessions.records);
        app.sessions.visible.clone_from(&self.sessions.visible);
        app.plug.observe(self.plug.visible.clone());
        app.plug.staged.clone_from(&self.plug.staged);
        app.plug.catalog.clone_from(&self.plug.catalog);
        app.plug.titles.clone_from(&self.plug.titles);
        app
    }
}

impl ClientWindow {
    // A row layout stays mounted behind the reader and host forms. Only
    // the visible home can lend a dashboard snapshot to a command.
    pub(in crate::ui::client) fn dashboard_foreground(&self) -> bool {
        matches!(self.screen, Screen::Home)
            && !self.help
            && !self.plug.modal()
            && (self.plug.at_dashboard() || (self.plug.panels().is_some() && !self.plug.overlay()))
    }

    pub(super) fn foreground(&self, input: super::DashboardInput) -> Job {
        let route = self.plug.route();
        if self.dashboard_foreground()
            && let Some(data) = &self.plug.catalog
        {
            return Job::Foreground(route, data.clone(), input);
        }
        match input {
            super::DashboardInput::Command(name) => Job::Invoke(route, name),
            super::DashboardInput::Key(key) => Job::Key(route, key),
            super::DashboardInput::Buffer(id, key) => Job::BufferKey(route, id, key),
        }
    }
}

impl Pane {
    pub(in crate::ui::client) fn observe_catalog(
        &mut self,
        snapshot: super::data::Snapshot,
        titles: std::collections::BTreeMap<String, String>,
    ) {
        if self.catalog.as_deref() == Some(&snapshot) && self.titles == titles {
            return;
        }
        self.public_revision += 1;
        self.catalog = Some(std::sync::Arc::new(snapshot));
        self.titles = titles;
        let window = match &mut self.root {
            Root::Mounted => self.buffer.as_mut(),
            Root::Covered(window) => Some(window.as_mut()),
            _ => None,
        };
        if let Some(regions) = window.and_then(|w| w.regions.as_mut()) {
            regions.invalidate();
        }
    }

    pub(in crate::ui::client) fn cancel_dashboard_input(&mut self) {
        self.cancel_movement();
        if (self.at_dashboard() || self.panels().is_some()) && self.invoking.is_some() {
            self.invoking = None;
            self.revision += 1;
        }
    }

    pub(in crate::ui::client) fn archived_row(&self, thread: &super::Summary) -> bool {
        self.catalog
            .as_ref()
            .is_some_and(|s| s.archived_threads.contains(thread))
    }

    pub(in crate::ui::client) fn generation(&self) -> u64 {
        self.registry.generation
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::graph::Source;

    #[test]
    fn late_draw_reaches_the_covered_dashboard_and_skips_the_overlay() {
        let mut store = buffers::Store::default();
        let mut window = |panel, name: &str| {
            store
                .open(
                    panel,
                    BufferSpec {
                        owner: "home.lua".into(),
                        source: Source::Personal("home.lua".into()),
                        name: name.into(),
                        editable: false,
                        render: false,
                        regions: true,
                        threads: true,
                        filter: false,
                        panels: None,
                        text: String::new(),
                        mappings: Default::default(),
                    },
                )
                .unwrap()
        };
        let mut pane = Pane::new();
        pane.buffer = Some(window(7, "home"));
        pane.root = Root::Mounted;
        let mut sent = None;
        let route = pane.route();
        pane.window_mut(7)
            .unwrap()
            .regions
            .as_mut()
            .unwrap()
            .request(route, 48, 12, &[], |r, _| {
                sent = Some(r);
                Ok(())
            });
        pane.cover_dashboard();
        pane.buffer = Some(window(8, "overlay"));
        assert!(pane.window_mut(6).is_none());
        let regions = pane.window_mut(7).unwrap().regions.as_mut().unwrap();
        assert!(regions.pending());
        regions.finish(sent.unwrap(), Err("test diagnostic".into()));
        assert!(!regions.pending());
        regions.request(route, 48, 12, &[], |_, _| panic!("unnecessary redraw"));
        assert_eq!(regions.error.as_deref(), Some("test diagnostic"));
        assert!(
            pane.window_mut(8)
                .unwrap()
                .regions
                .as_ref()
                .unwrap()
                .error
                .is_none()
        );
    }
}
