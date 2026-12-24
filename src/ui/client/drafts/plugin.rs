//! Keep Lua off the live document. An invocation borrows a snapshot and
//! returns operations against exactly that view, revision and selection.
use super::{Document, State, Target, View, vim};
use anyhow::{Result, ensure};
use std::ops::Range;
use uuid::Uuid;

#[derive(Clone, PartialEq)]
pub(in crate::ui::client) struct Version {
    id: Uuid,
    cursor: u64,
    pub target: Target,
    revision: Option<Uuid>,
    caret: usize,
    selection: Range<usize>,
}

impl View {
    pub fn selection(&self) -> Range<usize> {
        let page = self.page.borrow();
        if page.live {
            page.document.selection(self.cursor)
        } else {
            0..0
        }
    }

    pub fn still_open(&self, version: &Version) -> bool {
        let page = self.page.borrow();
        page.live
            && page.record.id == version.id
            && self.cursor == version.cursor
            && page.record.target == version.target
    }

    pub fn version(&self) -> Result<Version> {
        let page = self.page.borrow();
        ensure!(page.live && !page.dirty && !page.moved, "Draft unavailable");
        page.disk
            .check(&page.record)
            .map_err(|_| anyhow::anyhow!("Draft changed or unavailable · review :Drafts"))?;
        Ok(Version {
            id: page.record.id,
            cursor: self.cursor,
            target: page.record.target.clone(),
            revision: page.record.revision,
            caret: self.caret(),
            selection: self.selection(),
        })
    }

    pub fn check_version(&self, version: &Version) -> Result<()> {
        ensure!(&self.version()? == version, "Draft changed · invoke again");
        Ok(())
    }

    pub fn apply_plugin(
        &self,
        version: &Version,
        edits: &[(Range<usize>, String)],
        selection: Option<Range<usize>>,
    ) -> Result<()> {
        self.check_version(version)?;
        if let Some(range) = selection {
            ensure!(edits.is_empty(), "Mixed draft operations");
            self.page
                .borrow_mut()
                .document
                .set_selection(self.cursor, range)?;
            self.focus();
        } else if !edits.is_empty() {
            let mut page = self.page.borrow_mut();
            // Stage before the durable compare-and-swap. A rejected edit
            // leaves both the shared undo stack and all peer carets intact.
            let mut next = page.record.clone();
            let mut staged = Document::new(std::mem::take(&mut next.text));
            let cursor = staged.open(version.caret);
            staged.batch(cursor, edits)?;
            if staged.text() == page.record.text {
                return Ok(());
            }
            // The live edit leaves Visual mode and keeps Insert mode. In
            // Normal mode the caret rests on the final grapheme at line end.
            if page
                .document
                .vim(self.cursor)
                .is_some_and(|v| v.mode() != vim::Mode::Insert)
            {
                staged.set_vim(cursor, true);
            }
            next.text = staged.text().to_owned();
            next.caret = staged.caret(cursor);
            if next.state != State::Uncertain {
                next.state = State::Editing;
            }
            let saved = page
                .disk
                .commit(&page.record, &next)
                .map_err(|_| anyhow::anyhow!("Draft changed or unavailable · review :Drafts"))?;
            page.document.batch(self.cursor, edits)?;
            page.record = saved;
        }
        Ok(())
    }
}
