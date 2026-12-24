//! Vim key interpretation for one view of a native buffer.

use super::{Buffer, Caret, Change, Direction, Position};
use anyhow::Result;
use command::{Command, Pending};
use motion::Motion;
use operator::Span;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

mod command;
mod document;
pub(crate) use document::Document;
mod motion;
mod operator;
mod put;
mod word;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Mode {
    Normal,
    Insert,
    Visual { anchor: Position },
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Key<'a> {
    Char(char),
    Escape,
    Enter,
    Backspace,
    Delete,
    CtrlR,
    Paste(&'a str),
}

impl Key<'_> {
    /// Movement, selection and yank are available on a read-only view.
    pub fn allowed_read_only(self) -> bool {
        match self {
            Self::Escape | Self::Enter | Self::Char('0'..='9' | 'g' | 'v' | 'y') => true,
            Self::Char(c) => Motion::from_key(c).is_some(),
            _ => false,
        }
    }
}

pub(crate) struct View {
    mode: Mode,
    caret: Caret,
    pending: Pending,
    insert: Option<InsertRun>,
    observed: super::history::Stamp,
}

/// Only the view that started an uninterrupted Insert can extend its step.
#[derive(Clone, Copy)]
struct InsertRun {
    origin: Caret,
    extend: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operator {
    Delete,
    Change,
    Yank,
}

impl Buffer {
    fn last_line(&self) -> usize {
        self.text().matches('\n').count()
    }

    fn first_nonblank(&self, line: usize) -> Position {
        let grapheme = self
            .line(line)
            .unwrap()
            .1
            .graphemes(true)
            .take_while(|g| matches!(*g, " " | "\t"))
            .count();
        Position { line, grapheme }
    }

    fn after_character(&self, at: Position) -> Position {
        let end = self.line_end(at.line);
        Position {
            grapheme: (at.grapheme + 1).min(end.grapheme),
            ..at
        }
    }

    fn normal_cursor(&self, mut caret: Caret) -> Caret {
        let last = self
            .line_end(caret.position.line)
            .grapheme
            .saturating_sub(1);
        caret.position.grapheme = caret.position.grapheme.min(last);
        caret
    }
}

impl View {
    pub fn new(buffer: &Buffer, caret: Caret) -> Result<Self> {
        buffer.byte_offset(caret.position)?;
        Ok(Self {
            mode: Mode::Normal,
            caret: buffer.normal_cursor(caret),
            pending: Pending::default(),
            insert: None,
            observed: buffer.stamp(),
        })
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn idle_normal(&self) -> bool {
        self.mode == Mode::Normal && self.pending.idle()
    }

    pub fn caret(&self) -> Caret {
        self.caret
    }

    /// Host edits and formatter selections arrive as half-open ranges.
    /// An external edit ends the previous Insert group but keeps typing active.
    pub(super) fn place(&mut self, buffer: &Buffer, range: Range<Position>) -> Result<()> {
        self.pending = Pending::default();
        self.insert = None;
        self.observed = buffer.stamp();
        let mut caret = Caret::at(range.end.line, range.end.grapheme);
        if !range.is_empty() {
            buffer.move_caret(&mut caret, Direction::Left)?;
            self.mode = Mode::Visual {
                anchor: range.start,
            };
        } else if self.mode != Mode::Insert {
            self.mode = Mode::Normal;
            caret = buffer.normal_cursor(caret);
        }
        self.caret = caret;
        Ok(())
    }

    /// A peer changed the document. Preserve the view's vertical goal and
    /// rebase both inclusive Visual endpoints against the new buffer.
    pub(super) fn rebase(&mut self, buffer: &Buffer, position: Position, anchor: Option<Position>) {
        self.caret.position = position;
        if let Some(anchor) = anchor {
            self.mode = Mode::Visual { anchor };
        } else if self.mode == Mode::Normal {
            self.caret = buffer.normal_cursor(self.caret);
        }
        self.insert = None;
        self.observed = buffer.stamp();
    }

    /// Visual endpoints are inclusive, including a selected line break.
    pub fn selection(&self, buffer: &Buffer) -> Result<Option<Range<Position>>> {
        let Mode::Visual { anchor } = self.mode else {
            return Ok(None);
        };
        let cursor = self.caret.position;
        let last = anchor.max(cursor);
        let mut end = Caret::at(last.line, last.grapheme);
        buffer.move_caret(&mut end, Direction::Right)?;
        Ok(Some(anchor.min(cursor)..end.position))
    }

    /// Return a reversal record only for keys that actually change the text.
    pub fn input(&mut self, buffer: &mut Buffer, key: Key<'_>) -> Result<Option<Change>> {
        if self.observed != buffer.stamp() {
            self.sync_view(buffer);
        }
        let result = self.apply(buffer, key);
        self.observed = buffer.stamp();
        result
    }

    // Another view may have shortened or deleted either end of a selection.
    fn sync_view(&mut self, buffer: &Buffer) {
        let last = buffer.last_line();
        let clamp = |pos: Position| {
            let line = pos.line.min(last);
            Position {
                line,
                grapheme: pos.grapheme.min(buffer.line_end(line).grapheme),
            }
        };
        self.insert = None;
        self.caret.position = clamp(self.caret.position);
        match &mut self.mode {
            Mode::Normal => self.caret = buffer.normal_cursor(self.caret),
            Mode::Visual { anchor } => *anchor = clamp(*anchor),
            Mode::Insert => {}
        }
    }

    fn apply(&mut self, buffer: &mut Buffer, key: Key<'_>) -> Result<Option<Change>> {
        if self.mode == Mode::Normal && matches!(key, Key::Char('u') | Key::CtrlR) {
            let Some(count) = self.pending.history_count() else {
                return Ok(None);
            };
            let change = buffer.traverse(&mut self.caret, matches!(key, Key::CtrlR), count);
            // A standard composer sharing this buffer can record an insertion
            // point past the last character, which is not a Normal cursor.
            self.caret = buffer.normal_cursor(self.caret);
            return Ok(change);
        }
        let run = self.insert;
        let paste = matches!(key, Key::Paste(_));
        let before = match self.mode {
            Mode::Visual { anchor } => {
                buffer.normal_cursor(Caret::at(anchor.line, anchor.grapheme))
            }
            Mode::Insert => match run {
                Some(r) if !paste || !r.extend => r.origin,
                _ => self.insert_cursor(),
            },
            Mode::Normal => self.caret,
        };
        let change = self.dispatch(buffer, key)?;
        let mut extend = run.is_some_and(|r| r.extend);
        let mut origin = before;
        if let Some(edit) = &change {
            let after = if self.mode == Mode::Insert {
                self.insert_cursor()
            } else {
                self.caret
            };
            extend = buffer.remember(edit, before, after, extend && !paste);
            if paste {
                origin = after;
                extend = false;
            }
        }
        self.insert = (self.mode == Mode::Insert).then_some(InsertRun { origin, extend });
        Ok(change)
    }

    fn dispatch(&mut self, buffer: &mut Buffer, key: Key<'_>) -> Result<Option<Change>> {
        match key {
            Key::Escape => {
                self.pending = Pending::default();
                if self.mode == Mode::Insert {
                    self.leave_insert();
                } else {
                    self.mode = Mode::Normal;
                    self.caret = buffer.normal_cursor(self.caret);
                }
                Ok(None)
            }
            Key::Paste(text) => self.paste(buffer, text),
            _ if self.mode == Mode::Insert => match key {
                Key::Char(c) if !c.is_control() || c == '\t' => {
                    buffer.insert(&mut self.caret, c.encode_utf8(&mut [0; 4]))
                }
                Key::Enter => buffer.newline(&mut self.caret),
                Key::Backspace => buffer.backspace(&mut self.caret),
                Key::Delete => buffer.delete_forward(&mut self.caret),
                _ => Ok(None),
            },
            Key::Char(c) => self.command(buffer, c),
            Key::Enter => self.command(buffer, '\n'),
            Key::Delete | Key::Backspace | Key::CtrlR => {
                self.pending = Pending::default();
                Ok(None)
            }
        }
    }

    fn command(&mut self, buffer: &mut Buffer, key: char) -> Result<Option<Change>> {
        match self.pending.feed(self.mode, key) {
            Some(Command::Put { after, count }) => return self.put(buffer, after, count),
            Some(Command::Insert(c)) => return self.begin_insert(buffer, c),
            Some(Command::Visual) if self.mode == Mode::Normal => {
                self.mode = Mode::Visual {
                    anchor: self.caret.position,
                };
            }
            Some(Command::Visual) => {
                self.mode = Mode::Normal;
                self.caret = buffer.normal_cursor(self.caret);
            }
            Some(Command::Selection(op)) => {
                if let Some(range) = self.selection(buffer)? {
                    self.mode = Mode::Normal;
                    return self.operate(buffer, op, Span::characters(range));
                }
            }
            Some(Command::Operate(op, motion, count)) => {
                if let Some(span) = Span::motion(buffer, self.caret, op, motion, count) {
                    return self.operate(buffer, op, span);
                } else if matches!(motion, Motion::Word(word::Word::Backward)) {
                    self.caret = Caret::at(0, 0);
                }
            }
            Some(Command::Move(motion, count)) => {
                if let Some(target) = motion.target(buffer, self.caret, count) {
                    self.caret = if self.mode == Mode::Normal {
                        buffer.normal_cursor(target)
                    } else {
                        target
                    };
                }
            }
            None => {}
        }
        Ok(None)
    }

    fn begin_insert(&mut self, buffer: &mut Buffer, command: char) -> Result<Option<Change>> {
        let pos = self.caret.position;
        let mut at = match command {
            'a' => buffer.after_character(pos),
            'I' => buffer.first_nonblank(pos.line),
            'A' | 'o' => buffer.line_end(pos.line),
            'O' => Position {
                line: pos.line,
                grapheme: 0,
            },
            _ => pos,
        };
        let mut change = None;
        if matches!(command, 'o' | 'O') {
            change = buffer.replace(&mut self.caret, at..at, "\n")?;
            at = Position {
                line: pos.line + usize::from(command == 'o'),
                grapheme: 0,
            };
        }
        self.caret = Caret::at(at.line, at.grapheme);
        self.mode = Mode::Insert;
        Ok(change)
    }

    fn insert_cursor(&self) -> Caret {
        let pos = self.caret.position;
        Caret::at(pos.line, pos.grapheme.saturating_sub(1))
    }

    fn leave_insert(&mut self) {
        self.caret = self.insert_cursor();
        self.mode = Mode::Normal;
    }

    fn paste(&mut self, buffer: &mut Buffer, text: &str) -> Result<Option<Change>> {
        self.pending = Pending::default();
        let pos = self.caret.position;
        if self.mode == Mode::Insert {
            return buffer.paste(&mut self.caret, pos..pos, text);
        }
        let (range, replaced) = if let Some(range) = self.selection(buffer)? {
            let replaced = Span::characters(range.clone()).capture(buffer)?;
            (range, Some(replaced))
        } else {
            let at = buffer.after_character(pos);
            (at..at, None)
        };
        let end = range.end;
        let change = buffer.paste(&mut self.caret, range, text)?;
        if let Some(replaced) = replaced {
            buffer.unnamed = Some(replaced);
            if change.is_none() {
                self.caret = Caret::at(end.line, end.grapheme);
            }
        }
        if text.is_empty() {
            self.mode = Mode::Normal;
            self.caret = buffer.normal_cursor(self.caret);
        } else {
            self.leave_insert();
        }
        Ok(change)
    }
}

#[cfg(test)]
mod tests;
