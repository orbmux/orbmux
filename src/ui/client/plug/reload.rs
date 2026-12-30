//! A named reload keeps the profile generation. Only replaced panel IDs,
//! invocation routes and owner-specific permissions become obsolete.
use super::*;
use crate::plugins::runtime::reload::{Frame, Replacement, Request, Update};
use std::collections::BTreeMap;

pub(super) struct Pending {
    pane: u64,
    name: String,
    revisions: BTreeMap<u64, u64>,
}

impl Pane {
    pub(super) fn cancel_owner(&mut self, owner: &str) {
        if self.invoking.as_deref() == Some(owner) {
            self.invoking = None;
            self.revision += 1;
        }
    }

    fn snapshot_window(&self, request: &mut Request, window: &buffers::Window, home: bool) {
        let Some(id) = window.panel else { return };
        // Only a named reload may preserve the old view's input state.
        let regions = window
            .regions
            .as_deref()
            .filter(|_| !request.name.is_empty());
        let (initial, selected) = regions.map_or((true, None), regions::Regions::reload_selection);
        request.frames.insert(
            id,
            Frame {
                width: window.size.0,
                height: window.size.1,
                counts: self.statusline.counts(),
                dashboard: if home { self.catalog.clone() } else { None },
                threads: self.visible.clone(),
                query: regions.and_then(|r| r.query.clone()),
                initial,
                selected,
            },
        );
    }

    fn snapshot_roles(&self, request: &mut Request) {
        if let composer::Mount::Pending((_, view), _) | composer::Mount::Ready((_, view), _) =
            self.composer
        {
            request.composers.insert(self.id, view);
        }
        if let Some(status) = self.statusline.current() {
            request.statuslines.insert(self.id, status);
        }
    }

    fn snapshot_views(
        &self,
        screen: &Screen,
        request: &mut Request,
        affected: impl Fn(&str) -> bool,
    ) {
        if let Some(window) = &self.buffer
            && (!request.name.is_empty() || matches!(self.root, Root::Mounted))
            && affected(&window.owner)
        {
            self.snapshot_window(request, window, matches!(self.root, Root::Mounted));
        }
        if let Root::Covered(window) = &self.root
            && affected(&window.owner)
        {
            self.snapshot_window(request, window, true);
        }
        if let Root::Panels(id, _) = &self.root
            && self
                .home(&self.registry)
                .is_some_and(|home| affected(&home.plugin))
        {
            request.frames.insert(
                *id,
                Frame {
                    width: self.panel_size.0,
                    height: self.panel_size.1,
                    counts: self.statusline.counts(),
                    threads: self.visible.clone(),
                    dashboard: self.catalog.clone(),
                    initial: true,
                    ..Default::default()
                },
            );
        }
        if matches!(&self.registry.reader, Some(Ok(role)) if affected(&role.plugin))
            && let Some(view) = &self.conversation.view
            && let Screen::Thread(reader) = screen
        {
            request
                .readers
                .insert(self.id, (view.clone(), reader.data.reader_entries(false)));
        }
        self.snapshot_roles(request);
    }
}

// A different provider may be selected on disk. Send only public inputs,
// without local filters, cursor state or the contents of any draft.
pub(super) fn profile_job(tabs: &mut Tabs) -> Job {
    let mut request = Box::<Request>::default();
    for pane in tabs.all().flat_map(|panes| &mut panes.items) {
        pane.app
            .plug
            .snapshot_views(&pane.app.screen, &mut request, |_| true);
    }
    Job::ReloadKeeping(tabs.draft_windows(), request)
}

impl Client {
    pub(super) fn start_local_reload(
        &mut self,
        tabs: &mut Tabs,
        name: String,
        watch: Option<[u8; 32]>,
    ) -> Result<()> {
        ensure!(!self.clean, "Clean mode · user Lua disabled");
        ensure!(
            self.local_reload.is_none() && self.reloading.is_none(),
            "Wait for :Plug reload"
        );
        let affected = self.registry.graph.affected_by(&name);
        let mut pending = Pending {
            pane: tabs.panes().active().plug.id,
            name: name.clone(),
            revisions: BTreeMap::new(),
        };
        let mut request = Request {
            name,
            watch,
            documents: self.buffers.documents(),
            ..Default::default()
        };
        for pane in tabs.all().flat_map(|panes| &mut panes.items) {
            let state = &pane.app.plug;
            pending.revisions.insert(state.id, state.public_revision);
            state.snapshot_views(&pane.app.screen, &mut request, |name| {
                affected.contains(name)
            });
        }
        self.send(Job::ReloadLocal(Box::new(request)))?;
        for pane in tabs.all().flat_map(|panes| &mut panes.items) {
            let state = &mut pane.app.plug;
            for owner in &affected {
                state.cancel_owner(owner);
            }
        }
        self.local_reload = Some(pending);
        tabs.panes().active().notice.clear();
        Ok(())
    }

    pub(super) fn finish_local_reload(
        &mut self,
        tabs: &mut Tabs,
        config: &Config,
        mut update: Update,
    ) {
        let Some(pending) = self.local_reload.take() else {
            return;
        };
        let old = self.registry.clone();
        self.registration(tabs, update.registry, config);
        for pane in tabs.all().flat_map(|panes| &mut panes.items) {
            let app = &mut pane.app;
            let state = &mut app.plug;
            let current = pending.revisions.get(&state.id) == Some(&state.public_revision);
            let mut roles = update.roles.remove(&state.id).unwrap_or_default();
            for owner in &update.changed {
                state.cancel_owner(owner);
                state.private.retire(owner);
                if old.statusline.as_ref() == Some(owner) {
                    state.statusline.reload();
                }
                if matches!(&old.reader, Some(Ok(role)) if &role.plugin == owner) {
                    state.conversation.replace(roles.reader.take());
                }
                if matches!(&old.composer, Some(Ok(role)) if &role.plugin == owner) {
                    state.composer =
                        roles
                            .composer
                            .take()
                            .map_or(composer::Mount::Idle, |(view, layout)| {
                                composer::Mount::Ready(
                                    (state.registry.generation, view),
                                    Ok(layout),
                                )
                            });
                }
            }
            if current && let Some(text) = roles.statusline {
                state.statusline.install(text);
            }
            let home = match &state.root {
                Root::Mounted => state.buffer.as_ref().and_then(|w| w.panel),
                _ => state.covered_panel(),
            };
            if let Some(id) = home
                && let Some(mut next) = update.panels.remove(&id)
            {
                if let Some(pages) = next.spec.panels.take() {
                    if matches!(state.root, Root::Mounted) {
                        state.buffer = None;
                    }
                    state.root = Root::Panels(next.id, pages);
                } else {
                    app.list = None;
                    let mounted = matches!(state.root, Root::Mounted)
                        || (matches!(state.root, Root::Panels(..))
                            && state.buffer.is_none()
                            && state.panel.is_none()
                            && matches!(app.screen, Screen::Home));
                    let old = match std::mem::take(&mut state.root) {
                        Root::Mounted => state.buffer.take(),
                        Root::Covered(window) => Some(*window),
                        _ => None,
                    };
                    let window = self.rebind(state, next, old, current);
                    if mounted {
                        state.root = Root::Mounted;
                        state.buffer = Some(window);
                    } else {
                        state.root = Root::Covered(Box::new(window));
                    }
                }
                state.changed = true;
            }
            if let Some(id) = state.buffer.as_ref().and_then(|w| w.panel)
                && let Some(next) = update.panels.remove(&id)
            {
                let old = state.buffer.take();
                state.buffer = Some(self.rebind(state, next, old, current));
            }
            if state.id == pending.pane && (update.error.is_some() || !update.changed.is_empty()) {
                app.notice = update
                    .error
                    .clone()
                    .unwrap_or_else(|| format!("Reloaded · {}", pending.name));
            }
        }
        // A close may have raced an already queued worker result.
        for replacement in update.panels.into_values() {
            let _ = self.send(Job::Close(replacement.id));
        }
        self.connections.invalidate(tabs, self.registry.generation);
    }

    fn rebind(
        &mut self,
        state: &mut Pane,
        next: Replacement,
        previous: Option<buffers::Window>,
        current: bool,
    ) -> buffers::Window {
        // The worker checked capacity for the entire group before committing.
        let mut window = self
            .buffers
            .open(next.id, next.spec)
            .expect("preflighted document");
        if let Some(mut old) = previous {
            window.restore_view(&mut old);
            window.size = old.size;
            window.return_to = old.return_to;
            window.reader = old.reader.take();
            window.popup = old.popup;
            if state
                .previews
                .as_ref()
                .is_some_and(|s| Some(s.panel) == old.panel)
            {
                state.previews = None;
            }
        }
        if current {
            if let (Some(renderer), Some(canvas)) = (&mut window.renderer, next.canvas) {
                renderer.install(canvas, state.statusline.counts());
            }
            if let (Some(regions), Some(mut layout)) = (&mut window.regions, next.regions) {
                state.resolve_titles(&mut layout);
                regions.install(layout);
            }
        }
        window
    }
}
