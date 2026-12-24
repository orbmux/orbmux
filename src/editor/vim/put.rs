use super::{Buffer, Caret, Change, Direction, Mode, Position, Span, View};
use anyhow::Result;

// A count can saturate at usize::MAX. Limit amplification before allocating
// while still permitting a single copy of any existing capture.
const MAX_REPEATED_BYTES: usize = 8 * 1024 * 1024;

impl View {
    pub(super) fn put(
        &mut self,
        buffer: &mut Buffer,
        after: bool,
        count: usize,
    ) -> Result<Option<Change>> {
        let Some(register) = &buffer.unnamed else {
            return Ok(None);
        };
        if register.text.is_empty() || count == 0 {
            return Ok(None);
        }
        // Check before allocating. replace() will also account for the range
        // being overwritten and any added line separators.
        let bytes = register.text.len().saturating_mul(count);
        buffer.check_size(bytes)?;
        if count > 1 && bytes > MAX_REPEATED_BYTES {
            return Ok(None);
        }
        let linewise = register.linewise;
        let mut text = register.text.repeat(count);
        let cursor = self.caret.position;
        let mut replaced = None;
        let selection = self.selection(buffer)?;
        let first_line = selection
            .as_ref()
            .map_or(cursor.line + usize::from(after), |r| r.start.line + 1);
        let range = if let Some(range) = selection {
            if after && !range.is_empty() {
                replaced = Some(Span::characters(range.clone()).capture(buffer)?);
            }
            if linewise {
                // Split the current line around the inserted whole lines.
                text.insert(0, '\n');
            }
            range
        } else {
            let at = if linewise && first_line > buffer.last_line() {
                // At EOF the separator belongs before the first inserted line.
                text.pop();
                text.insert(0, '\n');
                buffer.line_end(cursor.line)
            } else if linewise {
                Position {
                    line: first_line,
                    grapheme: 0,
                }
            } else if after {
                buffer.after_character(cursor)
            } else {
                cursor
            };
            at..at
        };

        let start = buffer.byte_offset(range.start)?;
        let change = buffer.replace(&mut self.caret, range, &text)?;
        let target = if linewise {
            Caret::at(first_line, buffer.first_nonblank(first_line).grapheme)
        } else {
            // Land on the last inserted character, or the first for multiline
            // text. Segment after the splice in case adjacent graphemes joined.
            let offset = if text.contains('\n') {
                text.chars().next().unwrap().len_utf8()
            } else {
                text.len()
            };
            let mut end = buffer.caret_after(start + offset);
            buffer.move_caret(&mut end, Direction::Left)?;
            end
        };
        self.caret = buffer.normal_cursor(target);
        self.mode = Mode::Normal;
        if let Some(replaced) = replaced {
            buffer.unnamed = Some(replaced);
        }
        Ok(change)
    }
}

#[cfg(test)]
mod tests;
