//! One private prompt buffer, with independent editing modes and carets.
//! The client owns submission, external editing and persistence.
use super::{Buffer, Caret, Change, Direction, EditRange, Position, Splice, vim};
use anyhow::{Context, Result, ensure};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::{collections::BTreeMap, ops::Range};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

#[cfg(test)]
mod tests;

pub(crate) struct Document {
    buffer: Buffer,
    views: BTreeMap<u64, Cursor>,
    next_id: u64,
}

enum Cursor {
    Plain(Plain),
    Vim(vim::View),
}

struct Plain {
    caret: Caret,
    anchor: Option<Position>,
}

impl Plain {
    fn span(&self) -> Range<Position> {
        let head = self.caret.position;
        let anchor = self.anchor.unwrap_or(head);
        anchor.min(head)..anchor.max(head)
    }
}

impl Cursor {
    fn caret(&self) -> Caret {
        match self {
            Self::Plain(cursor) => cursor.caret,
            Self::Vim(view) => view.caret(),
        }
    }

    fn anchor(&self) -> Option<Position> {
        match self {
            Self::Plain(cursor) => cursor.anchor,
            Self::Vim(view) => match view.mode() {
                vim::Mode::Visual { anchor } => Some(anchor),
                _ => None,
            },
        }
    }

    fn span(&self, buffer: &Buffer) -> Range<Position> {
        match self {
            Self::Plain(cursor) => cursor.span(),
            Self::Vim(view) => {
                let at = view.caret().position;
                view.selection(buffer)
                    .expect("live Vim cursor")
                    .unwrap_or(at..at)
            }
        }
    }
}

/// Draft ranges are half-open UTF-8 byte offsets at extended grapheme boundaries.
pub(crate) fn valid_range(text: &str, range: &Range<usize>) -> bool {
    range.start <= range.end
        && [range.start, range.end].into_iter().all(|i| {
            text.is_char_boundary(i)
                && GraphemeCursor::new(i, text.len(), true)
                    .is_boundary(text, 0)
                    .unwrap_or(false)
        })
}

impl Document {
    pub fn new(text: String) -> Self {
        Self {
            buffer: Buffer::new(text),
            views: BTreeMap::new(),
            next_id: 0,
        }
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub fn open(&mut self, byte: usize) -> u64 {
        // A saved byte may point into a newly combined grapheme or past EOF.
        let mut byte = byte.min(self.text().len());
        while !self.text().is_char_boundary(byte) {
            byte += 1;
        }
        self.next_id += 1;
        self.views.insert(
            self.next_id,
            Cursor::Plain(Plain {
                caret: self.buffer.caret_after(byte),
                anchor: None,
            }),
        );
        self.next_id
    }

    pub fn close(&mut self, id: u64) {
        self.views.remove(&id);
    }

    pub fn set_vim(&mut self, id: u64, enabled: bool) {
        let cursor = self.views.get_mut(&id).expect("live composer");
        match (&*cursor, enabled) {
            (Cursor::Plain(plain), true) => {
                let mut view = vim::View::new(&self.buffer, plain.caret).expect("live cursor");
                if plain.anchor.is_some() {
                    view.place(&self.buffer, plain.span())
                        .expect("valid selection");
                }
                *cursor = Cursor::Vim(view);
            }
            (Cursor::Vim(view), false) => {
                let mut caret = view.caret();
                let span = cursor.span(&self.buffer);
                if !span.is_empty() {
                    caret = Caret::at(span.end.line, span.end.grapheme);
                } else if view.mode() == vim::Mode::Normal
                    && caret.position.grapheme + 1
                        == self.buffer.line_end(caret.position.line).grapheme
                {
                    // Continuing standard typing at the last character appends.
                    caret = Caret::at(caret.position.line, caret.position.grapheme + 1);
                }
                *cursor = Cursor::Plain(Plain {
                    caret,
                    anchor: (!span.is_empty()).then_some(span.start),
                });
            }
            _ => {}
        }
    }

    pub fn vim(&self, id: u64) -> Option<&vim::View> {
        match self.views.get(&id)? {
            Cursor::Vim(view) => Some(view),
            Cursor::Plain(_) => None,
        }
    }

    pub fn vim_input(&mut self, id: u64, key: vim::Key<'_>) {
        self.change(id, |buffer, cursor| match cursor {
            Cursor::Vim(view) => view.input(buffer, key),
            Cursor::Plain(_) => Ok(None),
        });
    }

    pub fn caret(&self, id: u64) -> usize {
        self.buffer
            .byte_offset(self.views[&id].caret().position)
            .expect("valid composer caret")
    }

    pub fn selection(&self, id: u64) -> Range<usize> {
        let span = self.views[&id].span(&self.buffer);
        let byte = |p| self.buffer.byte_offset(p).expect("valid selection");
        byte(span.start)..byte(span.end)
    }

    pub fn set_selection(&mut self, id: u64, range: Range<usize>) -> Result<()> {
        ensure!(valid_range(self.text(), &range), "invalid draft range");
        let cursor = self.views.get_mut(&id).context("closed composer")?;
        let start = self.buffer.caret_after(range.start).position;
        let end = self.buffer.caret_after(range.end);
        match cursor {
            Cursor::Plain(cursor) => {
                cursor.anchor = (!range.is_empty()).then_some(start);
                cursor.caret = end;
            }
            Cursor::Vim(view) => view.place(&self.buffer, start..end.position)?,
        }
        Ok(())
    }

    pub fn key(&mut self, id: u64, key: KeyEvent) {
        use KeyCode::*;
        use KeyModifiers as Mod;
        if key.kind == KeyEventKind::Release {
            return;
        }
        let ctrl = key.modifiers.contains(Mod::CONTROL);
        let direction = match key.code {
            Left => Some(Direction::Left),
            Right => Some(Direction::Right),
            Up => Some(Direction::Up),
            Down => Some(Direction::Down),
            _ => None,
        };
        let Cursor::Plain(cursor) = self.views.get_mut(&id).expect("live composer") else {
            return;
        };
        let span = cursor.span();
        if direction.is_some() || matches!(key.code, Home | End) {
            if key.modifiers.contains(Mod::SHIFT) {
                cursor.anchor.get_or_insert(cursor.caret.position);
            } else {
                cursor.anchor = None;
                if !span.is_empty() && matches!(key.code, Left | Right) {
                    let p = if key.code == Left {
                        span.start
                    } else {
                        span.end
                    };
                    cursor.caret = Caret::at(p.line, p.grapheme);
                    return;
                }
            }
            let caret = &mut cursor.caret;
            if let Some(direction) = direction {
                self.buffer
                    .move_caret(caret, direction)
                    .expect("valid composer caret");
            } else if key.code == Home {
                *caret = Caret::at(caret.position.line, 0);
            } else {
                let end = self.buffer.line_end(caret.position.line);
                *caret = Caret::at(end.line, end.grapheme);
            }
            return;
        }
        match key.code {
            Backspace | Delete if !span.is_empty() => self.insert(id, ""),
            Backspace => self.edit(id, true, Buffer::backspace),
            Delete => self.edit(id, true, Buffer::delete_forward),
            Enter if key.modifiers == Mod::ALT => self.insert(id, "\n"),
            Char('u') if ctrl => self.replace(id, ""),
            Char(c @ ('z' | 'y')) if ctrl => {
                self.edit(id, false, |buffer, caret| {
                    Ok(buffer.traverse(caret, c == 'y', 1))
                });
            }
            Char(c) if !key.modifiers.intersects(Mod::ALT | Mod::CONTROL) && !c.is_control() => {
                self.insert(id, c.encode_utf8(&mut [0; 4]));
            }
            _ => {}
        }
    }

    pub fn insert(&mut self, id: u64, text: &str) {
        if self.vim(id).is_some() {
            self.vim_input(id, vim::Key::Paste(text));
            return;
        }
        let span = self.views[&id].span(&self.buffer);
        self.edit(id, true, |buffer, caret| {
            let end = span.end;
            let change = buffer.replace(caret, span, text)?;
            if change.is_none() {
                *caret = Caret::at(end.line, end.grapheme);
            }
            Ok(change)
        });
    }

    /// Validate every range against the same snapshot. Construct a single
    /// splice so adjacent replacements can even form a new grapheme.
    pub fn batch(&mut self, id: u64, edits: &[(Range<usize>, String)]) -> Result<()> {
        ensure!(self.views.contains_key(&id), "closed composer");
        let Some((first, _)) = edits.first() else {
            return Ok(());
        };
        let start = first.start;
        let mut end = start;
        let mut previous = None;
        let mut inserted = String::new();
        let mut steps = Vec::new();
        for (range, replacement) in edits {
            ensure!(
                range.start >= end
                    && previous != Some(range.start)
                    && valid_range(self.text(), range),
                "invalid draft range"
            );
            inserted.push_str(&self.text()[end..range.start]);
            inserted.push_str(replacement);
            previous = Some(range.start);
            end = range.end;
            if &self.text()[range.clone()] != replacement {
                steps.push(EditRange {
                    start: range.start,
                    old_end: end,
                    new_end: range.start + replacement.len(),
                });
            }
        }
        if self.text()[start..end] == inserted {
            return Ok(());
        }
        // Applying ranges from the end keeps all earlier offsets unchanged.
        steps.reverse();
        let head = self.caret(id);
        self.edit(id, true, |buffer, caret| {
            let removed = buffer.text()[start..end].to_owned();
            buffer.text.replace_range(start..end, &inserted);
            let mut change = buffer.commit(
                *caret,
                Splice {
                    start,
                    removed,
                    inserted,
                },
            );
            change.steps = steps;
            *caret = buffer.caret_after(change.rebase(head));
            Ok(Some(change))
        });
        Ok(())
    }

    pub fn replace(&mut self, id: u64, text: &str) {
        self.edit(id, true, |buffer, caret| {
            // An editor returns the entire file. Splice just its changed span
            // so that carets in the unchanged prefix and suffix still track it.
            let old = buffer.text();
            let start: usize = old
                .graphemes(true)
                .zip(text.graphemes(true))
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a.len())
                .sum();
            let tail: usize = old[start..]
                .graphemes(true)
                .rev()
                .zip(text[start..].graphemes(true).rev())
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a.len())
                .sum();
            let range =
                buffer.caret_after(start).position..buffer.caret_after(old.len() - tail).position;
            let change = buffer.replace(caret, range, &text[start..text.len() - tail])?;
            *caret = buffer.caret_after(text.len());
            Ok(change)
        });
    }

    fn edit(
        &mut self,
        id: u64,
        record: bool,
        apply: impl FnOnce(&mut Buffer, &mut Caret) -> Result<Option<Change>>,
    ) {
        self.change(id, |buffer, cursor| {
            let before = cursor.caret();
            let mut caret = before;
            let change = apply(buffer, &mut caret)?;
            if record && let Some(edit) = &change {
                buffer.remember(edit, before, caret, false);
            }
            match cursor {
                Cursor::Plain(cursor) => {
                    cursor.anchor = None;
                    cursor.caret = caret;
                }
                Cursor::Vim(view) => view.place(buffer, caret.position..caret.position)?,
            }
            Ok(change)
        });
    }

    /// Standard edits and Vim commands share one undo history. Vim records
    /// its own grouped edits before returning the change for peer rebasing.
    fn change(
        &mut self,
        id: u64,
        apply: impl FnOnce(&mut Buffer, &mut Cursor) -> Result<Option<Change>>,
    ) {
        let peers: Vec<_> = self
            .views
            .keys()
            .copied()
            .filter(|&other| other != id)
            .map(|other| {
                let anchor = self.views[&other]
                    .anchor()
                    .map(|p| self.buffer.byte_offset(p).expect("valid selection"));
                (other, self.caret(other), anchor)
            })
            .collect();
        let cursor = self.views.get_mut(&id).expect("live composer");
        let Some(change) = apply(&mut self.buffer, cursor).expect("valid composer caret") else {
            return;
        };
        let rebase = |byte| self.buffer.caret_after(change.rebase(byte)).position;
        for (other, offset, anchor) in peers {
            let position = rebase(offset);
            let anchor = anchor.map(rebase);
            match self.views.get_mut(&other).unwrap() {
                Cursor::Plain(cursor) => {
                    cursor.caret.position = position;
                    cursor.anchor = anchor;
                }
                Cursor::Vim(view) => view.rebase(&self.buffer, position, anchor),
            }
        }
    }
}
