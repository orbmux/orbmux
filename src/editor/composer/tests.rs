use super::*;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

#[test]
fn insertion_before_a_unicode_peer_rebases_both_views_and_undo_survives_close() {
    let mut doc = Document::new("x👩‍💻y".into());
    let first = doc.open(0);
    let second = doc.open("x👩‍💻".len());
    doc.insert(first, "界\n");
    assert_eq!(doc.text(), "界\nx👩‍💻y");
    assert_eq!(doc.caret(first), "界\n".len());
    assert_eq!(doc.caret(second), "界\nx👩‍💻".len());
    doc.key(second, key(KeyCode::Char('!')));
    assert_eq!(doc.text(), "界\nx👩‍💻!y");
    assert_eq!(doc.caret(first), "界\n".len());
    doc.close(second);
    doc.key(first, ctrl('z'));
    assert_eq!(doc.text(), "界\nx👩‍💻y");
    let other = doc.open(usize::MAX);
    doc.key(first, ctrl('z'));
    assert_eq!(doc.text(), "x👩‍💻y");
    assert_eq!(doc.caret(other), "x👩‍💻y".len());
    doc.key(first, ctrl('y'));
    assert_eq!(doc.caret(other), "界\nx👩‍💻y".len());
}

#[test]
fn restored_offsets_and_edits_only_address_whole_graphemes() {
    let mut doc = Document::new("e\u{301}👩‍💻\r\nZ".into());
    let a = doc.open(2);
    assert_eq!(doc.caret(a), "e\u{301}".len());
    let b = doc.open("e\u{301}👩‍💻\r".len());
    assert_eq!(doc.caret(b), "e\u{301}👩‍💻\r\n".len());
    doc.key(a, key(KeyCode::Delete));
    assert_eq!(doc.text(), "e\u{301}\r\nZ");
    doc.key(b, key(KeyCode::Backspace));
    assert_eq!(doc.text(), "e\u{301}Z");
    assert_eq!(doc.caret(a), "e\u{301}".len());
    doc.key(a, key(KeyCode::Backspace));
    assert_eq!(doc.text(), "Z");
    assert_eq!(doc.caret(b), 0);
}

#[test]
fn moving_one_view_retains_its_vertical_goal_without_moving_another() {
    let mut doc = Document::new("界ab\nx\n12345".into());
    let a = doc.open(0);
    let b = doc.open(0);
    for code in [KeyCode::End, KeyCode::Left, KeyCode::Down, KeyCode::Down] {
        doc.key(a, key(code));
    }
    assert_eq!(doc.caret(a), "界ab\nx\n123".len());
    doc.key(a, key(KeyCode::Home));
    doc.key(a, key(KeyCode::Right));
    assert_eq!(doc.caret(a), "界ab\nx\n1".len());
    doc.key(a, key(KeyCode::Up));
    assert_eq!(doc.caret(a), "界ab\nx".len());
    assert_eq!(doc.caret(b), 0);
}

#[test]
fn editor_replacement_is_one_undo_step_and_preserves_a_peer_in_unchanged_text() {
    let mut doc = Document::new("abc\nfinish".into());
    let a = doc.open(1);
    let b = doc.open(2);
    doc.replace(a, "abc\nnew\nfinish");
    assert_eq!(doc.caret(a), "abc\nnew\nfinish".len());
    assert_eq!(doc.caret(b), 2);
    doc.key(a, ctrl('z'));
    assert_eq!(doc.text(), "abc\nfinish");
    assert_eq!(doc.caret(a), 1);
    assert_eq!(doc.caret(b), 2);
    doc.key(a, ctrl('y'));
    assert_eq!(doc.text(), "abc\nnew\nfinish");
    assert_eq!(doc.caret(a), "abc\nnew\nfinish".len());
    doc.key(a, ctrl('u'));
    assert_eq!(doc.text(), "");
    doc.key(b, ctrl('z'));
    assert_eq!(doc.text(), "abc\nnew\nfinish");
}

#[test]
fn paste_is_literal_and_special_keys_do_not_insert_commands() {
    let mut doc = Document::new("".into());
    let id = doc.open(0);
    for code in [KeyCode::Enter, KeyCode::Esc, KeyCode::F(3)] {
        doc.key(id, key(code));
    }
    doc.key(id, ctrl('g'));
    doc.key(id, KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
    doc.insert(id, ":q\n/send\t\x1b[2J");
    assert_eq!(doc.text(), "\n:q\n/send\t\x1b[2J");
    doc.key(id, ctrl('z'));
    assert_eq!(doc.text(), "\n");
}

fn shift(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::SHIFT)
}

#[test]
fn shift_motion_selects_whole_graphemes_for_typing_paste_and_deletion() {
    let mut doc = Document::new("one\n👩‍💻e\u{301}x".into());
    let a = doc.open(usize::MAX);
    doc.key(a, shift(KeyCode::Home));
    doc.key(a, key(KeyCode::Char('a')));
    assert_eq!(doc.text(), "one\na");
    doc.key(a, ctrl('z'));
    assert_eq!(doc.text(), "one\n👩‍💻e\u{301}x");
    assert_eq!(doc.caret(a), "one\n".len());
    doc.key(a, key(KeyCode::End));
    doc.key(a, shift(KeyCode::Left));
    doc.key(a, shift(KeyCode::Left));
    doc.insert(a, "two");
    assert_eq!(doc.text(), "one\n👩‍💻two");
    doc.key(a, key(KeyCode::Home));
    doc.key(a, shift(KeyCode::Right));
    doc.key(a, key(KeyCode::Backspace));
    assert_eq!(doc.text(), "one\ntwo");
    doc.key(a, shift(KeyCode::End));
    doc.key(a, key(KeyCode::Delete));
    assert_eq!(doc.text(), "one\n");
    doc.key(a, shift(KeyCode::Up));
    doc.key(a, KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
    assert_eq!(doc.text(), "\n");
}

#[test]
fn selection_is_per_view_and_can_grow_in_both_directions() {
    let mut doc = Document::new("e\u{301}👩‍💻\nx".into());
    let a = doc.open("e\u{301}".len());
    let b = doc.open(0);
    doc.key(a, shift(KeyCode::Right));
    assert_eq!(&doc.text()[doc.selection(a)], "👩‍💻");
    assert_eq!(doc.selection(b), 0..0);
    doc.key(a, shift(KeyCode::Left));
    doc.key(a, shift(KeyCode::Left));
    assert_eq!(&doc.text()[doc.selection(a)], "e\u{301}");
    assert_eq!(doc.caret(a), 0);
    doc.key(a, key(KeyCode::Right));
    assert_eq!(doc.selection(a), 3..3);
    doc.key(a, shift(KeyCode::Down));
    assert_eq!(&doc.text()[doc.selection(a)], "👩‍💻\nx");
    doc.key(a, key(KeyCode::F(3)));
    doc.key(a, ctrl('g'));
    assert_eq!(&doc.text()[doc.selection(a)], "👩‍💻\nx");
}

#[test]
fn typing_the_selected_text_advances_without_a_spurious_undo() {
    let mut doc = Document::new("x".into());
    let id = doc.open(1);
    doc.key(id, shift(KeyCode::Left));
    doc.key(id, key(KeyCode::Char('x')));
    assert_eq!(doc.selection(id), 1..1);
    assert_eq!(doc.buffer.revision(), 0);
    doc.key(id, key(KeyCode::Char('y')));
    assert_eq!(doc.text(), "xy");
}

#[test]
fn invalid_ranges_are_atomic_and_do_not_create_undo_steps() {
    let text = "ae\u{301}👩‍💻\r\nz";
    let mut doc = Document::new(text.into());
    let id = doc.open(0);
    doc.set_selection(id, 1..4).unwrap();
    assert!(valid_range(text, &(0..text.len())));
    for range in [
        2..4,
        3..4,
        4..8,
        text.len() - 2..text.len(),
        text.len()..usize::MAX,
        std::ops::Range { start: 4, end: 1 },
    ] {
        assert!(!valid_range(text, &range));
        assert!(doc.set_selection(id, range.clone()).is_err());
        assert!(
            doc.batch(id, &[(0..1, "X".into()), (range, "Y".into())])
                .is_err()
        );
    }
    for edits in [
        [(0..4, "A".into()), (1..4, "B".into())],
        [(1..4, "A".into()), (0..1, "B".into())],
        [(1..1, "A".into()), (1..1, "B".into())],
    ] {
        assert!(doc.batch(id, &edits).is_err());
    }
    assert_eq!(doc.selection(id), 1..4);
    assert_eq!(doc.buffer.revision(), 0);
    assert_eq!(doc.text(), text);
    doc.key(id, ctrl('z'));
    assert_eq!(doc.text(), text);
    doc.close(id);
    assert!(doc.set_selection(id, 0..0).is_err());
    assert!(doc.batch(id, &[(0..1, "x".into())]).is_err());
}

#[test]
fn byte_ranges_are_accepted_only_at_complete_grapheme_boundaries() {
    for text in ["", "e\u{301}\r\n👩‍💻", "🇺🇸🇧🇷国", "तक्ष", "a\t\nb"] {
        for i in 0..=text.len() {
            let expected = i == text.len() || text.grapheme_indices(true).any(|(b, _)| b == i);
            assert_eq!(valid_range(text, &(i..i)), expected, "{text:?} {i}");
        }
    }
}

#[test]
fn batch_uses_original_offsets_and_rebases_peer_selection_across_undo_and_redo() {
    let mut doc = Document::new("abcde".into());
    let a = doc.open(0);
    let b = doc.open(3);
    doc.key(b, shift(KeyCode::Left));
    doc.set_selection(a, 0..1).unwrap();
    doc.batch(a, &[(0..1, "界".into()), (4..5, "!".into())])
        .unwrap();
    assert_eq!(doc.buffer.revision(), 1);
    assert_eq!(doc.text(), "界bcd!");
    assert_eq!(doc.selection(a), 3..3);
    assert_eq!(doc.selection(b), 4..5);
    assert_eq!(doc.caret(b), 4);
    doc.key(a, ctrl('z'));
    assert_eq!(doc.text(), "abcde");
    assert_eq!(doc.selection(b), 2..3);
    doc.key(a, ctrl('y'));
    assert_eq!(doc.text(), "界bcd!");
    assert_eq!(doc.selection(b), 4..5);
    doc.key(b, key(KeyCode::Char('x')));
    assert_eq!(doc.text(), "界bxd!");
}

#[test]
fn a_batch_can_join_graphemes_across_adjacent_edits() {
    let mut doc = Document::new("aX!".into());
    let a = doc.open(0);
    let b = doc.open(1);
    doc.batch(a, &[(0..1, "e".into()), (1..2, "\u{301}".into())])
        .unwrap();
    assert_eq!(doc.text(), "e\u{301}!");
    assert_eq!(doc.caret(a), 3);
    assert_eq!(doc.caret(b), 3);
    doc.key(b, ctrl('z'));
    assert_eq!(doc.text(), "aX!");
}

#[test]
fn vim_and_plain_views_share_undo_without_merging_typing_across_a_peer_edit() {
    let mut doc = Document::new("x".into());
    let vim = doc.open(1);
    let plain = doc.open(0);
    doc.set_vim(vim, true);
    for c in "Abc".chars() {
        doc.vim_input(vim, vim::Key::Char(c));
    }
    doc.insert(plain, "界\n");
    assert_eq!(doc.caret(vim), "界\nxbc".len());
    doc.vim_input(vim, vim::Key::Char('d'));
    doc.vim_input(vim, vim::Key::Escape);
    assert_eq!(doc.text(), "界\nxbcd");
    doc.key(plain, ctrl('z'));
    assert_eq!(doc.text(), "界\nxbc");
    doc.vim_input(vim, vim::Key::Char('u'));
    assert_eq!(doc.text(), "xbc");
    doc.vim_input(vim, vim::Key::Char('u'));
    assert_eq!(doc.text(), "x");
    doc.key(plain, ctrl('y'));
    doc.vim_input(vim, vim::Key::CtrlR);
    doc.vim_input(vim, vim::Key::CtrlR);
    assert_eq!(doc.text(), "界\nxbcd");
}

#[test]
fn visual_mode_and_standard_selection_round_trip_extended_graphemes_and_crlf() {
    let mut doc = Document::new("a\r\n👩‍💻e\u{301}x".into());
    let id = doc.open(0);
    for range in [1..3, 0.."a\r\n👩‍💻".len(), 3..doc.text().len()] {
        doc.set_selection(id, range.clone()).unwrap();
        doc.set_vim(id, true);
        assert_eq!(doc.selection(id), range);
        doc.set_vim(id, false);
        assert_eq!(doc.selection(id), range);
    }
    doc.set_vim(id, true);
    doc.insert(id, "dd\n/control");
    assert_eq!(doc.text(), "a\r\ndd\n/control");
    doc.vim_input(id, vim::Key::Char('u'));
    assert_eq!(doc.text(), "a\r\n👩‍💻e\u{301}x");
}
