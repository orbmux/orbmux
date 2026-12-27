//! Closing a pane drops its cursor and callback route. The client keeps
//! the document until explicit discard or exit.
use super::{
    Api, Axis, Client, ClientWindow, Config, Frame, Job, Key, KeyEvent, Panes, Rect, Source, Theme,
    layout, native, panes::SplitOrigin, terminal,
};
use crate::{
    editor::vim::{self, Document, Mode},
    plugins::{
        config::Placement,
        runtime::{BufferKey, BufferSpec, attachment},
    },
};
use anyhow::{Result, ensure};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    rc::{Rc, Weak},
};

use crate::plugins::runtime::reload::MAX_DOCUMENTS;

#[derive(Default)]
pub(super) struct Store(Vec<Entry>);

struct Entry {
    owner: String,
    source: Source,
    name: String,
    editable: bool,
    doc: Rc<RefCell<Document>>,
}

impl Entry {
    fn title(&self) -> String {
        format!("{} · {}", self.name, self.owner)
    }

    fn window(&self) -> Window {
        Window {
            owner: self.owner.clone(),
            size: (0, 0),
            title: self.title(),
            doc: self.doc.clone(),
            view: self.doc.borrow_mut().open(),
            viewport: native::Viewport::default(),
            editable: self.editable,
            panel: None,
            renderer: None,
            regions: None,
            reader: None,
            popup: false,
            return_to: None,
            mappings: BTreeMap::new(),
        }
    }
}

impl Store {
    pub(super) fn documents(&self) -> HashSet<attachment::Document> {
        self.0
            .iter()
            .map(|e| (e.owner.clone(), e.source.clone(), e.name.clone()))
            .collect()
    }

    // Two windows may open the same document. Check the available space for
    // the whole layout before switching away from the previous page.
    pub(super) fn fits(&self, documents: &[attachment::Document]) -> bool {
        let current = self.0.iter().map(|e| (&e.owner, &e.source, &e.name));
        let requested = documents
            .iter()
            .map(|(owner, source, name)| (owner, source, name));
        current.chain(requested).collect::<HashSet<_>>().len() <= MAX_DOCUMENTS
    }

    pub(super) fn open(&mut self, panel: u64, spec: BufferSpec) -> Result<Window> {
        let entry = if let Some(entry) = self
            .0
            .iter_mut()
            .find(|e| e.owner == spec.owner && e.source == spec.source && e.name == spec.name)
        {
            entry.editable = spec.editable;
            entry
        } else {
            ensure!(
                self.0.len() < MAX_DOCUMENTS,
                "Buffer limit reached · discard closed notes in :Plug buffers"
            );
            self.0.push(Entry {
                owner: spec.owner,
                source: spec.source,
                name: spec.name,
                editable: spec.editable,
                doc: Rc::new(RefCell::new(Document::new(spec.text))),
            });
            self.0.last().unwrap()
        };
        let mut window = entry.window();
        window.panel = Some(panel);
        window.renderer = spec.render.then(Box::default);
        window.regions = spec
            .regions
            .then(|| Box::new(super::regions::Regions::new(spec.threads, spec.filter)));
        window.mappings = spec.mappings;
        Ok(window)
    }
}

pub(super) struct Window {
    pub(super) size: (usize, usize),
    pub(super) owner: String,
    title: String,
    doc: Rc<RefCell<Document>>,
    view: u64,
    viewport: native::Viewport,
    editable: bool,
    pub panel: Option<u64>,
    pub(super) popup: bool,
    pub(super) return_to: Option<SplitOrigin>,
    pub(super) renderer: Option<Box<super::canvas::Renderer>>,
    pub(super) regions: Option<Box<super::regions::Regions>>,
    pub(super) reader: Option<Box<super::reader::Origin>>,
    pub(super) mappings: BTreeMap<char, String>,
}

impl super::Pane {
    pub(in crate::ui::client) fn filtering(&self) -> bool {
        self.buffer_open()
            && self
                .buffer
                .as_ref()
                .and_then(|b| b.regions.as_ref())
                .is_some_and(|r| r.prompt.is_some())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.doc.borrow_mut().close(self.view);
    }
}

impl Window {
    pub(super) fn document_revision(&self) -> Option<(u64, u64)> {
        if !self.editable {
            return None;
        }
        Some((self.panel?, self.doc.borrow().buffer().revision()))
    }

    // Keep an editor across a layout reload only when it is still the exact
    // same document. The new generation supplies all callbacks and mappings.
    pub(super) fn restore_view(&mut self, old: &mut Self) {
        let same_document = self.editable == old.editable && Rc::ptr_eq(&self.doc, &old.doc);
        if same_document {
            std::mem::swap(&mut self.view, &mut old.view);
            std::mem::swap(&mut self.viewport, &mut old.viewport);
        }
        if let (Some(next), Some(previous)) = (&mut self.regions, &mut old.regions) {
            next.restore_view(previous, same_document);
        }
    }

    pub fn detach(&mut self) {
        self.panel = None;
        self.renderer = None;
        self.regions = None;
        self.mappings.clear();
    }

    pub fn frame(
        &mut self,
        notice: &str,
        w: usize,
        h: usize,
        palette: super::canvas::Palette<'_>,
        exit_hint: &str,
    ) -> Frame {
        let mut frame = self.content(notice, w, h, palette, exit_hint);
        // Keep the prompt usable while a resize or failed draw hides the layout.
        if w > 0
            && let Some(prompt) = self.regions.as_ref().and_then(|r| r.prompt.as_ref())
            && let Some(line) = frame.0.last_mut()
        {
            let (input, col) =
                super::picker::input("/", &prompt.text, prompt.cursor, w, palette.theme);
            *line = input;
            frame.1 = Some((frame.0.len() - 1, col));
        }
        frame
    }

    fn content(
        &mut self,
        notice: &str,
        w: usize,
        h: usize,
        palette: super::canvas::Palette<'_>,
        exit_hint: &str,
    ) -> Frame {
        let theme = palette.theme;
        let doc = self.doc.borrow();
        let view = doc.view(self.view);
        let rendered = self.renderer.as_ref().and_then(|r| r.result.as_ref());
        let hint = if !notice.is_empty() {
            notice.to_owned()
        } else if self.regions.as_ref().is_some_and(|r| r.opening.is_some()) {
            format!("Opening thread · {exit_hint}")
        } else if let Some(error) = self.regions.as_ref().and_then(|r| r.error.as_ref()) {
            format!("{exit_hint} · {error}")
        } else if let Some(Err(error)) = rendered {
            format!("Render error · {error}")
        } else if view.mode() != Mode::Normal {
            "Esc Normal".into()
        } else {
            let mut keys = exit_hint.to_owned();
            if let Some(regions) = self.regions.as_ref().filter(|r| r.live) {
                keys.push_str(" · Enter open");
                if let Some(query) = &regions.query {
                    keys.push_str(" · /");
                    keys.push_str(if query.is_empty() { " filter" } else { query });
                }
            } else if !self.editable {
                keys.push_str(" · read only");
            } else if self.panel.is_none() {
                keys.push_str(" · detached");
            }
            for (key, desc) in &self.mappings {
                if keys.len() >= w {
                    break;
                }
                keys.push_str(&format!(" · {key} {desc}"));
            }
            keys
        };
        if let Some(regions) = &mut self.regions {
            if let Some((layout, scroll)) = regions.visible() {
                let (mut lines, cursor) = super::canvas::compose_regions(layout, scroll, palette);
                if h > layout.height {
                    lines.push(native::Viewport::footer(view, w, theme, &hint));
                }
                return (lines, cursor);
            }
            // Avoid flashing the fallback document during a resize.
            if regions.error.is_none() {
                return (vec![String::new(); h], None);
            }
        }
        if let Some(Ok(canvas)) = rendered {
            let rect = &canvas.buffer;
            let editor = self
                .viewport
                .content(doc.buffer(), view, rect.width, rect.height, true);
            let (mut lines, cursor) = super::canvas::compose(canvas, editor, palette);
            if h > canvas.height {
                lines.push(native::Viewport::footer(view, w, theme, &hint));
            }
            return (lines, cursor);
        }
        self.viewport
            .draw(doc.buffer(), view, &self.title, (w, h), theme, &hint)
    }

    pub fn paste(&mut self, text: &str) -> Result<()> {
        if let Some(prompt) = self.regions.as_mut().and_then(|r| r.prompt.as_mut()) {
            prompt.insert(text);
            return Ok(());
        }
        ensure!(self.editable, "Read-only buffer");
        self.doc
            .borrow_mut()
            .input(self.view, vim::Key::Paste(text))
    }

    pub(super) fn key(&mut self, event: KeyEvent) -> Result<Action> {
        if let Some(regions) = &mut self.regions
            && regions.edit_filter(event)
        {
            return Ok(Action::Stay);
        }
        let Some(key) = native::vim_key(event) else {
            return Ok(Action::Stay);
        };
        let mut doc = self.doc.borrow_mut();
        let view = doc.view(self.view);
        if view.idle_normal()
            && let vim::Key::Char(c) = key
        {
            match c {
                'q' => return Ok(Action::Close),
                ':' => return Ok(Action::Command),
                '/' if self.regions.as_mut().is_some_and(|r| r.start_filter()) => {
                    return Ok(Action::Stay);
                }
                _ => {}
            }
            if let Some(panel) = self.panel
                && self.mappings.contains_key(&c)
            {
                if let Some(regions) = &mut self.regions {
                    regions.queue(c)?;
                    return Ok(Action::Stay);
                }
                let pos = view.caret().position;
                let line = doc.current_line(self.view);
                ensure!(line.len() <= BufferKey::MAX_LINE, "Line too large for Lua");
                return Ok(Action::Map(
                    panel,
                    BufferKey {
                        key: c,
                        revision: doc.buffer().revision(),
                        row: pos.line + 1,
                        column: pos.grapheme + 1,
                        line: line.to_string(),
                    },
                ));
            }
        }
        if self.regions.is_some() {
            return Ok(Action::Stay);
        }
        if !self.editable && !key.allowed_read_only() {
            doc.input(self.view, vim::Key::Escape)?;
            anyhow::bail!("Read-only buffer");
        }
        doc.input(self.view, key)?;
        Ok(Action::Stay)
    }

    pub fn apply(&self, revision: u64, replacement: &str) -> Result<()> {
        ensure!(self.editable, "Read-only buffer");
        self.doc
            .borrow_mut()
            .replace_line(self.view, revision, replacement)
    }
}

pub(super) enum Action {
    Stay,
    Close,
    Command,
    Map(u64, BufferKey),
}

impl Client {
    pub(super) async fn open_buffer(
        &mut self,
        panes: &mut Panes,
        api: &Api<'_>,
        config: &Config,
        area: Rect,
        panel: u64,
        spec: BufferSpec,
    ) {
        let placement = self
            .registry
            .placements
            .get(&spec.owner)
            .copied()
            .unwrap_or_default();
        let axis = match placement {
            Placement::Split => Some(Axis::Rows),
            Placement::Vsplit => Some(Axis::Columns),
            _ => None,
        };
        let app = panes.active();
        // The invocation advances the route revision. Reissue a thread
        // filter if its panel stays open beside the new view.
        app.plug.changed |= app.plug.panel.is_some();
        let mut window = match self.buffers.open(panel, spec) {
            Ok(window) => window,
            Err(error) => {
                let _ = self.send(Job::Close(panel));
                app.notice = error.to_string();
                return;
            }
        };
        window.popup = placement == Placement::Popup;
        let route = app.plug.route();
        if let Some(axis) = axis
            && app.native_reader.is_none()
            && terminal::has_prefix(&app.settings)
            && let Some(origin) = panes.split(axis, area, api, config).await
        {
            let destination = panes.active().plug.id;
            if self
                .send(Job::MoveBuffer(route, panel, destination))
                .is_ok()
            {
                window.return_to = Some(origin);
            } else {
                // A full worker queue leaves the callbacks at the origin.
                panes.dismiss_split(origin);
            }
        }
        self.show_buffer(panes.active(), window);
    }

    fn show_buffer(&self, app: &mut ClientWindow, mut window: Window) {
        // Reopening notes in the same temporary pane keeps its return path.
        if let Some(previous) = &app.plug.buffer {
            window.return_to = previous.return_to;
        }
        self.leave_panel(app);
        app.plug.buffer = Some(window);
        app.notice.clear();
    }

    pub(super) fn buffer_key(&self, panes: &mut Panes, key: KeyEvent) -> Result<bool> {
        let app = panes.active();
        app.notice.clear();
        let state = &mut app.plug;
        match state.buffer.as_mut().unwrap().key(key)? {
            Action::Stay => {}
            Action::Close if state.at_dashboard() => {
                if app.can_quit {
                    return Ok(false);
                }
                app.notice = app.home_exit_hint();
            }
            Action::Close => {
                let origin = state.buffer.as_ref().unwrap().return_to;
                self.leave_panel(app);
                if let Some(origin) = origin {
                    panes.dismiss_split(origin);
                }
            }
            Action::Command => {
                state.cancel_movement();
                state.line = Some(Default::default());
            }
            Action::Map(panel, input) => {
                state.revision += 1;
                let owner = state.buffer.as_ref().map(|w| w.owner.clone());
                self.send(app.foreground(super::DashboardInput::Buffer(panel, input)))?;
                app.plug.invoking = owner;
            }
        }
        Ok(true)
    }
}

#[derive(Default)]
pub(super) struct Browser {
    selected: usize,
    discard: Option<Weak<RefCell<Document>>>,
}

impl Browser {
    pub fn frame(&self, store: &Store, notice: &str, w: usize, h: usize, theme: Theme) -> Frame {
        let labels: Vec<_> = store.0.iter().map(Entry::title).collect();
        let mut details = Vec::new();
        if labels.is_empty() {
            details.push("No plugin buffers".into());
        } else if let Some(target) = &self.discard {
            if let Some(entry) = store
                .0
                .iter()
                .find(|e| target.ptr_eq(&Rc::downgrade(&e.doc)))
            {
                details.push(format!("Discard {}? [y/N]", entry.title()));
            }
        } else if !notice.is_empty() {
            details.push(notice.into());
        }
        // A replacement plugin may use the same command and buffer names.
        if let Some(entry) = store.0.get(self.selected) {
            details.push(match &entry.source {
                Source::Git(url) => url.clone(),
                Source::Script { source, path } => format!("{source}/{}", path.display()),
                Source::Bundled => crate::plugins::BUNDLED_DASHBOARD_ID.into(),
                Source::Local(path) | Source::Personal(path) => path.display().to_string(),
            });
        }
        (
            layout::chooser(
                &["Plugin buffers".into()],
                &labels,
                self.selected,
                &details,
                &["j/k select", "Enter open", "D discard", "q close"],
                (w, h),
                theme,
            ),
            None,
        )
    }
}

impl Client {
    pub(super) fn browse_buffers(&mut self, app: &mut ClientWindow, key: Key) {
        app.notice.clear();
        let browser = app.plug.browser.as_mut().unwrap();
        let entries = &mut self.buffers.0;
        if let Some(target) = browser.discard.take() {
            if matches!(key, Key::Char('y' | 'Y'))
                && let Some(i) = entries
                    .iter()
                    .position(|e| target.ptr_eq(&Rc::downgrade(&e.doc)))
            {
                if !entries[i].doc.borrow().is_open() {
                    entries.remove(i);
                    browser.selected = i.min(entries.len().saturating_sub(1));
                } else {
                    app.notice = "Close all views before discarding".into();
                }
            }
            return;
        }
        match key {
            Key::Esc | Key::Char('q') => app.plug.browser = None,
            Key::Up | Key::Char('k') => browser.selected = browser.selected.saturating_sub(1),
            Key::Down | Key::Char('j') => {
                browser.selected = (browser.selected + 1).min(entries.len().saturating_sub(1))
            }
            Key::Enter | Key::Char('D') => {
                let Some(entry) = entries.get(browser.selected) else {
                    return;
                };
                if key == Key::Enter {
                    let window = entry.window();
                    app.plug.browser = None;
                    self.show_buffer(app, window);
                } else if entry.doc.borrow().is_open() {
                    app.notice = "Close all views before discarding".into();
                } else {
                    browser.discard = Some(Rc::downgrade(&entry.doc));
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_keys_are_view_local_and_never_reach_the_editor() {
        use crossterm::event::KeyModifiers;
        let mut store = Store::default();
        let mut window = store
            .open(
                7,
                BufferSpec {
                    owner: "board".into(),
                    source: Source::Git("board.git".into()),
                    name: "board".into(),
                    editable: false,
                    render: false,
                    regions: true,
                    threads: false,
                    filter: false,
                    panels: None,
                    text: "notes".into(),
                    mappings: BTreeMap::from([('j', "down".into())]),
                },
            )
            .unwrap();
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        for code in [Key::Char('v'), Key::Char('i'), Key::Char('x'), Key::Enter] {
            assert!(matches!(window.key(key(code)), Ok(Action::Stay)));
        }
        assert!(matches!(
            window.key(KeyEvent::new(Key::Char('j'), KeyModifiers::CONTROL)),
            Ok(Action::Stay)
        ));
        assert!(window.paste("j").is_err());
        assert!(!window.regions.as_ref().unwrap().pending());
        assert!(matches!(window.key(key(Key::Char('j'))), Ok(Action::Stay)));
        assert!(window.regions.as_ref().unwrap().pending());
        assert!(matches!(
            window.key(key(Key::Char(':'))),
            Ok(Action::Command)
        ));
        assert!(matches!(window.key(key(Key::Char('q'))), Ok(Action::Close)));
        window.detach();
        assert!(window.regions.is_none());
        assert!(window.mappings.is_empty());
        assert_eq!(window.doc.borrow().buffer().text(), "notes");
        assert!(window.key(key(Key::Char('i'))).is_err());
    }

    #[test]
    fn replacing_the_source_keeps_both_documents_distinct_and_recoverable() {
        let mut store = Store::default();
        let notes = |url: &str| BufferSpec {
            owner: "scratch".into(),
            source: Source::Git(url.into()),
            name: "notes".into(),
            editable: true,
            render: false,
            regions: false,
            threads: false,
            filter: false,
            panels: None,
            text: String::new(),
            mappings: BTreeMap::new(),
        };
        let mut original = store.open(1, notes("first.git")).unwrap();
        original.paste("private").unwrap();
        drop(original);
        let replacement = store.open(2, notes("second.git")).unwrap();
        assert_eq!(replacement.doc.borrow().buffer().text(), "");
        let reopened = store.open(3, notes("first.git")).unwrap();
        assert_eq!(reopened.doc.borrow().buffer().text(), "private");
        let mut browser = Browser::default();
        for (index, source) in ["first.git", "second.git"].iter().enumerate() {
            browser.selected = index;
            let (lines, _) = browser.frame(&store, "", 50, 10, Theme::default());
            assert!(lines.join("\n").contains(source));
        }
    }
}
