use crate::editor::{Buffer, Position};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug)]
pub(super) enum Word {
    Forward,
    Backward,
    End,
    /// Like e, but cw counts the current word even on its last character.
    Change,
    /// Operator-pending w stops before a line break on its last step.
    Delete,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Break,
    Space,
    Keyword { wide: bool },
    Symbol { wide: bool },
}

fn class(cluster: &str) -> Class {
    if cluster.ends_with('\n') {
        return Class::Break;
    }
    // Keep wide words (e.g. Han text) and emoji separate from adjacent
    // identifiers and punctuation without splitting a grapheme.
    let wide = cluster.width() > 1;
    match cluster.chars().next().unwrap() {
        c if c.is_whitespace() => Class::Space,
        c if c.is_alphanumeric() || c == '_' => Class::Keyword { wide },
        _ => Class::Symbol { wide },
    }
}

impl Class {
    fn nonblank(self) -> bool {
        !matches!(self, Self::Space | Self::Break)
    }

    fn starts_word(self, previous: Self) -> bool {
        (self.nonblank() && self != previous) || (self == Self::Break && previous == Self::Break)
    }
}

fn cells(text: &str) -> impl DoubleEndedIterator<Item = (usize, Class)> {
    text.grapheme_indices(true).map(|(i, g)| (i, class(g)))
}

pub(super) fn previous(buffer: &Buffer, from: Position, mut count: usize) -> Option<Position> {
    let start = buffer.byte_offset(from).expect("valid word motion origin");
    let mut left = cells(&buffer.text()[..start]).rev().peekable();
    while let Some((i, current)) = left.next() {
        let previous = left.peek().map_or(Class::Break, |&(_, c)| c);
        if current.starts_word(previous) {
            if count == 1 {
                return Some(buffer.caret_after(i).position);
            }
            // A blank first line is a separate word stop. Another step
            // from there fails, cancelling a pending operator.
            if i == 0 && current == Class::Break {
                return None;
            }
            count -= 1;
        }
    }
    (start != 0).then_some(Position {
        line: 0,
        grapheme: 0,
    })
}

impl Word {
    pub(super) fn target(self, buffer: &Buffer, from: Position, mut count: usize) -> Position {
        if matches!(self, Self::Backward) {
            return previous(buffer, from, count).unwrap_or(Position {
                line: 0,
                grapheme: 0,
            });
        }
        let text = buffer.text();
        let start = buffer.byte_offset(from).expect("valid word motion origin");
        let find_end = matches!(self, Self::End | Self::Change);
        let mut right = cells(&text[start..]).peekable();
        let mut previous = Class::Break;
        while let Some((i, current)) = right.next() {
            let stop = if find_end {
                (i > 0 || matches!(self, Self::Change))
                    && current.nonblank()
                    && right.peek().is_none_or(|&(_, c)| c != current)
            } else {
                i > 0 && current.starts_word(previous)
            };
            if stop {
                if count == 1 {
                    return buffer.caret_after(start + i).position;
                }
                count -= 1;
            }
            if matches!(self, Self::Delete) && count == 1 && current == Class::Break {
                // On an empty line dw removes only the break, preserving
                // indentation on the following line.
                let end = if previous == Class::Break {
                    right.peek().map_or(text.len(), |&(j, _)| start + j)
                } else {
                    start + i
                };
                return buffer.caret_after(end).position;
            }
            previous = current;
        }

        let mut end = buffer.caret_after(text.len()).position;
        if find_end {
            end.grapheme = end.grapheme.saturating_sub(1);
        }
        end
    }
}

pub(super) fn on_word(buffer: &Buffer, at: Position) -> bool {
    let byte = buffer.byte_offset(at).expect("valid word motion origin");
    cells(&buffer.text()[byte..])
        .next()
        .is_some_and(|(_, c)| c.nonblank())
}

#[cfg(test)]
mod tests {
    use super::{Buffer, Position, Word::*, on_word};

    fn pos(line: usize, grapheme: usize) -> Position {
        Position { line, grapheme }
    }

    #[test]
    fn counted_words_keep_underscores_and_group_punctuation() {
        let b = Buffer::new("foo_bar..baz 45");
        assert_eq!(Forward.target(&b, pos(0, 0), 2), pos(0, 9));
        assert_eq!(End.target(&b, pos(0, 9), 1), pos(0, 11));
        assert_eq!(Backward.target(&b, pos(0, 11), 2), pos(0, 7));
        assert_eq!(End.target(&b, pos(0, 6), 1), pos(0, 8));
    }

    #[test]
    fn accents_and_joined_emoji_move_as_whole_graphemes() {
        let b = Buffer::new("e\u{301}λ👩‍💻..界面abc");
        assert_eq!(Forward.target(&b, pos(0, 0), 1), pos(0, 2));
        assert_eq!(Backward.target(&b, pos(0, 3), 1), pos(0, 2));
        assert_eq!(End.target(&b, pos(0, 1), 2), pos(0, 4));
        assert_eq!(Forward.target(&b, pos(0, 5), 1), pos(0, 7));
    }

    #[test]
    fn only_word_starts_stop_on_empty_lines() {
        let b = Buffer::new("ab\r\n\r\n \t\ncd\n");
        assert_eq!(Forward.target(&b, pos(0, 0), 1), pos(1, 0));
        assert_eq!(Forward.target(&b, pos(1, 0), 1), pos(3, 0));
        assert_eq!(Backward.target(&b, pos(3, 0), 1), pos(1, 0));
        assert_eq!(End.target(&b, pos(0, 1), 1), pos(3, 1));
        assert_eq!(Forward.target(&b, pos(3, 0), 1), pos(4, 0));
    }

    #[test]
    fn excessive_counts_reach_document_edges_and_preserve_exclusive_end() {
        let b = Buffer::new("abc  ");
        assert_eq!(Forward.target(&b, pos(0, 0), usize::MAX), pos(0, 5));
        assert_eq!(End.target(&b, pos(0, 0), usize::MAX), pos(0, 4));
        assert_eq!(Backward.target(&b, pos(0, 4), usize::MAX), pos(0, 0));
    }

    #[test]
    fn change_word_includes_the_current_end_even_on_a_single_letter() {
        let b = Buffer::new("a bc!\n");
        assert!(on_word(&b, pos(0, 0)));
        assert!(!on_word(&b, pos(0, 1)));
        assert!(on_word(&b, pos(0, 4)));
        assert!(!on_word(&b, pos(1, 0)));
        assert_eq!(Change.target(&b, pos(0, 0), 1), pos(0, 0));
        assert_eq!(Change.target(&b, pos(0, 0), 2), pos(0, 3));
        assert_eq!(End.target(&b, pos(0, 0), 1), pos(0, 3));
    }

    #[test]
    fn delete_word_stops_at_the_final_line_break_except_on_an_empty_line() {
        let b = Buffer::new("ab  \r\ncd\n\n  ef");
        assert_eq!(Delete.target(&b, pos(0, 0), 1), pos(0, 4));
        assert_eq!(Delete.target(&b, pos(0, 0), 2), pos(1, 2));
        assert_eq!(Delete.target(&b, pos(2, 0), 1), pos(3, 0));
        let b = Buffer::new("ab\rcd");
        assert_eq!(Delete.target(&b, pos(0, 0), 1), pos(0, 3));
    }
}
