//! Project only the focused view's accepted selection and ordinary document
//! revision. The host reader and its private composer never supply a payload.
use super::{Client, ClientWindow, Job, Pane, Panes, Root, Screen, Tabs};
use crate::plugins::runtime::connections::{Scope, Signal, Window};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Tracker {
    current: Option<Arc<Scope>>,
    focus: Option<(u64, u64)>,
    buffer: Option<(u64, u64)>,
}

impl Pane {
    fn connected_panel(&self) -> Option<u64> {
        match &self.root {
            Root::Mounted => self.buffer.as_ref()?.panel,
            Root::Covered(window) => window.panel,
            Root::Panels(id, _) => Some(*id),
            _ => None,
        }
    }
}

impl ClientWindow {
    fn selection_index(&self) -> Option<usize> {
        if self.plug.modal() || !matches!(self.screen, Screen::Home) {
            return None;
        }
        let state = &self.plug;
        let address = if let Some(panel) = state.panel() {
            if panel.kind() != super::PickerKind::Thread
                || panel.pending
                || panel.awaiting_selection
            {
                return None;
            }
            panel.rows.get(panel.selected)?.clone()
        } else if let Some(window) = &state.buffer {
            return window
                .regions
                .as_ref()?
                .highlight(&state.visible)
                .filter(|&i| state.visible[i].online);
        } else {
            super::address(self.list.as_ref()?.selection()?)
        };
        state
            .visible
            .iter()
            .position(|row| row.online && row.address() == address)
    }
}

impl Tracker {
    pub(super) fn cancel(&mut self) {
        if let Some(old) = self.current.take() {
            old.cancel();
        }
    }

    pub(super) fn finish(
        &self,
        panes: &mut Panes,
        scope: Arc<Scope>,
        panels: Vec<u64>,
        error: Option<String>,
    ) {
        if !self
            .current
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(s, &scope))
        {
            return;
        }
        for pane in &mut panes.items {
            let state = &mut pane.app.plug;
            if let Some(id) = state.connected_panel()
                && panels.contains(&id)
                && let Some(view) = state.window_mut(id)
            {
                if let Some(renderer) = &mut view.renderer {
                    renderer.suspend();
                }
                if let Some(regions) = &mut view.regions {
                    regions.suspend();
                }
            }
        }
        if let Some(error) = error {
            panes.active().notice = error;
        }
    }

    pub(super) fn invalidate(&mut self, tabs: &mut Tabs, generation: u64) {
        let Some(scope) = &self.current else { return };
        let same_tab = scope.tab == tabs.name();
        let panes = tabs.panes();
        if !same_tab
            || scope.generation != generation
            || scope.focus != panes.focus
            || scope.windows.len() != panes.items.len()
            || scope.windows.iter().zip(&panes.items).any(|(window, p)| {
                let state = &p.app.plug;
                window.pane != state.id
                    || window.panel != state.connected_panel()
                    || window.pinned != state.pinned
                    || (state.changed && window.visible != state.visible)
            })
        {
            self.cancel();
        }
    }
}

impl Client {
    pub(super) fn publish_connections(&mut self, tabs: &mut Tabs) {
        if self.registry.connections.is_none() || self.reloading.is_some() {
            self.connections.cancel();
            return;
        }
        let generation = self.registry.generation;
        self.connections.invalidate(tabs, generation);
        let tab = tabs.name().to_owned();
        let panes = tabs.panes();
        // Wait for the recipient factories before reporting the initial
        // highlight. This also covers a reload while another tab was hidden.
        if panes.items.iter().any(|pane| {
            pane.name.is_some()
                && matches!(pane.app.plug.root, Root::Idle | Root::Loading(_))
                && matches!(pane.app.screen, Screen::Home)
        }) {
            return;
        }
        let tracker = &self.connections;
        let app = panes.active();
        let state = &app.plug;
        let mut signals = vec![];
        let focus = Some((generation, state.id));
        if tracker.focus != focus {
            signals.push(Signal::Focus);
        }
        let mut selected = state.connection_selection.clone();
        if let Some(i) = app.selection_index() {
            let row = &state.visible[i];
            let key = (
                generation,
                row.address(),
                row.session_host.clone(),
                row.session_id.clone(),
            );
            if selected.as_ref() != Some(&key) {
                selected = Some(key);
                signals.push(Signal::Selected(i));
            }
        } else if selected.as_ref().is_some_and(|(_, key, _, _)| {
            !state
                .visible
                .iter()
                .any(|row| row.online && row.address() == *key)
        }) {
            selected = None;
        }
        let mut buffer = None;
        if let Some(view) = &state.buffer
            && view.reader.is_none()
            && let Some((panel, revision)) = view.document_revision()
        {
            if tracker
                .buffer
                .is_some_and(|(id, old)| id == panel && old != revision)
            {
                signals.push(Signal::Changed(panel, revision));
            }
            buffer = Some((panel, revision));
        }
        if !signals.is_empty() || tracker.current.is_none() {
            let scope = tracker.current.clone().unwrap_or_else(|| {
                let windows = panes
                    .items
                    .iter()
                    .map(|pane| {
                        let state = &pane.app.plug;
                        Window {
                            name: pane
                                .name
                                .clone()
                                .unwrap_or_else(|| format!("#{}", state.id)),
                            pane: state.id,
                            panel: state.connected_panel(),
                            pinned: state.pinned,
                            visible: state.visible.clone(),
                        }
                    })
                    .collect();
                Arc::new(Scope::new(generation, tab, panes.focus, windows))
            });
            if self.send(Job::Connect(scope.clone(), signals)).is_err() {
                return;
            }
            self.connections.current = Some(scope);
        }
        self.connections.focus = focus;
        self.connections.buffer = buffer;
        panes.active().plug.connection_selection = selected;
    }
}
