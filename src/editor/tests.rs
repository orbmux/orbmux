use super::*;

#[test]
fn paste_between_letters_normalizes_crlf_and_places_caret_before_suffix() {
    let mut buffer = Buffer::new("ab");
    let mut caret = Caret::at(0, 1);
    let start = caret.position;
    buffer
        .paste(&mut caret, start..start, "界\r\ne\u{301}")
        .unwrap();

    assert_eq!(buffer.text(), "a界\ne\u{301}b");
    assert_eq!(caret, Caret::at(1, 1));
    assert_eq!(buffer.revision(), 1);
}

fn pos(line: usize, grapheme: usize) -> Position {
    Position { line, grapheme }
}

#[test]
fn empty_document_preserves_spaces_tabs_and_trailing_empty_lines() {
    let mut buffer = Buffer::new("");
    let mut caret = Caret::at(0, 0);
    assert!(
        buffer
            .replace(&mut caret, pos(0, 0)..pos(1, 0), "")
            .is_err()
    );
    assert!(
        buffer
            .replace(&mut caret, pos(0, 0)..pos(0, 1), "")
            .is_err()
    );
    buffer
        .replace(&mut caret, pos(0, 0)..pos(0, 0), "a \t\n\n")
        .unwrap();
    assert_eq!(buffer.text(), "a \t\n\n");
    assert_eq!(caret, Caret::at(2, 0));
    buffer
        .replace(&mut caret, pos(2, 0)..pos(2, 0), "last")
        .unwrap();
    assert_eq!(buffer.text(), "a \t\n\nlast");
    assert_eq!(buffer.revision(), 2);
}

#[test]
fn paste_replaces_a_half_open_multiline_range_with_literal_text() {
    let mut buffer = Buffer::new("one\ntwo\nthree");
    let mut caret = Caret::at(0, 1);
    buffer
        .paste(&mut caret, pos(0, 1)..pos(2, 2), ":q\rX")
        .unwrap();
    assert_eq!(buffer.text(), "o:q\nXree");
    assert_eq!(caret, Caret::at(1, 1));
    assert_eq!(buffer.revision(), 1);
}

#[test]
fn reversed_out_of_bounds_and_identical_replacements_leave_state_intact() {
    let mut buffer = Buffer::new("a👩‍💻b\nx");
    let mut caret = Caret::at(1, 1);
    for range in [
        pos(0, 2)..pos(0, 1),
        pos(1, 0)..pos(0, 3),
        pos(0, 0)..pos(0, 4),
        pos(2, 0)..pos(2, 0),
        pos(0, 0)..pos(usize::MAX, 0),
    ] {
        assert!(buffer.replace(&mut caret, range, "oops").is_err());
    }
    assert!(
        buffer
            .replace(&mut caret, pos(0, 1)..pos(0, 2), "👩‍💻")
            .unwrap()
            .is_none()
    );
    assert_eq!(buffer.text(), "a👩‍💻b\nx");
    assert_eq!(caret, Caret::at(1, 1));
    assert_eq!(buffer.revision(), 0);
}

#[test]
fn insert_and_newline_keep_the_suffix_and_allow_both_line_joins() {
    let mut buffer = Buffer::new("ad");
    let mut caret = Caret::at(0, 1);
    buffer.insert(&mut caret, "bc").unwrap();
    assert_eq!(caret, Caret::at(0, 3));
    buffer.newline(&mut caret).unwrap();
    assert_eq!(buffer.text(), "abc\nd");
    assert_eq!(caret, Caret::at(1, 0));
    buffer.backspace(&mut caret).unwrap();
    assert_eq!(buffer.text(), "abcd");
    assert_eq!(caret, Caret::at(0, 3));

    let mut buffer = Buffer::new("ab\ncd");
    let mut caret = Caret::at(0, 2);
    buffer.delete_forward(&mut caret).unwrap();
    assert_eq!(buffer.text(), "abcd");
    assert_eq!(caret, Caret::at(0, 2));
    assert_eq!(buffer.revision(), 1);
}

#[test]
fn raw_crlf_is_one_step_and_reverses_byte_for_byte() {
    let mut buffer = Buffer::new("a\r\nb");
    let mut caret = Caret::at(0, 1);
    buffer.move_caret(&mut caret, Direction::Right).unwrap();
    assert_eq!(caret, Caret::at(1, 0));
    buffer.move_caret(&mut caret, Direction::Left).unwrap();
    assert_eq!(caret, Caret::at(0, 1));
    assert!(
        buffer
            .replace(&mut caret, pos(0, 1)..pos(0, 2), "")
            .is_err()
    );
    let join = buffer.delete_forward(&mut caret).unwrap().unwrap();
    assert_eq!((buffer.text(), caret), ("ab", Caret::at(0, 1)));
    buffer.reverse(&mut caret, &join).unwrap();
    assert_eq!((buffer.text(), caret), ("a\r\nb", Caret::at(0, 1)));
}

#[test]
fn splice_forming_crlf_places_caret_after_the_whole_break() {
    let mut buffer = Buffer::new("a\nb");
    let mut caret = Caret::at(0, 1);
    let insert = buffer.insert(&mut caret, "\r").unwrap().unwrap();
    assert_eq!((buffer.text(), caret), ("a\r\nb", Caret::at(1, 0)));
    let join = buffer.backspace(&mut caret).unwrap().unwrap();
    assert_eq!((buffer.text(), caret), ("ab", Caret::at(0, 1)));
    buffer.reverse(&mut caret, &join).unwrap();
    buffer.reverse(&mut caret, &insert).unwrap();
    assert_eq!((buffer.text(), caret), ("a\nb", Caret::at(0, 1)));
}

#[test]
fn deleting_whole_graphemes_stops_at_document_edges() {
    let mut buffer = Buffer::new("e\u{301}👩‍💻");
    let mut caret = Caret::at(0, 1);
    buffer.delete_forward(&mut caret).unwrap();
    assert_eq!(buffer.text(), "e\u{301}");
    assert_eq!(caret, Caret::at(0, 1));
    assert!(buffer.delete_forward(&mut caret).unwrap().is_none());
    buffer.backspace(&mut caret).unwrap();
    assert_eq!(buffer.text(), "");
    assert!(buffer.backspace(&mut caret).unwrap().is_none());
    assert!(buffer.delete_forward(&mut caret).unwrap().is_none());
    assert_eq!(caret, Caret::at(0, 0));
    assert_eq!(buffer.revision(), 2);
}

#[test]
fn splice_snaps_forward_across_a_new_cluster_on_either_side() {
    let mut buffer = Buffer::new("\u{301}b");
    let mut caret = Caret::at(0, 0);
    buffer.insert(&mut caret, "e").unwrap();
    assert_eq!(caret, Caret::at(0, 1));
    buffer.insert(&mut caret, "\u{308}").unwrap();
    assert_eq!(buffer.text(), "e\u{301}\u{308}b");
    assert_eq!(caret, Caret::at(0, 1));
    buffer.delete_forward(&mut caret).unwrap();
    assert_eq!(buffer.text(), "e\u{301}\u{308}");
}

#[test]
fn horizontal_motion_steps_over_emoji_and_line_breaks_once() {
    let buffer = Buffer::new("a👩‍💻b\n\n");
    let mut caret = Caret::at(0, 1);
    let stops = [pos(0, 2), pos(0, 3), pos(1, 0), pos(2, 0), pos(2, 0)];
    for stop in stops {
        buffer.move_caret(&mut caret, Direction::Right).unwrap();
        assert_eq!(caret.position, stop);
    }
    for stop in [
        pos(1, 0),
        pos(0, 3),
        pos(0, 2),
        pos(0, 1),
        pos(0, 0),
        pos(0, 0),
    ] {
        buffer.move_caret(&mut caret, Direction::Left).unwrap();
        assert_eq!(caret.position, stop);
    }
    assert_eq!(buffer.revision(), 0);
}

#[test]
fn vertical_motion_remembers_cells_across_short_lines_and_clamps_at_edges() {
    let buffer = Buffer::new("a界b\nx\nabcd");
    let mut caret = Caret::at(0, 2);
    for (direction, expected) in [
        (Direction::Up, pos(0, 2)),
        (Direction::Down, pos(1, 1)),
        (Direction::Down, pos(2, 3)),
        (Direction::Down, pos(2, 3)),
        (Direction::Up, pos(1, 1)),
        (Direction::Up, pos(0, 2)),
    ] {
        buffer.move_caret(&mut caret, direction).unwrap();
        assert_eq!(caret.position, expected);
    }
    assert_eq!(buffer.revision(), 0);
}

#[test]
fn vertical_motion_stops_before_wide_cells_and_at_last_zero_width_tie() {
    for (text, start, middle, end) in [
        ("ab\n\tX\na界b", 2, 0, 1),
        ("a\t\n\nabcdef", 2, 0, 5),
        ("\n\u{301}b\nx", 0, 1, 0),
    ] {
        let buffer = Buffer::new(text);
        let mut caret = Caret::at(0, start);
        buffer.move_caret(&mut caret, Direction::Down).unwrap();
        assert_eq!(caret.position, pos(1, middle));
        buffer.move_caret(&mut caret, Direction::Down).unwrap();
        assert_eq!(caret.position, pos(2, end));
    }
}

#[test]
fn horizontal_motion_and_real_edits_reset_each_views_preferred_column() {
    let mut buffer = Buffer::new("abcd\nx\nabcd");
    let mut caret = Caret::at(0, 3);
    buffer.move_caret(&mut caret, Direction::Down).unwrap();
    let mut other = caret;
    buffer.move_caret(&mut other, Direction::Left).unwrap();
    buffer.move_caret(&mut other, Direction::Down).unwrap();
    assert_eq!(other.position, pos(2, 0));
    let mut unchanged = caret;
    buffer
        .replace(&mut unchanged, pos(1, 0)..pos(1, 1), "x")
        .unwrap();
    buffer.move_caret(&mut unchanged, Direction::Down).unwrap();
    assert_eq!(unchanged.position, pos(2, 3));
    buffer.insert(&mut caret, "z").unwrap();
    buffer.move_caret(&mut caret, Direction::Down).unwrap();
    assert_eq!(caret.position, pos(2, 2));
}

#[test]
fn reverse_a_multiline_paste_and_two_backspaces_in_order() {
    let mut buffer = Buffer::new("ab");
    let mut caret = Caret::at(0, 1);
    let paste = buffer
        .paste(&mut caret, pos(0, 1)..pos(0, 1), "界\r\ne\u{301}")
        .unwrap()
        .unwrap();
    let accent = buffer.backspace(&mut caret).unwrap().unwrap();
    assert_eq!((buffer.text(), caret), ("a界\nb", Caret::at(1, 0)));
    let join = buffer.backspace(&mut caret).unwrap().unwrap();
    assert_eq!((buffer.text(), caret), ("a界b", Caret::at(0, 2)));
    assert_eq!(buffer.revision(), 3);

    buffer.reverse(&mut caret, &join).unwrap();
    assert_eq!((buffer.text(), caret), ("a界\nb", Caret::at(1, 0)));
    buffer.reverse(&mut caret, &accent).unwrap();
    assert_eq!((buffer.text(), caret), ("a界\ne\u{301}b", Caret::at(1, 1)));
    buffer.reverse(&mut caret, &paste).unwrap();
    assert_eq!((buffer.text(), caret), ("ab", Caret::at(0, 1)));
    assert_eq!(buffer.revision(), 6);
}

#[test]
fn reversal_recovers_bytes_even_when_the_splice_is_inside_a_new_cluster() {
    for (before, start, end, replacement, after) in [
        ("eb", pos(0, 1), pos(0, 1), "\u{301}", "e\u{301}b"),
        ("\u{301}b", pos(0, 0), pos(0, 0), "e", "e\u{301}b"),
        ("e\n\u{301}b", pos(0, 1), pos(1, 0), "", "e\u{301}b"),
        ("👩💻", pos(0, 1), pos(0, 1), "\u{200d}", "👩‍💻"),
    ] {
        let mut buffer = Buffer::new(before);
        let original = Caret::at(end.line, end.grapheme);
        let mut caret = original;
        let change = buffer
            .replace(&mut caret, start..end, replacement)
            .unwrap()
            .unwrap();
        assert_eq!((buffer.text(), caret), (after, Caret::at(0, 1)));
        buffer.reverse(&mut caret, &change).unwrap();
        assert_eq!((buffer.text(), caret), (before, original));
        assert_eq!(buffer.revision(), 2);
    }
}

#[test]
fn reversal_restores_the_original_preferred_display_column() {
    let mut buffer = Buffer::new("a界b\nx\nabcd");
    let mut caret = Caret::at(0, 2);
    buffer.move_caret(&mut caret, Direction::Down).unwrap();
    let change = buffer.insert(&mut caret, "z").unwrap().unwrap();
    buffer.move_caret(&mut caret, Direction::Left).unwrap();
    buffer.reverse(&mut caret, &change).unwrap();
    buffer.move_caret(&mut caret, Direction::Down).unwrap();
    assert_eq!(caret.position, pos(2, 3));
}

#[test]
fn reversal_rejects_foreign_out_of_order_and_superseded_records() {
    let mut buffer = Buffer::new("");
    let mut other = Buffer::new("");
    let mut caret = Caret::at(0, 0);
    let mut second = caret;
    let first = buffer.insert(&mut caret, "a").unwrap().unwrap();
    let foreign = other.insert(&mut second, "a").unwrap().unwrap();
    assert!(buffer.reverse(&mut caret, &foreign).is_err());
    assert_eq!(
        (buffer.text(), caret, buffer.revision()),
        ("a", Caret::at(0, 1), 1)
    );
    assert_eq!(
        (other.text(), second, other.revision()),
        ("a", Caret::at(0, 1), 1)
    );

    let old = buffer.insert(&mut caret, "b").unwrap().unwrap();
    assert!(buffer.reverse(&mut caret, &first).is_err());
    assert_eq!(
        (buffer.text(), caret, buffer.revision()),
        ("ab", Caret::at(0, 2), 2)
    );
    buffer.reverse(&mut caret, &old).unwrap();
    let new = buffer.insert(&mut caret, "b").unwrap().unwrap();
    assert!(buffer.reverse(&mut caret, &old).is_err());
    assert_eq!(
        (buffer.text(), caret, buffer.revision()),
        ("ab", Caret::at(0, 2), 4)
    );
    buffer.reverse(&mut caret, &new).unwrap();
    buffer.reverse(&mut caret, &first).unwrap();
    assert_eq!(
        (buffer.text(), caret, buffer.revision()),
        ("", Caret::at(0, 0), 6)
    );
}
