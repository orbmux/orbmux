use super::*;

mod history;
mod shared;

pub(super) struct Session {
    pub(super) buffer: Buffer,
    pub(super) view: View,
}

impl Session {
    pub(super) fn new(text: &str) -> Self {
        Self::at(text, 0, 0)
    }

    pub(super) fn at(text: &str, line: usize, grapheme: usize) -> Self {
        let buffer = Buffer::new(text);
        let view = View::new(&buffer, Caret::at(line, grapheme)).unwrap();
        Self { buffer, view }
    }

    pub(super) fn key(&mut self, key: Key<'_>) -> Option<Change> {
        self.view.input(&mut self.buffer, key).unwrap()
    }

    pub(super) fn keys(&mut self, keys: &str) {
        for c in keys.chars() {
            self.key(match c {
                '\x1b' => Key::Escape,
                '\n' => Key::Enter,
                '\x08' => Key::Backspace,
                '\x7f' => Key::Delete,
                '\x12' => Key::CtrlR,
                _ => Key::Char(c),
            });
        }
    }

    pub(super) fn check(&self, text: &str, line: usize, grapheme: usize) {
        assert_eq!(self.buffer.text(), text);
        assert_eq!(self.view.mode(), Mode::Normal);
        assert_eq!(self.view.caret().position, Position { line, grapheme });
    }
}

#[test]
fn insert_commands_use_boundaries_and_escape_back_to_a_character() {
    for (command, text, line, col) in [
        ("i", "  aXb", 0, 3),
        ("a", "  abX", 0, 4),
        ("I", "  Xab", 0, 2),
        ("A", "  abX", 0, 4),
        ("o", "  ab\nX", 1, 0),
        ("O", "X\n  ab", 0, 0),
    ] {
        let mut s = Session::at("  ab", 0, 4);
        s.check("  ab", 0, 3);
        s.keys(command);
        assert_eq!(s.view.mode, Mode::Insert);
        s.keys("X\x1b");
        s.check(text, line, col);
    }
    let mut s = Session::at("  ab", 0, 3);
    s.keys("i\x1b");
    s.check("  ab", 0, 2);
}

#[test]
fn insert_edits_are_literal_and_escape_never_crosses_a_break() {
    let mut s = Session::new("ab");
    s.keys("A\ndd\x1b");
    s.check("ab\ndd", 1, 1);
    s.keys("i\x08\x7f👩‍💻\x08\x1b");
    s.check("ab\n", 1, 0);
    s.keys("a\x08\x1b");
    s.check("ab", 0, 1);
    s.keys("O\x1b");
    s.check("\nab", 0, 0);
}

#[test]
fn paste_is_one_literal_reversible_edit_in_insert_or_normal() {
    for command in ["a", ""] {
        let mut s = Session::new("ab");
        s.keys(command);
        let change = s.key(Key::Paste(":q\r\ndd")).unwrap();
        assert_eq!(s.buffer.revision(), 1);
        assert_eq!(s.buffer.text(), "a:q\nddb");
        assert_eq!(
            s.view.mode,
            if command == "a" {
                Mode::Insert
            } else {
                Mode::Normal
            }
        );
        s.keys("\x1b");
        s.check("a:q\nddb", 1, 1);
        s.buffer.reverse(&mut s.view.caret, &change).unwrap();
        assert_eq!(s.buffer.text(), "ab");
    }
}

#[test]
fn cancel_or_discard_pending_input_without_leaking_to_another_view() {
    let mut s = Session::new("one two");
    let mut other = View::new(&s.buffer, s.view.caret).unwrap();
    s.keys("2d3");
    other.input(&mut s.buffer, Key::Char('w')).unwrap();
    assert_eq!(
        other.caret.position,
        Position {
            line: 0,
            grapheme: 4
        }
    );
    s.keys("\x1b\x1bl");
    s.check("one two", 0, 1);
    for keys in ["3\x1bl", "dg\x1bl", "gql", "2dil", "2d?l", "g3l"] {
        let mut s = Session::new("one two");
        s.keys(keys);
        s.check("one two", 0, 1);
        assert_eq!(s.buffer.revision(), 0);
    }
    s.keys("2d");
    s.key(Key::Paste("!"));
    s.keys("l");
    s.check("on!e two", 0, 3);
}

#[test]
fn horizontal_and_vertical_steps_use_graphemes_and_display_columns() {
    let text = "a界b\nx\nabcd";
    let mut s = Session::new(text);
    for (keys, line, col) in [
        ("2l", 0, 2),
        ("l", 0, 2),
        ("j", 1, 0),
        ("j", 2, 3),
        ("2k", 0, 2),
        ("h", 0, 1),
        ("2j", 2, 1),
        ("0h", 2, 0),
        ("k", 1, 0),
        ("k", 0, 0),
        ("$jj", 2, 3),
        ("gg", 0, 2),
        ("2$", 1, 0),
        ("G", 2, 3),
    ] {
        s.keys(keys);
        s.check(text, line, col);
    }
    assert_eq!(s.buffer.revision(), 0);
    let mut s = Session::new("a👩‍💻e\u{301}");
    s.keys("llh");
    s.check("a👩‍💻e\u{301}", 0, 1);
}

#[test]
fn counts_address_lines_or_step_to_the_next_nonblank() {
    let text = "a\n  bc\n\td\n";
    let mut s = Session::new(text);
    for (keys, line, col) in [
        ("2G", 1, 0),
        ("gg", 0, 0),
        ("\n", 1, 2),
        ("G", 3, 0),
        ("1G", 0, 0),
        ("2\n", 2, 1),
        ("2gg", 1, 3),
        ("0", 1, 0),
        ("999999999999999999999999999j", 3, 0),
        ("99gg", 3, 0),
        ("100k", 0, 0),
    ] {
        s.keys(keys);
        s.check(text, line, col);
    }
}

#[test]
fn word_motions_visit_runs_and_clamp_at_the_last_character() {
    let text = "foo_bar..baz 45";
    let mut s = Session::new(text);
    for (keys, col) in [
        ("2w", 9),
        ("e", 11),
        ("b", 9),
        ("2b", 0),
        ("2e", 8),
        ("999w", 14),
    ] {
        s.keys(keys);
        s.check(text, 0, col);
    }
}

#[test]
fn counted_operators_include_or_exclude_the_motion_endpoint() {
    for (before, col, keys, after, end) in [
        ("one two", 0, "dw", "two", 0),
        ("one two", 0, "de", " two", 0),
        ("one two", 6, "dh", "one to", 5),
        ("one two", 6, "d0", "o", 0),
        ("one two", 6, "dl", "one tw", 5),
        ("one two", 4, "db", "two", 0),
        ("a b c d e f g", 0, "2d3w", "g", 0),
        ("one two\n  three four", 4, "dw", "one \n  three four", 3),
        ("one two\n  three four", 4, "d2w", "one four", 4),
        ("ab\n\ncd", 1, "d2w", "a\ncd", 0),
        ("ab\ncd\nef", 1, "d2$", "a\nef", 0),
        ("a👩‍💻e\u{301}d\nb", 1, "2x", "ad\nb", 1),
        ("abc\nxyz", 1, "100x", "a\nxyz", 0),
        ("abcdef", 0, "99999999999999999999d99l", "", 0),
    ] {
        let mut s = Session::at(before, 0, col);
        s.keys(keys);
        s.check(after, 0, end);
        assert_eq!(s.buffer.revision(), 1);
    }
}

#[test]
fn change_enters_insert_at_the_start_and_leaves_the_following_space() {
    for (text, col, keys, after) in [
        ("one two", 0, "cw", "X two"),
        ("one two", 2, "cw", "onX two"),
        ("one two", 2, "ce", "onX"),
        ("one   two", 3, "cw", "oneXtwo"),
        ("a bc def", 0, "c2w", "X def"),
        ("", 0, "cw", "X"),
        ("abc\ndef", 1, "cc", "X\ndef"),
        ("abc\ndef\nghi", 1, "2cc", "X\nghi"),
        ("abc\ndef", 1, "c$", "aX\ndef"),
    ] {
        let mut s = Session::at(text, 0, col);
        s.keys(keys);
        assert_eq!(s.view.mode, Mode::Insert, "{keys}");
        s.keys("X\x1b");
        assert_eq!(s.buffer.text(), after);
    }
}

#[test]
fn line_operators_delete_the_break_and_preserve_column_when_possible() {
    let text = "one\ntwo\nthree\nfour";
    for (keys, after, row) in [
        ("dd", "one\nthree\nfour", 1),
        ("dj", "one\nfour", 1),
        ("dk", "three\nfour", 0),
        ("2dd", "one\nfour", 1),
        ("d2d", "one\nfour", 1),
        ("d3G", "one\nfour", 1),
        ("dgg", "three\nfour", 0),
        ("dG", "one", 0),
    ] {
        let mut s = Session::at(text, 1, 1);
        s.keys(keys);
        s.check(after, row, 1);
        assert_eq!(s.buffer.revision(), 1);
    }
    for (text, row, keys, after) in [
        ("one\r\ntwo", 1, "dd", "one"),
        ("one\n", 1, "dd", "one"),
        ("one\n", 0, "dd", ""),
        ("one", 0, "dd", ""),
        ("\ntwo", 0, "dw", "two"),
        ("one\ntwo\nthree", 0, "2d2d", ""),
        ("ab\ncd\nef", 0, "d2w", "ef"),
    ] {
        let mut s = Session::at(text, row, 0);
        s.keys(keys);
        s.check(after, 0, 0);
    }
}

#[test]
fn failed_motion_or_mismatched_operator_does_not_remove_text() {
    for keys in ["dj", "dk", "dcw", "dyw", "d0", "dh", "dx", "d\n"] {
        let mut s = Session::new("one two");
        s.keys(keys);
        assert_eq!(s.buffer.text(), "one two", "{keys}");
        assert_eq!(s.buffer.revision(), 0);
        assert_eq!(s.view.mode, Mode::Normal);
    }
    let mut s = Session::new("\na");
    s.keys("x");
    s.check("\na", 0, 0);
}

#[test]
fn one_operator_has_one_reversal_record_with_the_original_cursor() {
    let mut s = Session::at("one\r\ntwo", 1, 1);
    let original = s.view.caret;
    assert!(s.key(Key::Char('d')).is_none());
    let change = s.key(Key::Char('d')).unwrap();
    s.check("one", 0, 1);
    s.buffer.reverse(&mut s.view.caret, &change).unwrap();
    assert_eq!(s.view.caret, original);
    s.check("one\r\ntwo", 1, 1);
}

impl Session {
    pub(super) fn captured(&self, text: &str, linewise: bool) {
        let reg = self.buffer.unnamed.as_ref().unwrap();
        assert_eq!((reg.text.as_str(), reg.linewise), (text, linewise));
    }
}

#[test]
fn yanks_are_buffer_local_and_keep_the_shape_without_editing() {
    let mut s = Session::at("one\ntwo", 1, 1);
    let mut other = Session::new("other");
    s.keys("yy");
    s.captured("two\n", true);
    s.check("one\ntwo", 1, 1);
    assert!(other.buffer.unnamed.is_none());
    other.keys("ye");
    other.captured("other", false);
    s.keys("y0");
    s.captured("t", false);
    s.check("one\ntwo", 1, 0);
    s.keys("ygg");
    s.captured("one\ntwo\n", true);
    assert_eq!(s.buffer.revision(), 0);
    assert_eq!(other.buffer.revision(), 0);
    s.keys("Gdd");
    s.captured("two\n", true);
    s.keys("cw");
    s.captured("one", false);
    other.captured("other", false);
}

#[test]
fn visual_mode_selects_whole_graphemes_in_either_direction() {
    for (col, keys) in [(1, "vl"), (2, "vh")] {
        let mut s = Session::at("a👩‍💻bc", 0, col);
        let anchor = s.view.caret.position;
        s.keys(keys);
        assert_eq!(s.view.mode, Mode::Visual { anchor });
        assert_eq!(
            s.view.selection(&s.buffer).unwrap(),
            Some(
                Position {
                    line: 0,
                    grapheme: 1
                }..Position {
                    line: 0,
                    grapheme: 3
                }
            )
        );
        s.keys("d");
        s.check("ac", 0, 1);
        s.captured("👩‍💻b", false);
        assert_eq!(s.buffer.revision(), 1);
    }
}

#[test]
fn visual_operators_handle_cross_line_ranges_including_the_break() {
    let mut s = Session::at("one\n  two\nthree", 0, 2);
    s.keys("vjd");
    s.check("onwo\nthree", 0, 2);
    s.captured("e\n  t", false);
    let mut s = Session::at("abc\r\ndef", 0, 1);
    s.keys("v$x");
    s.check("adef", 0, 1);
    s.captured("bc\r\n", false);
    let mut s = Session::new("\na");
    s.keys("vd");
    s.check("a", 0, 0);
    let mut s = Session::new("one two");
    s.keys("vecX\x1b");
    s.check("X two", 0, 0);
    s.keys("$vby");
    s.check("X two", 0, 2);
    s.captured("two", false);
    assert_eq!(s.buffer.revision(), 2);
}

#[test]
fn visual_cancel_clamps_the_cursor_without_mutating_the_document() {
    for ending in ["v", "\x1b", "g\x1b"] {
        let mut s = Session::new("abc\ndef");
        s.keys("v$");
        s.keys(ending);
        s.check("abc\ndef", 0, 2);
        assert_eq!(s.view.selection(&s.buffer).unwrap(), None);
        assert_eq!(s.buffer.revision(), 0);
    }
}

#[test]
fn paste_replaces_the_selection_in_one_edit_and_discards_the_count() {
    let mut s = Session::new("abc");
    s.keys("vl2");
    let change = s.key(Key::Paste(":q\r\ndd")).unwrap();
    s.check(":q\nddc", 1, 1);
    assert_eq!(s.buffer.revision(), 1);
    s.keys("h");
    s.check(":q\nddc", 1, 0);
    s.buffer.reverse(&mut s.view.caret, &change).unwrap();
    s.check("abc", 0, 1);
}

#[test]
fn commands_requiring_another_line_cancel_on_the_last_line() {
    for keys in ["2dd", "d2d", "2cc", "2yy", "2$", "d2$", "c2$", "y2$"] {
        let mut s = Session::at("first\nabc", 1, 1);
        s.keys(keys);
        s.check("first\nabc", 1, 1);
        assert!(s.buffer.unnamed.is_none());
        assert_eq!(s.buffer.revision(), 0);
    }
    let mut s = Session::new("abc");
    s.keys("cb");
    s.check("abc", 0, 0);
}

#[test]
fn yanking_backwards_from_a_longer_line_returns_to_a_real_character() {
    let mut s = Session::at("ab\nwxyz", 1, 3);
    s.keys("vky");
    s.captured("\nwxyz", false);
    s.check("ab\nwxyz", 0, 1);
    s.keys("x");
    s.check("a\nwxyz", 0, 0);
}

#[test]
fn exclusive_line_operations_place_the_cursor_at_the_resolved_start() {
    let mut s = Session::at("\nfoo", 1, 0);
    s.keys("cbX\x1b");
    s.check("X\nfoo", 0, 0);
    let mut s = Session::new("\n  foo");
    s.keys("dw");
    s.check("  foo", 0, 2);
    let mut s = Session::at("ab\n  \ncd", 0, 1);
    s.keys("v\nd");
    s.check("a\ncd", 0, 0);
}

#[test]
fn visual_paste_captures_the_selection_and_places_the_cursor_on_the_replacement() {
    for (paste, text, col) in [("", "ad", 1), ("X", "aXd", 1), ("bc", "abcd", 2)] {
        let mut s = Session::at("abcd", 0, 2);
        s.keys("vh");
        s.key(Key::Paste(paste));
        s.check(text, 0, col);
        s.captured("bc", false);
        assert_eq!(s.buffer.revision(), u64::from(text != "abcd"));
    }
}

#[test]
fn overshooting_a_leading_blank_with_b_cancels_the_operator() {
    for keys in ["d2b", "c2b", "y2b"] {
        let mut s = Session::at("\nabc", 1, 0);
        s.keys(keys);
        s.check("\nabc", 0, 0);
        assert!(s.buffer.unnamed.is_none());
        assert_eq!(s.buffer.revision(), 0);
    }
    let mut s = Session::at("\nabc", 1, 0);
    s.keys("db");
    s.check("abc", 0, 0);
    let mut s = Session::at("  a\nb", 1, 0);
    s.keys("yb");
    s.check("  a\nb", 0, 2);
    s.captured("  a\n", true);
}
