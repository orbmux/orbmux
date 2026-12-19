use super::word::{self, Word};
use super::{Buffer, Caret, Change, Mode, Motion, Operator, Position, View};
use crate::editor::Register;
use anyhow::Result;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// For linewise spans the final delimiter is resolved separately. Deleting
/// that line, changing its contents and yanking it need different delimiters.
pub(super) struct Span {
    range: Range<Position>,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Characters,
    Lines,
    // An exclusive motion ending at column zero becomes a line operation
    // and leaves the cursor on the first nonblank after deletion.
    ToColumnZero(Position),
}

impl Span {
    pub(super) fn characters(range: Range<Position>) -> Self {
        Self {
            range,
            kind: Kind::Characters,
        }
    }

    fn lines(buffer: &Buffer, first: usize, last: usize) -> Self {
        Self {
            range: Position {
                line: first,
                grapheme: 0,
            }..buffer.line_end(last),
            kind: Kind::Lines,
        }
    }

    pub(super) fn motion(
        buffer: &Buffer,
        caret: Caret,
        op: Operator,
        motion: Motion,
        count: Option<usize>,
    ) -> Option<Self> {
        let from = caret.position;
        let motion = match motion {
            Motion::Word(Word::Forward)
                if op == Operator::Change && word::on_word(buffer, from) =>
            {
                Motion::Word(Word::Change)
            }
            Motion::Word(Word::Forward) => Motion::Word(Word::Delete),
            other => other,
        };
        let to = match motion {
            Motion::Word(Word::Backward) => word::previous(buffer, from, count.unwrap_or(1))?,
            _ => motion.target(buffer, caret, count)?.position,
        };
        let start = from.min(to);
        let mut end = from.max(to);
        match motion {
            Motion::Up
            | Motion::Down
            | Motion::Enter
            | Motion::First
            | Motion::Last
            | Motion::Lines => {
                return Some(Self::lines(buffer, start.line, end.line));
            }
            Motion::Word(Word::End | Word::Change) => end = buffer.after_character(end),
            Motion::End => {} // Already at the exclusive line end.
            _ if end.line > start.line && end.grapheme == 0 => {
                // An exclusive motion to column zero stops on the previous line.
                if start <= buffer.first_nonblank(start.line) {
                    let mut lines = Self::lines(buffer, start.line, end.line - 1);
                    lines.kind = Kind::ToColumnZero(start);
                    return Some(lines);
                }
                end = buffer.line_end(end.line - 1);
            }
            _ => {}
        }

        // Deleting across complete lines also removes the final line break.
        if op == Operator::Delete
            && start.line < end.line
            && start <= buffer.first_nonblank(start.line)
            && buffer
                .line(end.line)
                .unwrap()
                .1
                .graphemes(true)
                .skip(end.grapheme)
                .all(|g| matches!(g, " " | "\t"))
        {
            return Some(Self::lines(buffer, start.line, end.line));
        }
        Some(Self::characters(start..end))
    }

    pub(super) fn capture(&self, buffer: &Buffer) -> Result<Register> {
        let start = buffer.byte_offset(self.range.start)?;
        let end = buffer.byte_offset(self.range.end)?;
        let mut text = buffer.text()[start..end].to_owned();
        let linewise = self.kind != Kind::Characters;
        if linewise {
            text.push('\n');
        }
        Ok(Register { text, linewise })
    }
}

impl View {
    pub(super) fn operate(
        &mut self,
        buffer: &mut Buffer,
        op: Operator,
        span: Span,
    ) -> Result<Option<Change>> {
        let start = span.range.start;
        if span.kind == Kind::Characters && span.range.is_empty() && op != Operator::Change {
            self.caret = buffer.normal_cursor(self.caret);
            return Ok(None);
        }
        let captured = span.capture(buffer)?;
        let mut range = span.range;
        if op == Operator::Yank {
            let target = match span.kind {
                Kind::ToColumnZero(pos) => Caret::at(pos.line, pos.grapheme),
                Kind::Lines => buffer.vertical(self.caret, start.line),
                Kind::Characters => Caret::at(start.line, start.grapheme),
            };
            self.caret = buffer.normal_cursor(target);
            buffer.unnamed = Some(captured);
            return Ok(None);
        }

        let mut destination = None;
        if captured.linewise && op == Operator::Delete {
            let survivor = if range.end.line < buffer.last_line() {
                range.end = Position {
                    line: range.end.line + 1,
                    grapheme: 0,
                };
                range.end.line
            } else if start.line > 0 {
                range.start = buffer.line_end(start.line - 1);
                range.start.line
            } else {
                0
            };
            let mut cursor = if matches!(span.kind, Kind::ToColumnZero(_)) {
                Caret::at(survivor, buffer.first_nonblank(survivor).grapheme)
            } else {
                buffer.vertical(self.caret, survivor)
            };
            cursor.position.line = range.start.line;
            destination = Some(cursor);
        }
        let change = buffer.replace(&mut self.caret, range, "")?;
        if !captured.text.is_empty() {
            buffer.unnamed = Some(captured);
        }
        if op == Operator::Change {
            if change.is_none() {
                self.caret = Caret::at(start.line, start.grapheme);
            }
            self.mode = Mode::Insert;
        } else {
            self.caret = buffer.normal_cursor(destination.unwrap_or(self.caret));
        }
        Ok(change)
    }
}
