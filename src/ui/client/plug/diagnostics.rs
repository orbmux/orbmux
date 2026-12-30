//! A pane-local snapshot. Neither inspection nor scrolling invokes Lua. Only
//! Enter on an inspected registration can request a fresh source check.
use super::*;
use crate::plugins::runtime::{
    Location, Message,
    inspect::{Entry, Snapshot},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::mpsc::TryRecvError,
};

type Jump = (PathBuf, usize);
const STALE: &str = "Source unavailable · reload and run :Inspect again";

struct Focus {
    title: String,
    owner: String,
    grants: Vec<String>,
    host: Vec<String>,
    prefixes: Vec<(String, String)>,
}

impl Focus {
    fn capture(app: &ClientWindow, title: String) -> Self {
        let state = &app.plug;
        let info = &state.registry;
        let mut grants = vec![];
        for (owner, access) in &info.previews {
            if access.granted() {
                grants.push(format!("{owner} previews"));
            }
        }
        if let Some(owner) = state.conversation.granted_owner() {
            grants.push(format!("{owner} reader"));
        }
        for (owner, permissions) in state.private.permissions() {
            for (granted, right) in [
                (permissions.read, "read"),
                (permissions.edit, "edit"),
                (permissions.submit, "submit"),
            ] {
                if granted {
                    grants.push(format!("{owner} draft.{right}"));
                }
            }
        }
        grants.sort();
        let mut host = Vec::new();
        let mut prefixes = Vec::new();
        let settings = &app.settings;
        if settings.prefix != "None" || settings.prefix2 != "None" {
            let layout = info.layout.as_ref();
            let chords: BTreeSet<_> = info
                .keys
                .keys()
                .chain(info.tabs.keys.keys())
                .chain(layout.into_iter().flat_map(|l| l.keys.keys()))
                .collect();
            for lhs in chords {
                let key = lhs.trim_start_matches("<prefix>");
                let sequence = settings.sequence(if key == " " { "Space" } else { key });
                if let Some(action) = terminal::reserved(settings, lhs) {
                    host.push(format!("{sequence} · host {action}"));
                } else if let Some(tab) = info.tabs.keys.get(lhs) {
                    host.push(format!("{sequence} · tab {tab:?}"));
                } else if let Some(window) = layout.and_then(|l| l.keys.get(lhs)) {
                    host.push(format!("{sequence} · window {window:?}"));
                } else if state.plugin_chords_enabled() {
                    prefixes.push((lhs.clone(), sequence));
                }
            }
        }
        let role = if app.composer().is_some() {
            info.composer.as_ref()
        } else if matches!(app.screen, Screen::Thread(_)) {
            info.reader.as_ref()
        } else {
            if state.uses_rows() && !state.overlay() {
                host.extend(app.panel_help());
            }
            None
        };
        let owner = role
            .and_then(|r| r.as_ref().ok())
            .map_or_else(|| "host".to_owned(), |d| d.plugin.clone());
        Self {
            title,
            owner,
            grants,
            host,
            prefixes,
        }
    }
}

struct Pending {
    focus: Focus,
    rx: mpsc::Receiver<Snapshot>,
}

#[derive(Default)]
pub(super) struct Overlay {
    title: Option<String>,
    context: String,
    rows: Vec<String>,
    locations: BTreeMap<usize, Location>,
    messages: Vec<String>,
    report_heading: Option<String>,
    wrapped_width: Option<usize>,
    selected: usize,
    notice: String,
    pending: Option<Pending>,
    route: Option<Route>,
    checking: Option<mpsc::Receiver<Result<Jump>>>,
}

fn text(label: String) -> Entry {
    Entry {
        label,
        location: None,
    }
}

impl Overlay {
    pub(super) fn playground_health(registry: &Registry, owner: &str) -> Self {
        // Only the explicit playground entry and its dependencies are in scope.
        let mut lines = vec![format!("{owner} · local playground · profile skipped")];
        lines.extend(manager::tools());
        lines.extend(registry.diagnostics.iter().cloned());
        lines.extend(manager_view::registrations(registry));
        Self {
            report_heading: Some("Health · Playground".into()),
            messages: vec![lines.join("\n")],
            ..Self::default()
        }
    }

    pub(super) fn messages(rows: Vec<Message>, filter: command_line::MessageFilter) -> Self {
        let messages = rows
            .into_iter()
            .filter(|row| filter.matches(row))
            .map(|m| format!("{} · {} · {}\n{}", m.level, m.owner, m.source, m.text))
            .collect();
        Self {
            messages,
            ..Self::default()
        }
    }

    fn populate(&mut self, focus: Focus, mut data: Snapshot) {
        let owner = data.owner.unwrap_or(focus.owner);
        self.title = Some(focus.title);
        self.context = format!("Owner {owner}");
        if let Some(buffer) = data.buffer {
            self.context.push_str(&format!(" · Buffer {buffer}"));
        }
        let mut rows = data.local;
        for (lhs, sequence) in focus.prefixes {
            if let Some(mut item) = data.keys.remove(&lhs) {
                item.label = format!("{sequence} · {}", item.label);
                rows.push(item);
            }
        }
        rows.extend(focus.host.into_iter().map(text));
        if focus.grants.is_empty() {
            self.context.push_str(" · No grants");
        } else {
            rows.extend(
                focus
                    .grants
                    .into_iter()
                    .map(|g| text(format!("Grant · {g}"))),
            );
        }
        rows.extend(data.handlers);
        for Entry {
            mut label,
            location,
        } in rows
        {
            if let Some(location) = location {
                label.push_str(" · ");
                label.push_str(&location.label);
                self.locations.insert(self.rows.len(), location);
            }
            self.rows.push(label);
        }
    }

    pub(super) fn playground(snapshot: Snapshot, owner: String) -> Self {
        let mut overlay = Self::default();
        overlay.populate(
            Focus {
                title: "Playground".into(),
                owner,
                grants: vec![],
                host: vec![],
                prefixes: vec![],
            },
            snapshot,
        );
        overlay
    }

    pub(super) fn key(&mut self, key: KeyEvent, client: Option<&Client>) -> Result<bool> {
        if query::cancel(key) || key.code == Key::Char('q') {
            return Ok(true);
        }
        if self.checking.is_some() || self.pending.is_some() {
            return Ok(false);
        }
        self.notice.clear();
        let last = self.rows.len().saturating_sub(1);
        match key.code {
            Key::Char('j') | Key::Down => self.selected = (self.selected + 1).min(last),
            Key::Char('k') | Key::Up => self.selected = self.selected.saturating_sub(1),
            Key::PageDown => self.selected = (self.selected + 10).min(last),
            Key::PageUp => self.selected = self.selected.saturating_sub(10),
            Key::Home | Key::Char('g') => self.selected = 0,
            Key::End | Key::Char('G') => self.selected = last,
            Key::Enter
                if self.title.is_some()
                    && key.modifiers.is_empty()
                    && key.kind == KeyEventKind::Press =>
            {
                if let (Some(client), Some(route), Some(location)) =
                    (client, self.route, self.locations.get(&self.selected))
                {
                    let (tx, rx) = mpsc::channel();
                    client.send(Job::VerifyLocation(route, Box::new(location.clone()), tx))?;
                    self.checking = Some(rx);
                } else {
                    self.notice = if client.is_none() {
                        "Editor unavailable in playground"
                    } else {
                        "No source for this row"
                    }
                    .into();
                }
            }
            _ => {}
        }
        Ok(false)
    }

    pub(super) fn frame(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        if let Some(pending) = self.pending.take() {
            match pending.rx.try_recv() {
                Ok(data) => self.populate(pending.focus, data),
                Err(TryRecvError::Disconnected) => {
                    self.notice = STALE.into();
                }
                Err(TryRecvError::Empty) => {
                    self.pending = Some(pending);
                    return (vec![clip("Loading registrations…", w)], None);
                }
            }
        }
        let Some(title) = &self.title else {
            return self.message_frame(w, h, theme);
        };
        let headers = [format!("Inspect · {title} · {w}×{h}"), self.context.clone()];
        let mut details = vec![];
        if !self.notice.is_empty() {
            details.extend(layout::wrap(&self.notice, w));
        } else if let Some(selected) = self.rows.get(self.selected)
            && selected.width() + 2 > w
        {
            details.extend(layout::wrap(selected, w));
        }
        details.truncate(h.saturating_sub(headers.len() + 3));
        let keys = if self.route.is_some() {
            &["j/k select", "Enter source", "Esc close"][..]
        } else {
            &["j/k select", "Esc close"][..]
        };
        (
            layout::chooser(
                &headers,
                &self.rows,
                self.selected,
                &details,
                keys,
                (w, h),
                theme,
            ),
            None,
        )
    }

    fn message_frame(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        if self.wrapped_width != Some(w) {
            self.rows.clear();
            for entry in &self.messages {
                let mut lines = layout::wrap(entry, w);
                if let Some(first) = lines.first_mut() {
                    *first = layout::muted(first);
                }
                self.rows.extend(lines);
            }
            if self.messages.is_empty() {
                self.rows.push(clip("No matching messages", w));
            }
            self.wrapped_width = Some(w);
        }
        let room = h.saturating_sub(2);
        self.selected = self.selected.min(self.rows.len().saturating_sub(room));
        let heading = self
            .report_heading
            .clone()
            .unwrap_or_else(|| format!("Messages · {}", self.messages.len()));
        let mut lines = vec![layout::paint(&clip(&heading, w), theme.active_label.bold())];
        lines.extend(self.rows.iter().skip(self.selected).take(room).cloned());
        lines.resize(h.saturating_sub(1), String::new());
        if h > 0 {
            lines.push(layout::muted(&clip("j/k scroll   Esc close", w)));
        }
        (lines, None)
    }
}

impl Client {
    pub(super) fn inspect(&self, tabs: &mut Tabs) -> Result<()> {
        let tab = tabs.name().to_owned();
        let panes = tabs.panes();
        let number = panes.focus + 1;
        let name = panes.items[panes.focus]
            .name
            .clone()
            .unwrap_or_else(|| number.to_string());
        let app = panes.active();
        app.notice.clear();
        let state = &app.plug;
        let panel = if state.buffer_open() {
            state.buffer.as_ref().and_then(|b| b.panel)
        } else if let Some(panel) = state.panel() {
            Some(panel.id)
        } else if matches!(app.screen, Screen::Home) && state.panels().is_some() {
            state.covered_panel()
        } else {
            None
        };
        let route = state.route();
        let focus = Focus::capture(app, format!("Tab {tab} · Window {name}"));
        let (tx, rx) = mpsc::channel();
        self.send(Job::Inspect(route, panel, tx))?;
        app.plug.diagnostics = Some(Overlay {
            title: Some(focus.title.clone()),
            route: Some(route),
            pending: Some(Pending { focus, rx }),
            ..Default::default()
        });
        Ok(())
    }
}

impl Pane {
    pub(in crate::ui::client) fn take_source_jump(&mut self) -> Option<Jump> {
        let route = self.route();
        let view = self.diagnostics.as_mut()?;
        let result = view.checking.as_ref()?.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return None;
        }
        view.checking = None;
        if view.route == Some(route)
            && let Ok(verified) = result
        {
            match verified {
                Ok(target) => return Some(target),
                Err(error) => {
                    view.notice = error.to_string();
                    return None;
                }
            }
        }
        view.notice = STALE.into();
        None
    }

    pub(in crate::ui::client) fn finish_source_jump(&mut self, ok: bool) {
        if let Some(view) = &mut self.diagnostics {
            view.notice = if ok {
                "Returned from editor"
            } else {
                "Editor failed · check EDITOR or VISUAL"
            }
            .into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_history_can_scroll_to_the_end_of_a_long_message_and_resize() {
        let mut view = Overlay::messages(
            vec![Message {
                owner: "test".into(),
                source: "plugin/main.lua:12".into(),
                level: "info".into(),
                text: format!("{} last word", "long ".repeat(80)),
            }],
            command_line::MessageFilter::default(),
        );
        view.frame(25, 7, Theme::default());
        view.key(KeyEvent::new(Key::End, KeyModifiers::NONE), None)
            .unwrap();
        let frame = view.frame(25, 7, Theme::default()).0.join("\n");
        assert!(frame.contains("last word"), "{frame}");
        let resized = view.frame(100, 8, Theme::default()).0.join("\n");
        assert!(resized.contains("last word"), "{resized}");
    }
}
