use super::{Buffer, Caret, Position, word::Word};

#[derive(Clone, Copy)]
pub(super) enum Motion {
    Left,
    Right,
    Up,
    Down,
    Start,
    End,
    First,
    Last,
    Enter,
    Lines,
    Word(Word),
}

impl Motion {
    pub(super) fn from_key(key: char) -> Option<Self> {
        Some(match key {
            'h' => Self::Left,
            'l' => Self::Right,
            'k' => Self::Up,
            'j' => Self::Down,
            '0' => Self::Start,
            '$' => Self::End,
            'G' => Self::Last,
            '\n' => Self::Enter,
            'w' => Self::Word(Word::Forward),
            'b' => Self::Word(Word::Backward),
            'e' => Self::Word(Word::End),
            _ => return None,
        })
    }

    /// Keep the boundary after the last grapheme available to operators.
    /// A blocked motion must cancel the operator, including a pending change.
    pub(super) fn target(
        self,
        buffer: &Buffer,
        caret: Caret,
        count: Option<usize>,
    ) -> Option<Caret> {
        let Position { line, grapheme } = caret.position;
        let n = count.unwrap_or(1);
        let down = |steps| line.saturating_add(steps).min(buffer.last_line());
        let at = |pos: Position| Caret::at(pos.line, pos.grapheme);
        Some(match self {
            Self::Left => Caret::at(line, grapheme.saturating_sub(n)),
            Self::Right => Caret::at(
                line,
                grapheme
                    .saturating_add(n)
                    .min(buffer.line_end(line).grapheme),
            ),
            Self::Start => Caret::at(line, 0),
            Self::End | Self::Lines => {
                let target = down(n - 1);
                if n > 1 && target == line {
                    return None;
                }
                Caret {
                    position: buffer.line_end(target),
                    preferred_column: Some(usize::MAX),
                }
            }
            Self::Up if line == 0 => return None,
            Self::Down | Self::Enter if line == buffer.last_line() => return None,
            Self::Up => buffer.vertical(caret, line.saturating_sub(n)),
            Self::Down => buffer.vertical(caret, down(n)),
            Self::First | Self::Last => {
                let line = match count {
                    Some(number) => (number - 1).min(buffer.last_line()),
                    None if matches!(self, Self::First) => 0,
                    None => buffer.last_line(),
                };
                buffer.vertical(caret, line)
            }
            Self::Enter => buffer.normal_cursor(at(buffer.first_nonblank(down(n)))),
            Self::Word(word) => at(word.target(buffer, caret.position, n)),
        })
    }
}
