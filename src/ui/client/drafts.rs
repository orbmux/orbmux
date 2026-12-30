//! Private recovery belongs to the interactive client. Only an explicit
//! per-view grant can lend a snapshot to an isolated Lua callback.
mod binding;
mod disk;
mod plugin;
mod recovery;
pub(super) use plugin::Version;
pub(super) use recovery::Recovery;

use super::{Config, ProviderSettings};
use crate::model::lifecycle::RequestId;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Target {
    First {
        session: String,
        thread: String,
    },
    Reply {
        session: String,
        thread: String,
    },
    Answer {
        session: String,
        thread: String,
        turn: String,
        request: RequestId,
    },
    New {
        id: Uuid,
        session: String,
        name: String,
        directory: PathBuf,
        provider: ProviderSettings,
        host: Option<String>,
    },
}

impl Target {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::New { id, .. }, Self::New { id: other, .. }) => id == other,
            _ => self == other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum State {
    Editing,
    Uncertain,
    Failed,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Record {
    id: Uuid,
    revision: Option<Uuid>,
    target: Target,
    text: String,
    caret: usize,
    conflict: bool,
    state: State,
}

#[cfg(test)]
mod tests;

use crate::editor::{composer::Document, vim};
use anyhow::{Context, Result, ensure};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::{cell::RefCell, rc::Rc};

type Shared = Rc<RefCell<Page>>;

#[derive(Clone)]
pub(super) struct Book {
    disk: Rc<disk::Disk>,
    pages: Rc<RefCell<Vec<Shared>>>,
    seen: Rc<RefCell<Option<disk::Stamp>>>,
}

struct Page {
    record: Record,
    // Reviewing a fork does not authorize a later fork or another retry
    // after a lost response, even in a second view of this document.
    review_key: Uuid,
    document: Document,
    live: bool,
    dirty: bool,
    moved: bool,
    disk: Rc<disk::Disk>,
}

pub(super) struct View {
    page: Shared,
    cursor: u64,
    reviewed: Option<Uuid>,
}

impl Book {
    pub fn new(config: &Config) -> Self {
        Self {
            disk: Rc::new(disk::Disk::new(config)),
            pages: Rc::default(),
            seen: Rc::default(),
        }
    }

    fn attach(&self, record: Record, reviewed: bool) -> View {
        let mut pages = self.pages.borrow_mut();
        pages.retain(|p| p.borrow().live);
        let page = pages
            .iter()
            .find(|p| {
                let p = p.borrow();
                p.record.id == record.id && (p.dirty || p.record.revision == record.revision)
            })
            .cloned()
            .unwrap_or_else(|| {
                let page = Rc::new(RefCell::new(Page {
                    document: Document::new(record.text.clone()),
                    review_key: record.id,
                    record,
                    live: true,
                    dirty: false,
                    moved: false,
                    disk: self.disk.clone(),
                }));
                pages.push(page.clone());
                page
            });
        let caret = page.borrow().record.caret;
        let cursor = page.borrow_mut().document.open(caret);
        let reviewed = reviewed.then(|| page.borrow().review_key);
        View {
            page,
            cursor,
            reviewed,
        }
    }

    pub fn open(&self, target: Target) -> View {
        // Keep live peers on the same document. Never silently replace an
        // active editor with another process's version.
        let current = self.pages.borrow().iter().find_map(|p| {
            let page = p.borrow();
            (page.live
                && page.record.target.same(&target)
                && !page.record.conflict
                && (Rc::strong_count(p) > 1 || page.dirty))
                .then(|| page.record.clone())
        });
        let record = current.or_else(|| {
            self.disk
                .load()
                .ok()?
                .into_iter()
                .find(|saved| !saved.conflict && saved.target.same(&target))
        });
        match record {
            Some(record) => self.attach(record, false),
            None => self.blank(target),
        }
    }

    fn blank(&self, target: Target) -> View {
        self.attach(
            Record {
                id: Uuid::new_v4(),
                revision: None,
                target,
                text: String::new(),
                caret: 0,
                conflict: false,
                state: State::Editing,
            },
            false,
        )
    }

    pub fn dirty(&self) -> bool {
        self.pages.borrow().iter().any(|p| {
            let p = p.borrow();
            p.live && (p.dirty || p.moved)
        })
    }

    pub fn retry(&self) {
        for p in self.pages.borrow().iter() {
            let _ = p.borrow_mut().flush();
        }
    }

    // A different client can discard a document while this one is idle.
    // Ordinary competing saves still go through the revision check on edit.
    pub fn poll_discards(&self) -> std::collections::HashSet<Uuid> {
        let ids = self
            .disk
            .discarded(&mut self.seen.borrow_mut())
            .unwrap_or_default();
        if !ids.is_empty() {
            for p in self.pages.borrow().iter() {
                let mut page = p.borrow_mut();
                if page.live && ids.contains(&page.record.id) {
                    page.erase();
                }
            }
        }
        ids
    }

    fn records(&self) -> Result<Vec<Record>> {
        let mut records = self.disk.load()?;
        for p in self.pages.borrow().iter() {
            let page = p.borrow();
            if page.live && page.dirty {
                records.retain(|r| r.id != page.record.id);
                records.push(page.record.clone());
            }
        }
        Ok(records)
    }

    fn discard(&self, record: &Record) -> Result<()> {
        ensure!(
            !self.pages.borrow().iter().any(|p| {
                let page = p.borrow();
                page.live && page.record.id == record.id && page.dirty
            }),
            "Draft changed · retry saving first"
        );
        let revision = record.revision.context("Draft has not been saved")?;
        self.disk
            .remove(record.id, revision)
            .map_err(|_| anyhow::anyhow!("Draft changed or unavailable · reopen :Drafts"))?;
        for p in self.pages.borrow().iter() {
            let mut page = p.borrow_mut();
            if page.record.id == record.id {
                page.erase();
            }
        }
        Ok(())
    }
}

impl Page {
    fn erase(&mut self) {
        self.live = false;
        self.dirty = false;
        self.moved = false;
        self.document = Document::new(String::new());
        self.record.text.clear();
    }

    fn flush(&mut self) -> Result<()> {
        if !self.live {
            return Ok(());
        }
        if self.dirty {
            match self.disk.save(&self.record) {
                Ok(saved) => {
                    if self.record.id != saved.id {
                        self.review_key = saved.id;
                    }
                    self.record = saved;
                }
                Err(err) if err.is::<disk::Removed>() => {
                    self.erase();
                    anyhow::bail!("Draft discarded in another client")
                }
                Err(_) => anyhow::bail!("Draft not saved · :Drafts to retry"),
            }
            self.dirty = false;
        } else if self.moved && self.record.revision.is_some() {
            match self.disk.move_caret(&self.record) {
                Ok(()) => {}
                Err(err) if err.is::<disk::Removed>() => self.erase(),
                // A caret alone must not create a conflict or move a
                // different revision's insertion point.
                Err(err) if err.is::<disk::Stale>() => {}
                Err(_) => anyhow::bail!("Draft position not saved · :Drafts to retry"),
            }
        }
        self.moved = false;
        Ok(())
    }
}

impl View {
    pub fn live(&self) -> bool {
        self.page.borrow().live
    }

    pub fn text(&self) -> String {
        self.page.borrow().record.text.clone()
    }

    pub fn has_text(&self) -> bool {
        !self.page.borrow().record.text.is_empty()
    }

    pub fn caret(&self) -> usize {
        let page = self.page.borrow();
        if page.live {
            page.document.caret(self.cursor)
        } else {
            0
        }
    }

    pub fn id(&self) -> Uuid {
        self.page.borrow().record.id
    }

    #[cfg(test)]
    fn record(&self) -> Record {
        self.page.borrow().record.clone()
    }

    pub fn kind(&self) -> &'static str {
        match self.page.borrow().record.target {
            Target::New { .. } => "new",
            Target::First { .. } => "prompt",
            Target::Reply { .. } => "reply",
            Target::Answer { .. } => "answer",
        }
    }

    pub fn target(&self) -> Target {
        self.page.borrow().record.target.clone()
    }

    pub fn warning(&self) -> Option<&'static str> {
        let page = self.page.borrow();
        let r = &page.record;
        if r.state == State::Uncertain {
            Some("Uncertain submission · check delivery before sending · :Drafts")
        } else if r.conflict {
            Some("Conflict · both versions saved · review in :Drafts")
        } else if r.state == State::Failed {
            Some("Submission failed · draft kept")
        } else {
            None
        }
    }

    fn edit(&self, apply: impl FnOnce(&mut Document, u64)) {
        let mut page = self.page.borrow_mut();
        if !page.live {
            return;
        }
        apply(&mut page.document, self.cursor);
        if page.document.text() != page.record.text {
            page.record.text = page.document.text().to_owned();
            page.dirty = true;
            if page.record.state != State::Uncertain {
                page.record.state = State::Editing;
            }
        }
        let caret = page.document.caret(self.cursor);
        if page.record.caret != caret {
            page.record.caret = caret;
            page.moved = true;
        }
        let _ = page.flush();
    }

    pub fn set_vim(&self, enabled: bool) {
        let mut page = self.page.borrow_mut();
        if page.live {
            page.document.set_vim(self.cursor, enabled);
        }
    }

    pub fn vim_mode(&self) -> Option<&'static str> {
        Some(match self.page.borrow().document.vim(self.cursor)?.mode() {
            vim::Mode::Normal => "NORMAL",
            vim::Mode::Insert => "INSERT",
            vim::Mode::Visual { .. } => "VISUAL",
        })
    }

    pub fn vim_idle(&self) -> bool {
        self.page
            .borrow()
            .document
            .vim(self.cursor)
            .is_some_and(vim::View::idle_normal)
    }

    pub fn vim_escape(&self) -> bool {
        if self.vim_mode().is_none() || self.vim_idle() {
            return false;
        }
        self.edit(|doc, id| doc.vim_input(id, vim::Key::Escape));
        true
    }

    pub fn key(&self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        self.edit(|doc, id| {
            let Some(view) = doc.vim(id) else {
                doc.key(id, key);
                return;
            };
            if key.code == KeyCode::Enter
                && key.modifiers == KeyModifiers::ALT
                && view.mode() != vim::Mode::Insert
            {
                doc.insert(id, "\n");
            } else if let Some(input) = super::native::vim_key(key) {
                doc.vim_input(id, input);
            }
        });
    }
    pub fn insert(&self, text: &str) {
        self.edit(|doc, id| doc.insert(id, text));
    }
    pub fn complete(&self, range: std::ops::Range<usize>, text: String) -> Result<()> {
        let mut result = Ok(());
        self.edit(|doc, id| {
            result = if doc.text().get(range.clone()) == Some(&text) {
                // Reselecting the same file still advances past its name.
                doc.set_selection(id, range.end..range.end)
            } else {
                doc.batch(id, &[(range, text)])
            };
        });
        result
    }

    pub fn replace(&self, text: &str) {
        self.edit(|doc, id| doc.replace(id, text));
    }
    pub fn focus(&self) {
        self.edit(|_, _| {});
    }

    pub fn placement(&self) -> (Uuid, ProviderSettings, Option<String>) {
        let page = self.page.borrow();
        let Target::New {
            id, provider, host, ..
        } = &page.record.target
        else {
            unreachable!("only a new prompt has placement settings")
        };
        (*id, provider.clone(), host.clone())
    }

    pub fn set_placement(&self, provider: &ProviderSettings, host: Option<&str>) {
        let mut page = self.page.borrow_mut();
        if !page.live {
            return;
        }
        let Target::New {
            provider: old,
            host: chosen,
            ..
        } = &mut page.record.target
        else {
            return;
        };
        if old != provider || host.is_some() && host != chosen.as_deref() {
            old.clone_from(provider);
            if let Some(host) = host {
                *chosen = Some(host.to_owned());
            }
            page.dirty = true;
            let _ = page.flush();
        }
    }

    // Mark the exact durable revision before issuing a mutating request.
    // Crashing after this point must never replay it during recovery.
    pub fn begin(&self) -> Result<Submission> {
        let mut page = self.page.borrow_mut();
        page.flush()?;
        ensure!(page.live, "Draft no longer available");
        ensure!(
            self.reviewed == Some(page.review_key)
                || (!page.record.conflict && page.record.state != State::Uncertain),
            "Review this draft in :Drafts before submitting"
        );
        let marked = page
            .disk
            .transition(&page.record, State::Uncertain)
            .map_err(|_| anyhow::anyhow!("Draft changed or unavailable · review :Drafts"))?;
        let revision = marked.revision.context("Missing draft revision")?;
        let id = marked.id;
        page.review_key = revision;
        page.record = marked;
        Ok(Submission {
            page: self.page.clone(),
            id,
            revision,
        })
    }
}

impl Drop for View {
    fn drop(&mut self) {
        let mut page = self.page.borrow_mut();
        if page.live {
            let _ = page.flush();
            if page.live {
                page.document.close(self.cursor);
            }
        }
    }
}

pub(super) struct Submission {
    page: Shared,
    id: Uuid,
    revision: Uuid,
}

impl Submission {
    fn matches(&self, page: &Page) -> bool {
        page.live
            && !page.dirty
            && page.record.id == self.id
            && page.record.revision == Some(self.revision)
    }

    fn acknowledge(self) -> Result<()> {
        let mut page = self.page.borrow_mut();
        if !self.matches(&page) {
            return Ok(());
        }
        let result = page.disk.consume(self.id, self.revision);
        page.erase();
        match result {
            Ok(()) => Ok(()),
            Err(err) if err.is::<disk::Stale>() || err.is::<disk::Removed>() => Ok(()),
            Err(_) => anyhow::bail!("Acknowledged · recovery cleanup failed · check :Drafts"),
        }
    }

    pub fn finish<T>(self, result: Result<T>) -> Result<T> {
        match result {
            Ok(value) => {
                self.acknowledge()?;
                Ok(value)
            }
            Err(error) => {
                // A transport failure (including a response lost after
                // delivery) leaves the durable uncertain marker in place.
                if error.is::<crate::api::Rejected>() {
                    let mut page = self.page.borrow_mut();
                    if self.matches(&page)
                        && let Ok(record) = page.disk.transition(&page.record, State::Failed)
                    {
                        page.record = record;
                    }
                }
                Err(error)
            }
        }
    }
}
