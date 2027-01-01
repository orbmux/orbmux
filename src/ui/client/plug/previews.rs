//! Consent belongs to the loaded instance. Excerpts belong to one visible
//! panel and never enter the pane's ordinary metadata or event stream.
use super::*;
use crate::{
    plugins::runtime::Access,
    protocol::excerpts::{self, Excerpts},
};
use futures_util::{StreamExt, stream};
use tokio::task::JoinHandle;

pub(super) struct Consent {
    pub name: String,
    pub access: Access,
    offset: usize,
    ready: bool,
}

impl Consent {
    pub fn new(registry: &Registry, name: &str) -> Result<Self> {
        ensure!(!name.is_empty(), "Use :Plug previews <loaded plugin>");
        let access = registry
            .previews
            .get(name)
            .ok_or_else(|| anyhow::anyhow!("Run a command from this plugin first"))?;
        ensure!(!access.retired(), "Plugin unloaded · :Plug reload");
        ensure!(!access.granted(), "Already enabled · :Plug revoke {name}");
        Ok(Self {
            name: name.into(),
            access: access.clone(),
            offset: 0,
            ready: false,
        })
    }

    pub fn confirm(&mut self, key: KeyEvent) -> bool {
        match key.code {
            Key::Down | Key::Char('j') => self.offset += 1,
            Key::Up | Key::Char('k') => self.offset = self.offset.saturating_sub(1),
            Key::Home => self.offset = 0,
            Key::End => self.offset = usize::MAX,
            Key::Char('y') => {
                return self.ready && key.kind == KeyEventKind::Press && key.modifiers.is_empty();
            }
            _ => {}
        }
        false
    }

    pub fn frame(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        let body = layout::wrap(
            &format!(
                "Allow conversation excerpts for {}?\n{}\n\n\
                 Its pickers and live views can read up to 256 characters each from the last sent prompt and completed agent message.\n\n\
                 Access covers online threads visible in the invoking pane across all workspaces in this client. The plugin can remember excerpts until unloaded. Drafts stay private.\n\n\
                 Reload or exit to reset. To unload this plugin use :Plug revoke {}",
                self.name, self.access.source, self.name
            ),
            w,
        );
        let room = h.saturating_sub(1);
        let end = body.len().saturating_sub(room);
        self.offset = self.offset.min(end);
        self.ready = self.offset == end && room > 0 && w >= 12;
        let mut lines: Vec<_> = body.into_iter().skip(self.offset).take(room).collect();
        let hint = if self.ready {
            "y allow   Esc deny"
        } else {
            "j/k scroll   Esc deny"
        };
        if h > 0 {
            lines.resize(room, String::new());
            lines.push(layout::paint(&clip(hint, w), theme.active_label.bold()));
        }
        (lines, None)
    }
}

impl Client {
    pub(super) fn revoke(&self, tabs: &mut Tabs, name: &str) -> Result<()> {
        ensure!(
            self.registry.previews.get(name).is_some_and(Access::revoke),
            "No preview access for this plugin"
        );
        // Revoke synchronously. A full queue already guarantees the worker
        // will check retired instances before the next job.
        let _ = self.send(Job::Reap);
        for pane in tabs.all().flat_map(|panes| &mut panes.items) {
            pane.app.retire_plugin(name);
        }
        tabs.panes().active().notice =
            format!("Revoked · {name} unloaded · :Plug reload to use again");
        Ok(())
    }
}

impl ClientWindow {
    // A failed dashboard replacement can keep the generation alive even
    // though other owners have lost their callbacks and preview grants.
    pub(super) fn retire_plugin(&mut self, name: &str) {
        let state = &mut self.plug;
        let owns_buffer = state.buffer.as_ref().is_some_and(|b| b.owner == name);
        let owns_panel = state.panel.as_ref().is_some_and(|p| p.owner == name);
        if owns_panel || owns_buffer || state.invoking.as_deref() == Some(name) {
            state.revision += 1;
            state.invoking = None;
            state.previews = None;
            self.notice.clear();
        }
        if owns_panel {
            state.panel = None;
        }
        if state.owns_home(name) {
            self.list = None;
            state.reset_dashboard();
            state.root = Root::Failed(format!("Dashboard {name} unloaded"));
        }
        if let Some(window) = state.buffer.as_mut().filter(|b| b.owner == name) {
            window.detach();
        }
        if state.registry.statusline.as_deref() == Some(name) {
            state.statusline.reload();
        }
        if state.consent.as_ref().is_some_and(|c| c.name == name) {
            state.consent = None;
        }
    }
}

pub(super) struct Snapshot {
    pub(super) panel: u64,
    rows: Vec<Summary>,
    next: Instant,
    pending: Option<JoinHandle<Vec<Summary>>>,
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Snapshot {
    pub(super) fn cancel(&mut self) {
        if let Some(job) = self.pending.take() {
            job.abort();
        }
        self.next = Instant::now();
    }

    // Keep an excerpt-only match selected while the same thread is renamed
    // or reordered. A new session, scope or connection gets no old text.
    pub fn reconcile(&mut self, visible: &[Summary]) {
        self.cancel();
        let mut previous: HashMap<_, _> = self
            .rows
            .drain(..)
            .filter(|r| r.online)
            .map(|r| (r.address(), r))
            .collect();
        self.rows.extend(visible.iter().cloned().map(|mut row| {
            if row.online
                && let Some(old) = previous.remove(&row.address())
                && old.session_host == row.session_host
                && old.session_id == row.session_id
                && old.workspace_name == row.workspace_name
            {
                row.last_user_message = old.last_user_message;
                row.last_agent_message = old.last_agent_message;
            }
            row
        }));
    }
}

pub(super) fn rows<'a>(
    preview: &'a Option<Snapshot>,
    panel: u64,
    visible: &'a [Summary],
) -> &'a [Summary] {
    preview
        .as_ref()
        .filter(|p| p.panel == panel)
        .map_or(visible, |p| &p.rows)
}

impl Pane {
    fn preview_panel(&self) -> Option<u64> {
        let (id, name) = if let Some(panel) = &self.panel {
            if panel.picker.as_ref()?.kind == PickerKind::Tab {
                return None;
            }
            (panel.id, &panel.owner)
        } else {
            let window = self.buffer.as_ref()?;
            if !window.regions.as_ref()?.live {
                return None;
            }
            (window.panel?, &window.owner)
        };
        self.registry.previews.get(name)?.granted().then_some(id)
    }

    pub(super) async fn poll_previews(&mut self, api: &Api<'_>) {
        let Some(panel) = self.preview_panel() else {
            self.previews = None;
            return;
        };
        if self.previews.as_ref().is_none_or(|s| s.panel != panel) {
            self.previews = Some(Snapshot {
                panel,
                rows: self.visible.clone(),
                next: Instant::now(),
                pending: None,
            });
        }
        let suspended = !self.buffer_open() && self.panel().is_none();
        let snapshot = self.previews.as_mut().unwrap();
        if suspended {
            snapshot.cancel();
            return;
        }
        if snapshot.pending.as_ref().is_some_and(|j| j.is_finished()) {
            let rows = snapshot
                .pending
                .take()
                .unwrap()
                .await
                .unwrap_or_else(|_| self.visible.clone());
            if rows != snapshot.rows {
                snapshot.rows = rows;
                if let Some(regions) = self.buffer.as_mut().and_then(|b| b.regions.as_mut()) {
                    regions.changed(&snapshot.rows);
                }
                if let Some(p) = &mut self.panel
                    && let Some(picker) = &mut p.picker
                {
                    picker.rows.clear();
                    self.revision += 1;
                    p.pending = true;
                }
            }
        }
        if snapshot.pending.is_none() && Instant::now() >= snapshot.next {
            snapshot.next = Instant::now() + REFRESH;
            snapshot.pending = Some(tokio::spawn(fetch(api.background(), self.visible.clone())));
        }
    }
}

// Pull only the invoking pane's online rows. Old servers and unavailable
// hosts give metadata-only results. No response bodies go into diagnostics.
async fn fetch(api: Api<'static>, rows: Vec<Summary>) -> Vec<Summary> {
    let calls = rows.into_iter().map(|mut row| {
        let request = api
            .get(excerpts::PATH)
            .query(&[
                ("thread", row.address()),
                (
                    "session",
                    format!("{}/{}", row.session_host, row.session_id),
                ),
            ])
            .timeout(Duration::from_secs(2));
        async move {
            if row.online
                && let Ok(reply) = api::json::<Excerpts>(request).await
                && row.execution_host == reply.execution_host
                && row.thread_id == reply.thread_id
                && row.session_host == reply.session_host
                && row.session_id == reply.session_id
            {
                row.last_user_message = reply.last_user_message.as_deref().and_then(excerpts::tail);
                row.last_agent_message =
                    reply.last_agent_message.as_deref().and_then(excerpts::tail);
            }
            row
        }
    });
    stream::iter(calls).buffered(4).collect().await
}
