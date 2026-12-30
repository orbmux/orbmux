//! Native editor for multiline text. Each view supplies its own caret.

use anyhow::{Context, Result, ensure};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

pub(crate) mod composer;
mod history;
pub(crate) mod vim;

/// A zero-based boundary between graphemes on a logical line.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Position {
    pub line: usize,
    pub grapheme: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Caret {
    pub position: Position,
    // Only vertical movement carries a goal across shorter lines.
    preferred_column: Option<usize>,
}

#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Caret {
    pub fn at(line: usize, grapheme: usize) -> Self {
        Self {
            position: Position { line, grapheme },
            preferred_column: None,
        }
    }
}

pub(crate) struct Buffer {
    text: String,
    max_bytes: Option<usize>,
    id: Uuid,
    revision: u64,
    latest_edit: u64,
    unnamed: Option<Register>,
    history: history::History,
}

/// Private to one buffer, including when several views share it.
struct Register {
    text: String,
    linewise: bool,
}

/// A splice may end inside a newly formed grapheme. Retain the exact bytes
/// so the inverse never needs to address a partial grapheme through the API.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "Direct reversal needs the original buffer, predecessor and caret"
    )
)]
pub(crate) struct Change {
    buffer: Uuid,
    id: u64,
    predecessor: u64,
    before: Caret,
    splice: Splice,
    // A batch or counted undo can span untouched text between edits.
    // Reversal uses the combined splice, peer cursors follow each step.
    steps: Vec<EditRange>,
}

#[derive(Clone)]
struct Splice {
    start: usize,
    removed: String,
    inserted: String,
}

#[derive(Clone, Copy)]
struct EditRange {
    start: usize,
    old_end: usize,
    new_end: usize,
}

impl Splice {
    fn extent(&self) -> EditRange {
        EditRange {
            start: self.start,
            old_end: self.start + self.removed.len(),
            new_end: self.start + self.inserted.len(),
        }
    }
}

impl EditRange {
    fn rebase(&self, byte: usize) -> usize {
        if byte < self.start {
            byte
        } else {
            self.new_end + byte.saturating_sub(self.old_end)
        }
    }
}

impl Change {
    fn rebase(&self, byte: usize) -> usize {
        if self.steps.is_empty() {
            return self.splice.extent().rebase(byte);
        }
        self.steps.iter().fold(byte, |at, step| step.rebase(at))
    }
}

impl Buffer {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            max_bytes: None,
            id: Uuid::new_v4(),
            revision: 0,
            latest_edit: 0,
            unnamed: None,
            history: history::History::default(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    fn check_size(&self, bytes: usize) -> Result<()> {
        if let Some(limit) = self.max_bytes {
            ensure!(bytes <= limit, "Buffer limit exceeded ({limit} bytes)");
        }
        Ok(())
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "Plugin buffers use grouped Vim undo instead of direct reversal"
        )
    )]
    pub fn reverse(&mut self, caret: &mut Caret, change: &Change) -> Result<()> {
        ensure!(change.buffer == self.id, "change belongs to another buffer");
        ensure!(
            change.id == self.latest_edit,
            "change is not the latest edit"
        );
        change.splice.revert_in(&mut self.text, 0);
        // Walk back through edit identities while observers see a new revision.
        self.latest_edit = change.predecessor;
        self.revision += 1;
        *caret = change.before;
        Ok(())
    }

    pub fn move_caret(&self, caret: &mut Caret, direction: Direction) -> Result<()> {
        let Position { line, grapheme } = caret.position;
        let byte = self.byte_offset(caret.position)?;
        *caret = match direction {
            Direction::Left if grapheme > 0 => Caret::at(line, grapheme - 1),
            Direction::Left if line > 0 => {
                let (_, prev) = self.line(line - 1).unwrap();
                Caret::at(line - 1, prev.graphemes(true).count())
            }
            Direction::Right if byte < self.text.len() => {
                let rest = &self.text[byte..];
                if rest.starts_with('\n') || rest.starts_with("\r\n") {
                    Caret::at(line + 1, 0)
                } else {
                    Caret::at(line, grapheme + 1)
                }
            }
            Direction::Left | Direction::Right => return Ok(()),
            Direction::Up | Direction::Down => {
                let target = match direction {
                    Direction::Up if line == 0 => return Ok(()),
                    Direction::Up => line - 1,
                    _ => line + 1,
                };
                self.vertical(*caret, target)
            }
        };
        Ok(())
    }

    /// Resolve a vertical jump in one step, retaining the goal on short lines.
    fn vertical(&self, caret: Caret, target: usize) -> Caret {
        let Some((_, dest)) = self.line(target) else {
            return caret;
        };
        let goal = caret.preferred_column.unwrap_or_else(|| {
            let pos = caret.position;
            let (_, line) = self.line(pos.line).unwrap();
            line.graphemes(true)
                .take(pos.grapheme)
                .map(cell_width)
                .sum()
        });
        let mut column = 0;
        let grapheme = dest
            .graphemes(true)
            .take_while(|cluster| {
                column += cell_width(cluster);
                column <= goal
            })
            .count();
        Caret {
            position: Position {
                line: target,
                grapheme,
            },
            preferred_column: Some(goal),
        }
    }

    pub fn insert(&mut self, caret: &mut Caret, text: &str) -> Result<Option<Change>> {
        self.replace(caret, caret.position..caret.position, text)
    }

    pub fn newline(&mut self, caret: &mut Caret) -> Result<Option<Change>> {
        self.insert(caret, "\n")
    }

    pub fn backspace(&mut self, caret: &mut Caret) -> Result<Option<Change>> {
        let mut previous = *caret;
        self.move_caret(&mut previous, Direction::Left)?;
        self.replace(caret, previous.position..caret.position, "")
    }

    pub fn delete_forward(&mut self, caret: &mut Caret) -> Result<Option<Change>> {
        let mut next = *caret;
        self.move_caret(&mut next, Direction::Right)?;
        self.replace(caret, caret.position..next.position, "")
    }

    /// Return the line's starting byte and contents, including empty final lines.
    fn line(&self, index: usize) -> Option<(usize, &str)> {
        let start = match index {
            0 => 0,
            n => self.text.match_indices('\n').nth(n - 1)?.0 + 1,
        };
        // lines() strips LF and CRLF, and omits the final empty line.
        Some((start, self.text[start..].lines().next().unwrap_or_default()))
    }

    fn line_end(&self, line: usize) -> Position {
        Position {
            line,
            grapheme: self.line(line).unwrap().1.graphemes(true).count(),
        }
    }

    fn byte_offset(&self, position: Position) -> Result<usize> {
        let (start, line) = self.line(position.line).context("line out of bounds")?;
        let offset = line
            .grapheme_indices(true)
            .map(|(byte, _)| byte)
            .chain([line.len()])
            .nth(position.grapheme)
            .context("grapheme out of bounds")?;
        Ok(start + offset)
    }

    fn caret_after(&self, byte: usize) -> Caret {
        let prefix = &self.text[..byte];
        let line = prefix.matches('\n').count();
        if prefix.ends_with('\r') && self.text[byte..].starts_with('\n') {
            return Caret::at(line + 1, 0);
        }
        let start = prefix.rfind('\n').map_or(0, |i| i + 1);
        // The edit may have joined the next grapheme. Segment with the suffix
        // present, then advance over any cluster straddling the splice.
        let grapheme = self.text[start..]
            .grapheme_indices(true)
            .take_while(|&(i, _)| start + i < byte)
            .count();
        Caret::at(line, grapheme)
    }

    pub fn paste(
        &mut self,
        caret: &mut Caret,
        range: Range<Position>,
        text: &str,
    ) -> Result<Option<Change>> {
        if !text.contains('\r') {
            return self.replace(caret, range, text);
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        self.replace(caret, range, &text)
    }

    pub fn replace(
        &mut self,
        caret: &mut Caret,
        range: Range<Position>,
        text: &str,
    ) -> Result<Option<Change>> {
        let start = self.byte_offset(range.start)?;
        let end = if range.start == range.end {
            start
        } else {
            self.byte_offset(range.end)?
        };
        ensure!(start <= end, "reversed edit range");
        self.check_size((self.text.len() - (end - start)).saturating_add(text.len()))?;
        if caret.position != range.start && caret.position != range.end {
            self.byte_offset(caret.position)?;
        }
        if &self.text[start..end] == text {
            return Ok(None);
        }
        let splice = Splice {
            start,
            removed: self.text[start..end].to_owned(),
            inserted: text.to_owned(),
        };
        self.text.replace_range(start..end, text);
        let change = self.commit(*caret, splice);
        *caret = self.caret_after(start + text.len());
        Ok(Some(change))
    }

    fn commit(&mut self, before: Caret, splice: Splice) -> Change {
        self.revision += 1;
        let id = self.revision();
        let predecessor = std::mem::replace(&mut self.latest_edit, id);
        Change {
            buffer: self.id,
            id,
            predecessor,
            before,
            splice,
            steps: Vec::new(),
        }
    }
}

fn cell_width(cluster: &str) -> usize {
    if cluster == "\t" { 4 } else { cluster.width() }
}

#[cfg(test)]
mod tests;
