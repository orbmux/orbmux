//! One buffer and the live Vim views that must follow each edit.
use super::{Buffer, Caret, Change, Key, Mode, View};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;

pub(crate) struct Document {
    buffer: Buffer,
    views: BTreeMap<u64, View>,
    next_id: u64,
}

impl Document {
    pub fn new(text: String) -> Self {
        Self {
            buffer: Buffer::new(text),
            views: BTreeMap::new(),
            next_id: 0,
        }
    }

    /// Start empty so every state reachable through undo also fits the limit.
    pub fn bounded(max_bytes: usize) -> Self {
        let mut document = Self::new(String::new());
        document.buffer.max_bytes = Some(max_bytes);
        document
    }

    pub fn open(&mut self) -> u64 {
        self.next_id += 1;
        let view = View::new(&self.buffer, Caret::at(0, 0)).expect("every buffer has a first line");
        self.views.insert(self.next_id, view);
        self.next_id
    }

    pub fn close(&mut self, id: u64) {
        self.views.remove(&id);
    }

    pub fn is_open(&self) -> bool {
        !self.views.is_empty()
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn view(&self, id: u64) -> &View {
        &self.views[&id]
    }

    pub fn current_line(&self, id: u64) -> &str {
        self.buffer
            .line(self.view(id).caret.position.line)
            .unwrap()
            .1
    }

    /// Host commands must not interrupt typing or an unfinished Vim command.
    pub fn selection_or_line(&self, id: u64) -> Result<Option<&str>> {
        let view = self.view(id);
        if !view.pending.idle() || view.mode == Mode::Insert {
            return Ok(None);
        }
        let Some(range) = view.selection(&self.buffer)? else {
            return Ok(Some(self.current_line(id)));
        };
        let start = self.buffer.byte_offset(range.start)?;
        let end = self.buffer.byte_offset(range.end)?;
        Ok(Some(&self.buffer.text()[start..end]))
    }

    pub fn input(&mut self, id: u64, key: Key<'_>) -> Result<()> {
        self.edit(id, |view, buffer| view.input(buffer, key))
    }

    /// A successful mapping replaces the logical line, including any new
    /// lines returned by the callback, as a single undoable change.
    pub fn replace_line(&mut self, id: u64, revision: u64, text: &str) -> Result<()> {
        ensure!(
            revision == self.buffer.revision() && self.view(id).idle_normal(),
            "Buffer changed while the mapping ran"
        );
        self.edit(id, |view, buffer| {
            let before = view.caret;
            let line = before.position.line;
            let range = Caret::at(line, 0).position..buffer.line_end(line);
            let change = buffer.paste(&mut view.caret, range, text)?;
            if let Some(edit) = &change {
                view.caret = buffer.normal_cursor(view.caret);
                buffer.remember(edit, before, view.caret, false);
                view.observed = buffer.stamp();
            }
            Ok(change)
        })
    }

    fn edit(
        &mut self,
        id: u64,
        apply: impl FnOnce(&mut View, &mut Buffer) -> Result<Option<Change>>,
    ) -> Result<()> {
        // Resolve peer endpoints against the old text before the splice.
        // Saving offsets avoids cloning the document for each keystroke.
        let mut peers = Vec::new();
        for (&other, view) in &self.views {
            if other != id {
                let cursor = self.buffer.byte_offset(view.caret.position)?;
                let anchor = match view.mode {
                    Mode::Visual { anchor } => Some(self.buffer.byte_offset(anchor)?),
                    _ => None,
                };
                peers.push((other, cursor, anchor));
            }
        }
        let view = self.views.get_mut(&id).expect("live view");
        let Some(change) = apply(view, &mut self.buffer)? else {
            return Ok(());
        };
        let rebase = |byte| self.buffer.caret_after(change.rebase(byte)).position;
        for (other, cursor, anchor) in peers {
            self.views.get_mut(&other).unwrap().rebase(
                &self.buffer,
                rebase(cursor),
                anchor.map(rebase),
            );
        }
        Ok(())
    }
}
