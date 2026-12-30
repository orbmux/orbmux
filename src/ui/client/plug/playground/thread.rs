//! Synthetic conversations use the normal reader and prompt editor. Drafts
//! belong to this playground instance and never enter a Lua job.
use crate::{
    editor::{composer::Document, vim},
    model::{ThreadSummary, check_text, lifecycle::Status},
    plugins::runtime::{Job, Summary, composer, playground::Session, reader, reload},
    ui::{
        client::{Frame, native},
        layout::{Theme, clip, muted},
        thread::{ComposerLayout, Entry, ReaderLayout, ThreadFrame, ThreadView},
    },
};
use anyhow::{Context, Result, ensure};
use crossterm::event::{KeyCode as Key, KeyEvent, KeyEventKind, KeyModifiers as Mod};
use std::{collections::HashMap, sync::mpsc};

struct Page {
    summary: ThreadSummary,
    pending: Option<&'static str>,
    entries: Vec<Entry>,
    view: ThreadView,
    draft: Document,
    cursor: u64,
}

impl Page {
    fn new(row: &Summary) -> Self {
        let mut draft = Document::new(String::new());
        let cursor = draft.open(0);
        let status = serde_json::from_value(row.status.clone().into()).unwrap_or(Status::Parked);
        Self {
            summary: ThreadSummary {
                session_host: row.session_host.clone(),
                session_id: row.session_id.clone(),
                session_name: row.session_name.clone(),
                execution_host: row.execution_host.clone(),
                thread_id: row.thread_id.clone(),
                thread_name: row.thread_name.clone(),
                status,
                provider: row.provider.clone(),
                archived: false,
                activity: None,
                activity_at: None,
                pending_request: None,
                result_id: None,
                readings: Default::default(),
            },
            pending: match row.pending_request.as_deref() {
                Some("question") => Some("question"),
                Some("approval") => Some("approval"),
                _ => None,
            },
            entries: vec![
                Entry::User(format!("Preview {}", row.address())),
                Entry::Agent("This conversation is local to the playground.".into()),
            ],
            view: ThreadView::default(),
            draft,
            cursor,
        }
    }

    fn handles(&self) -> Vec<reader::Entry> {
        self.entries
            .iter()
            .enumerate()
            .map(|(index, entry)| reader::Entry {
                id: format!("entry-{index}"),
                kind: if matches!(entry, Entry::User(_)) {
                    "user"
                } else {
                    "assistant"
                },
                text: None,
            })
            .collect()
    }

    fn reader(&self, address: &str, width: usize, height: usize) -> reader::View {
        let anchor = self.view.scroll_anchor();
        reader::View {
            address: address.to_owned(),
            revision: self.entries.len().to_string(),
            width,
            height,
            following: anchor.is_none(),
            anchor: anchor.map(|(index, _)| format!("entry-{index}")),
            line: anchor.map_or(0, |(_, line)| line),
            pending: self.pending,
            target: None,
            review: self.summary.status == Status::ReadyForReview,
        }
    }

    fn compose(&mut self, layout: Option<&ComposerLayout>) {
        let Some(layout) = layout else {
            self.view.draft = None;
            self.view.draft_caret = None;
            self.view.mode = None;
            return;
        };
        self.draft.set_vim(self.cursor, layout.vim);
        self.view.composer = layout.clone();
        self.view.draft = Some(self.draft.text().to_owned());
        self.view.draft_caret = Some(self.draft.caret(self.cursor));
        self.view.draft_selection = self.draft.selection(self.cursor);
        self.view.mode = self.draft.vim(self.cursor).map(|vim| match vim.mode() {
            vim::Mode::Normal => "NORMAL",
            vim::Mode::Insert => "INSERT",
            vim::Mode::Visual { .. } => "VISUAL",
        });
    }
}

#[derive(Default)]
pub(super) struct Thread {
    pages: HashMap<String, Page>,
    address: String,
    writing: bool,
    direct: bool,
    notice: &'static str,
    pane: u64,
    last: Option<ThreadFrame>,
    reader: Option<(reader::View, ReaderLayout)>,
    composer: Option<(composer::View, ComposerLayout)>,
}

impl Thread {
    pub(super) fn writing(&self) -> bool {
        self.writing
    }

    pub(super) fn address(&self) -> &str {
        &self.address
    }

    pub(super) fn changed(&mut self, row: &Summary) {
        if let Some(page) = self.pages.get_mut(&row.address()) {
            page.summary.status =
                serde_json::from_value(row.status.clone().into()).unwrap_or(Status::Parked);
            page.pending = match row.pending_request.as_deref() {
                Some("question") => Some("question"),
                Some("approval") => Some("approval"),
                _ => None,
            };
            if self.address == row.address() {
                self.unmount();
            }
        }
    }

    pub(super) fn open(&mut self, row: &Summary, composer: bool) {
        self.address = row.address();
        self.pages
            .entry(self.address.clone())
            .or_insert_with(|| Page::new(row));
        self.writing = composer;
        self.direct = composer;
        self.notice = "";
        self.unmount();
    }

    fn unmount(&mut self) {
        self.last = None;
        self.reader = None;
        self.composer = None;
    }

    pub(super) fn paste(&mut self, text: &str) -> Result<()> {
        ensure!(self.writing, "Press i to compose before pasting");
        let page = self
            .pages
            .get_mut(&self.address)
            .context("No synthetic thread")?;
        page.draft.insert(page.cursor, text);
        self.notice = "";
        Ok(())
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> Result<bool> {
        if key.kind == KeyEventKind::Release {
            return Ok(false);
        }
        let page = self
            .pages
            .get_mut(&self.address)
            .context("No synthetic thread")?;
        self.notice = "";
        if !self.writing {
            match key.code {
                Key::Esc | Key::Backspace | Key::Char('q') => {
                    self.unmount();
                    return Ok(true);
                }
                Key::Char('i') | Key::Enter => {
                    self.writing = true;
                    self.direct = false;
                }
                Key::End | Key::Char('G') => page.view.scroll_to_bottom(),
                _ => {
                    if let Some(frame) = &self.last {
                        let delta = match key.code {
                            Key::Up | Key::Char('k') => -1,
                            Key::Down | Key::Char('j') => 1,
                            Key::PageUp => -(frame.page_rows as isize),
                            Key::PageDown => frame.page_rows as isize,
                            Key::Home | Key::Char('g') => isize::MIN,
                            _ => return Ok(false),
                        };
                        page.view.scroll_by(frame, delta);
                    }
                }
            }
            return Ok(false);
        }

        let id = page.cursor;
        let draft = &mut page.draft;
        let vim = draft.vim(id);
        let idle = vim.is_none_or(vim::View::idle_normal);
        match (key.code, key.modifiers) {
            (Key::Char('g'), Mod::CONTROL) => {
                draft.replace(id, &format!("{} edited", draft.text()));
                self.notice = "Editor simulated";
            }
            (Key::Char('f'), Mod::CONTROL) => self.notice = "Editor failed · draft kept",
            (Key::Char('o'), Mod::CONTROL) | (Key::F(2), _) => {
                anyhow::bail!("Provider commands unavailable in the playground");
            }
            (Key::Esc, _) if idle => {
                self.writing = false;
                self.composer = None;
                if self.direct {
                    self.unmount();
                    return Ok(true);
                }
            }
            (Key::F(5), _) => {
                check_text(draft.text())?;
                self.writing = false;
                self.composer = None;
                self.notice = "Draft kept · i edit";
            }
            (Key::Enter, Mod::NONE) if idle => {
                check_text(draft.text())?;
                page.entries.push(Entry::User(draft.text().to_owned()));
                page.pending = None;
                page.summary.status = Status::TurnFinished;
                page.draft = Document::new(String::new());
                page.cursor = page.draft.open(0);
                page.view.scroll_to_bottom();
                self.writing = false;
                self.unmount();
                self.notice = "Submission simulated";
            }
            (Key::Enter, Mod::ALT) => draft.insert(id, "\n"),
            _ if vim.is_some() => {
                if let Some(input) = native::vim_key(key) {
                    draft.vim_input(id, input);
                }
            }
            _ => draft.key(id, key),
        }
        Ok(false)
    }

    pub(super) fn snapshot(&self, request: &mut reload::Request) {
        if let Some((view, _)) = &self.reader {
            request.readers.insert(
                self.pane,
                (view.clone(), self.pages[&self.address].handles()),
            );
        }
        if let Some((view, _)) = &self.composer {
            request.composers.insert(self.pane, *view);
        }
    }

    pub(super) fn reloaded(&mut self, update: &mut reload::Update) {
        let roles = update.roles.remove(&self.pane).unwrap_or_default();
        self.reader = roles.reader;
        self.composer = roles.composer;
    }

    pub(super) fn frame(
        &mut self,
        session: &mut Session,
        width: usize,
        height: usize,
    ) -> Result<Frame> {
        let route = session.route();
        self.pane = route.pane;
        let page = self
            .pages
            .get_mut(&self.address)
            .context("No synthetic thread")?;
        let show_hint = height > 1;
        let height = height.saturating_sub(usize::from(show_hint));
        if session.registry().reader.is_some() {
            let view = page.reader(&self.address, width, height);
            if self.reader.as_ref().is_none_or(|(old, _)| old != &view) {
                let (reply, result) = mpsc::channel();
                let render = reader::Job::Render(view.clone(), page.handles(), None, reply);
                session.dispatch(Job::Reader(route, Box::new(render)))?;
                let layout = result
                    .try_recv()
                    .context("Reader unavailable")?
                    .map_err(anyhow::Error::msg)?;
                self.reader = Some((view, layout));
            }
        }
        if self.writing && session.registry().composer.is_some() {
            let kind = if page.pending == Some("question") {
                "answer"
            } else if page.summary.status == Status::Parked {
                "prompt"
            } else {
                "reply"
            };
            let view = composer::View {
                kind,
                width,
                height,
            };
            if self.composer.as_ref().is_none_or(|(old, _)| *old != view) {
                let (reply, result) = mpsc::channel();
                session.dispatch(Job::Composer(route, composer::Job { view, reply }))?;
                let layout = result
                    .try_recv()
                    .context("Composer unavailable")?
                    .map_err(anyhow::Error::msg)?;
                self.composer = Some((view, layout));
            }
        }
        let native = ComposerLayout::default();
        page.compose(
            self.writing
                .then(|| self.composer.as_ref().map_or(&native, |(_, layout)| layout)),
        );
        let mut frame = page.view.render_layout(
            &page.summary,
            &page.entries,
            (width, height),
            Theme::default(),
            &[],
            (
                self.last.take(),
                self.reader.as_ref().map(|(_, layout)| layout),
            ),
        );
        let mut lines = std::mem::take(&mut frame.lines);
        let cursor = frame.cursor;
        self.last = Some(frame);
        let hint = if !self.notice.is_empty() {
            self.notice
        } else if self.writing {
            "Ctrl+G edit · Ctrl+F fail edit · Esc keep"
        } else {
            "j/k scroll · i compose · q back"
        };
        if show_hint {
            lines.push(muted(&clip(hint, width)));
        }
        Ok((lines, cursor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(host: &str) -> Summary {
        Summary {
            execution_host: host.into(),
            thread_id: "review".into(),
            status: "parked".into(),
            online: true,
            ..Default::default()
        }
    }

    fn key(code: Key) -> KeyEvent {
        KeyEvent::new(code, Mod::NONE)
    }

    #[test]
    fn resize_and_reload_capture_public_layouts_without_the_editor_contents() -> Result<()> {
        use crate::plugins::runtime::playground::Target;
        let home = tempfile::tempdir()?;
        let script = home.path().join("layout.lua");
        std::fs::write(
            &script,
            r#"
            orb.ui.reader("read", function(v)
                assert(v.address == "one/review" and not v.text(v.entries[1].id))
                return {"header", "transcript"}
            end)
            orb.ui.composer("write", function(v)
                assert(not orb.draft.current())
                return {rows={"editor"}}
            end)
        "#,
        )?;
        let mut session = Session::open(&script, None, &[])?;
        session.select(&Target::Reader("read".into()))?;
        session.select(&Target::Composer("write".into()))?;
        let mut thread = Thread::default();
        thread.open(&row("one"), true);
        thread.paste("private-marker")?;
        for (width, height) in [(1, 1), (50, 14), (120, 35)] {
            let (lines, _) = thread.frame(&mut session, width, height)?;
            assert!(lines.len() <= height);
            let mut request = reload::Request::default();
            thread.snapshot(&mut request);
            let (view, entries) = &request.readers[&session.route().pane];
            assert_eq!(view.width, width);
            assert_eq!(view.address, "one/review");
            assert!(entries.iter().all(|e| e.text.is_none()));
            let composer = &request.composers[&session.route().pane];
            assert_eq!(composer.width, width);
            assert!(!serde_json::to_string(&(view, entries, composer))?.contains("private-marker"));
        }
        assert!(thread.key(key(Key::Esc))?);
        let mut request = reload::Request::default();
        thread.snapshot(&mut request);
        assert!(request.readers.is_empty() && request.composers.is_empty());
        Ok(())
    }

    #[test]
    fn editor_simulation_preserves_literal_paste_and_isolates_each_host() -> Result<()> {
        let mut thread = Thread::default();
        thread.open(&row("one"), true);
        let text = "private-marker\n:Plug reload";
        thread.paste(text)?;
        thread.key(KeyEvent::new(Key::Char('f'), Mod::CONTROL))?;
        assert_eq!(thread.pages["one/review"].draft.text(), text);
        thread.key(KeyEvent::new(Key::Char('g'), Mod::CONTROL))?;
        assert_eq!(
            thread.pages["one/review"].draft.text(),
            format!("{text} edited")
        );
        assert!(thread.key(key(Key::Esc))?);
        thread.open(&row("two"), true);
        assert!(thread.pages["two/review"].draft.text().is_empty());
        assert!(thread.key(key(Key::Enter)).is_err());
        thread.open(&row("one"), false);
        assert!(!thread.key(key(Key::Char('i')))?);
        thread.key(KeyEvent::new(Key::Char('z'), Mod::CONTROL))?;
        assert_eq!(thread.pages["one/review"].draft.text(), text);
        assert!(!thread.key(key(Key::Esc))?);
        assert!(thread.key(key(Key::Char('q')))?);
        Ok(())
    }

    #[test]
    fn only_a_normal_mode_enter_simulates_submission_in_vim() -> Result<()> {
        let mut thread = Thread::default();
        thread.open(&row("one"), true);
        let page = thread.pages.get_mut("one/review").unwrap();
        page.draft.set_vim(page.cursor, true);
        thread.key(key(Key::Char('i')))?;
        thread.paste("private-marker")?;
        thread.key(key(Key::Enter))?;
        assert_eq!(thread.pages["one/review"].draft.text(), "private-marker\n");
        assert!(!thread.key(key(Key::Esc))?);
        assert!(!thread.key(key(Key::Enter))?);
        let page = &thread.pages["one/review"];
        assert!(page.draft.text().is_empty());
        assert!(matches!(page.entries.last(), Some(Entry::User(t)) if t == "private-marker\n"));
        assert!(page.handles().iter().all(|entry| entry.text.is_none()));
        Ok(())
    }
}
