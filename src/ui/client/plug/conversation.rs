//! A presentation lives only as long as this mounted reader. In particular,
//! never put a layout containing granted text in the saved navigation stack.
use super::*;
use crate::{
    plugins::runtime::{
        drafts::Review,
        reader::{self as bridge, Grant, Scope, View},
    },
    ui::thread::ReaderLayout,
};
use std::sync::{
    Arc,
    mpsc::{Receiver, TryRecvError},
};

type Render = Result<ReaderLayout, &'static str>;

#[derive(Default)]
pub(super) struct State {
    mount: Option<(Uuid, u64)>,
    pub(super) view: Option<View>,
    pending: Option<Receiver<Render>>,
    layout: Option<Render>,
    grant: Option<Arc<Grant>>,
    pub dialog: Option<Dialog>,
}

impl State {
    pub(super) fn granted_owner(&self) -> Option<&str> {
        self.grant
            .as_ref()
            .filter(|g| g.active())
            .map(|g| g.source.name.as_str())
    }

    pub(super) fn replace(&mut self, prepared: Option<(View, ReaderLayout)>) {
        self.clear();
        if let Some((view, layout)) = prepared {
            self.view = Some(view);
            self.layout = Some(Ok(layout));
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
            || self
                .dialog
                .as_ref()
                .is_some_and(|d| d.review.is_none() && !d.failed)
    }
    fn receive(&mut self, current: &View) {
        let matches = self.view.as_ref() == Some(current);
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok(render) => {
                    self.pending = None;
                    if matches {
                        self.layout = Some(render);
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.layout = Some(Err("Reader unloaded"));
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        // Keep host regions live while the next plan is being computed.
        // Old plugin labels could describe a different decision or entry.
        if !matches && let Some(Ok(layout)) = &mut self.layout {
            for row in layout.above.iter_mut().chain(&mut layout.below) {
                if let crate::ui::thread::Region::Text(text) = row {
                    text.clear();
                }
            }
        }
    }

    fn clear(&mut self) {
        if let Some(grant) = self.grant.take() {
            grant.revoke();
        }
        self.view = None;
        self.layout = None;
        self.pending = None;
        self.dialog = None;
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.clear();
    }
}

pub(super) struct Dialog {
    scope: Scope,
    source: Receiver<Review>,
    review: Option<Review>,
    failed: bool,
    ready: bool,
    offset: usize,
}

impl Dialog {
    pub fn frame(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        if self.review.is_none() {
            match self.source.try_recv() {
                Ok(review) => self.review = Some(review),
                Err(TryRecvError::Empty) => {
                    return (vec![clip("Checking reader source…", w)], None);
                }
                Err(TryRecvError::Disconnected) => {
                    self.failed = true;
                    return (
                        vec![clip("Reader unavailable · Esc to close · :Plug reload", w)],
                        None,
                    );
                }
            }
        }
        let review = self.review.as_ref().unwrap();
        let mut lines = vec![
            format!("Allow transcript text for {}?",review.name),
            format!("Thread {} · session {}",self.scope.address,self.scope.session),
            format!("Workspace {}",if self.scope.workspace.is_empty() {"Unassigned"} else {&self.scope.workspace}),
            "This focused reader can read started prompts, completed replies and submitted results.".into(),
            "No drafts, tools, questions, answers or live partials.".into(),
            "Leaving the reader or reloading ends access. Revoke with :Plug unreader.".into(),
        ];
        lines.extend(review.sources.iter().cloned());
        let body = layout::wrap(&lines.join("\n"), w);
        let room = h.saturating_sub(1);
        let end = body.len().saturating_sub(room);
        self.offset = self.offset.min(end);
        self.ready = self.offset == end && room > 0 && w >= 12;
        let mut rows: Vec<_> = body.into_iter().skip(self.offset).take(room).collect();
        if h > 0 {
            rows.resize(room, String::new());
            let hint = if self.ready {
                "y allow   Esc deny"
            } else {
                "j/k scroll   Esc deny"
            };
            rows.push(layout::paint(&clip(hint, w), theme.active_label.bold()));
        }
        (rows, None)
    }
}

impl ClientWindow {
    pub(in crate::ui::client) fn end_reader_access(&mut self) {
        let state = &mut self.plug.conversation;
        if state.grant.is_some() || state.dialog.is_some() {
            state.clear();
            self.notice = "Reader text access ended".into();
        }
    }

    fn reader_scope(&self, config: &Config) -> Result<Scope> {
        let Screen::Thread(reader) = &self.screen else {
            anyhow::bail!("Open a thread first")
        };
        ensure!(
            self.connection_error.is_empty()
                && !self.plug.buffer_open()
                && self.plug.panel().is_none(),
            "Open a connected reader first"
        );
        let session = session_key(&reader.data.summary);
        let projects = Projects::load(config)?;
        let workspace = projects.owner(&session).to_string();
        ensure!(
            self.workspace.as_ref().is_none_or(|w| w == &workspace),
            "Reader workspace changed"
        );
        projects.granted_sessions(&workspace)?;
        Ok(Scope {
            address: reader.key.clone(),
            session,
            workspace,
            directory: config.directory.clone(),
        })
    }

    pub(super) fn revoke_reader(&mut self, name: &str) -> Result<()> {
        let state = &mut self.plug.conversation;
        ensure!(
            state
                .grant
                .as_ref()
                .is_some_and(|g| name.is_empty() || name == g.source.name),
            "No matching reader grant"
        );
        state.clear();
        self.notice = "Reader text access revoked".into();
        Ok(())
    }

    pub(super) async fn reader_review_key(
        &mut self,
        key: KeyEvent,
        api: &Api<'_>,
        config: &Config,
    ) -> Result<()> {
        let Some(dialog) = &mut self.plug.conversation.dialog else {
            return Ok(());
        };
        match key.code {
            Key::Esc | Key::Char('n' | 'q') => self.plug.conversation.dialog = None,
            Key::Down | Key::Char('j') => dialog.offset = dialog.offset.saturating_add(1),
            Key::Up | Key::Char('k') => dialog.offset = dialog.offset.saturating_sub(1),
            Key::Home => dialog.offset = 0,
            Key::End => dialog.offset = usize::MAX,
            Key::Char('y')
                if dialog.ready && key.kind == KeyEventKind::Press && key.modifiers.is_empty() =>
            {
                let dialog = self.plug.conversation.dialog.take().unwrap();
                let Screen::Thread(reader) = &mut self.screen else {
                    anyhow::bail!("Reader closed")
                };
                reader.refresh(api, false).await?;
                ensure!(
                    self.reader_scope(config)? == dialog.scope,
                    "Reader scope changed"
                );
                self.plug.conversation.clear();
                self.plug.conversation.grant =
                    Some(Grant::new(dialog.review.unwrap(), dialog.scope));
                self.notice = "Reader text enabled · :Plug unreader to revoke".into();
            }
            _ => {}
        }
        Ok(())
    }
}

impl Client {
    pub(super) fn review_reader(
        &self,
        app: &mut ClientWindow,
        config: &Config,
        name: &str,
    ) -> Result<()> {
        let Some(Ok(choice)) = &self.registry.reader else {
            anyhow::bail!("Reader unavailable")
        };
        ensure!(
            self.reloading.is_none()
                && choice.plugin == name
                && name != crate::plugins::BUNDLED_READER_ID,
            "Use :Plug reader <selected plugin> with a custom reader"
        );
        let scope = app.reader_scope(config)?;
        let (tx, source) = mpsc::channel();
        self.send(Job::Reader(
            app.plug.route(),
            Box::new(bridge::Job::Review(tx)),
        ))?;
        app.plug.conversation.dialog = Some(Dialog {
            scope,
            source,
            review: None,
            failed: false,
            ready: false,
            offset: 0,
        });
        Ok(())
    }

    pub(super) fn check_readers(&self, tabs: &mut Tabs, config: &Config) {
        let active = tabs.panes().active().plug.id;
        for pane in tabs.all().flat_map(|panes| &mut panes.items) {
            let app = &mut pane.app;
            let state = &app.plug.conversation;
            let Some(mount) = state.mount else { continue };
            let scope = state
                .grant
                .as_ref()
                .map(|g| &g.scope)
                .or_else(|| state.dialog.as_ref().map(|d| &d.scope));
            if !matches!(&app.screen, Screen::Thread(r) if mount == (r.instance,self.registry.generation))
                || (scope.is_some()
                    && (active != app.plug.id
                        || self.reloading.is_some()
                        || app.reader_scope(config).ok().as_ref() != scope
                        || state.grant.as_ref().is_some_and(|g| !g.active())))
            {
                app.end_reader_access();
                app.plug.conversation = State::default();
            }
        }
    }
}

impl Conversation {
    pub(super) fn reader_entries(&self, granted: bool) -> Vec<bridge::Entry> {
        self.handles
            .iter()
            .filter(|h| h.kind != "private")
            .map(|h| bridge::Entry {
                id: h.id.clone(),
                kind: h.kind,
                text: granted.then(|| h.text.clone()).flatten(),
            })
            .collect()
    }

    /// Tab can change the selected request without a new daemon revision.
    /// Only expose an ID from the same public entry list as this render.
    fn reader_target(&self) -> Option<String> {
        let summary = &self.summary;
        let index = if let Some(selected) = &summary.pending_request {
            self.entries.iter().rposition(|e| matches!(e, Entry::Request(request)
                if request.turn_id == selected.turn_id && request.id == selected.id && request.kind == selected.kind))?
        } else if summary.status == Status::ReadyForReview {
            let selected = summary.result_id?;
            self.entries
                .iter()
                .rposition(|e| matches!(e, Entry::Result {id,..} if *id == selected))?
        } else {
            return None;
        };
        Some(self.handles.get(index)?.id.clone())
    }
}

impl Pane {
    pub(in crate::ui::client) fn loading_reader(&self) -> bool {
        self.conversation.pending.is_some() && self.conversation.layout.is_none() && !self.overlay()
    }

    pub(in crate::ui::client) fn reader_layout(
        &mut self,
        plugins: &Client,
        reader: &Reader,
        (width, height): (usize, usize),
    ) -> Result<Option<&ReaderLayout>, String> {
        if plugins.clean {
            return Ok(None);
        }
        let route = self.route();
        let state = &mut self.conversation;
        let mount = (reader.instance, route.generation);
        if state.mount != Some(mount) {
            state.clear();
            state.mount = Some(mount);
        }
        match &self.registry.reader {
            Some(Ok(_)) => {}
            Some(Err(message)) => {
                state.clear();
                return Err(message.clone());
            }
            None => return Err("Reader unavailable".into()),
        }
        if state.grant.as_ref().is_some_and(|g| !g.active()) {
            state.clear();
        }
        let data = &reader.data;
        let scroll = reader.view.scroll_anchor();
        let anchor = scroll
            .and_then(|(i, _)| data.handles.get(i))
            .filter(|h| h.kind != "private");
        let view = View {
            address: reader.key.clone(),
            revision: data.version.to_string(),
            width,
            height,
            following: scroll.is_none(),
            anchor: anchor.map(|h| h.id.clone()),
            line: scroll.filter(|_| anchor.is_some()).map_or(0, |(_, l)| l),
            review: data.summary.status == Status::ReadyForReview,
            pending: public_request_kind(&data.summary),
            target: data.reader_target(),
        };
        state.receive(&view);
        if state.pending.is_none() && state.view.as_ref() != Some(&view) {
            let entries = data.reader_entries(state.grant.is_some());
            let (tx, rx) = mpsc::channel();
            let job = bridge::Job::Render(view.clone(), entries, state.grant.clone(), tx);
            plugins
                .send(Job::Reader(route, Box::new(job)))
                .map_err(|e| e.to_string())?;
            state.view = Some(view);
            state.pending = Some(rx);
        }
        match &state.layout {
            Some(Ok(layout)) => Ok(Some(layout)),
            Some(Err(message)) => Err(message.to_string()),
            None => Err("Loading reader…".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::thread::Region;
    #[test]
    fn refresh_discards_a_late_layout_and_clears_previous_decision_labels() {
        let mut view = View {
            address: "devbox/thread".into(),
            revision: "r2".into(),
            width: 60,
            height: 24,
            following: true,
            anchor: None,
            line: 0,
            pending: None,
            target: None,
            review: true,
        };
        let (tx, rx) = mpsc::channel();
        let layout = |label: &str| ReaderLayout {
            above: vec![Region::Text(label.into())],
            below: vec![Region::Status],
        };
        let mut state = State::default();
        state.layout = Some(Ok(layout("r1")));
        state.view = Some(view.clone());
        state.pending = Some(rx);
        view.revision = "r3".into();
        state.receive(&view);
        tx.send(Ok(layout("r2"))).unwrap();
        state.receive(&view);
        let rendered = state.layout.as_ref().unwrap().as_ref().unwrap();
        assert!(matches!(rendered.above.as_slice(), [Region::Text(label)] if label.is_empty()));
        assert!(matches!(rendered.below.as_slice(), [Region::Status]));
        assert!(state.pending.is_none());
    }
}
