use super::Session;
use crate::editor::vim::{Key, Mode};

#[test]
fn undo_and_redo_preserve_later_yanks_and_advance_revisions() {
    let mut s = Session::new("one two");
    s.keys("x");
    s.check("ne two", 0, 0);
    let inverse = s.key(Key::Char('u')).unwrap();
    s.check("one two", 0, 0);
    assert_eq!(s.buffer.revision(), 2);
    s.keys("wyy");
    s.key(Key::CtrlR).unwrap();
    s.check("ne two", 0, 0);
    s.captured("one two\n", true);
    assert_eq!(s.buffer.revision(), 3);
    assert!(s.buffer.reverse(&mut s.view.caret, &inverse).is_err());
    assert!(s.key(Key::CtrlR).is_none());
    assert_eq!(s.buffer.revision(), 3);
}

#[test]
fn undo_in_one_view_can_redo_in_another_without_crossing_buffers() {
    let mut a = Session::new("one\ntwo");
    let mut b = Session::new("one\ntwo");
    let mut other =
        crate::editor::vim::View::new(&a.buffer, crate::editor::Caret::at(1, 1)).unwrap();
    a.keys("G");
    let before = a.view.caret();
    a.keys("dd");
    b.keys("u");
    b.check("one\ntwo", 0, 0);
    other.input(&mut a.buffer, Key::Char('u')).unwrap();
    a.check("one\ntwo", 0, 0);
    assert_eq!(other.caret(), before);
    a.key(Key::CtrlR);
    a.check("one", 0, 0);
    b.check("one\ntwo", 0, 0);
}

#[test]
fn counts_stop_at_available_history_and_fresh_edits_replace_redo() {
    let mut s = Session::new("abcdef");
    s.keys("xxx2u");
    s.check("bcdef", 0, 0);
    s.keys("9\x12");
    s.check("def", 0, 0);
    s.keys("999999999999999999999999999999u");
    s.check("abcdef", 0, 0);
    s.keys("i\x1b2\x12");
    s.check("cdef", 0, 0);
    s.keys("lx\x12");
    s.check("cef", 0, 1);
}

#[test]
fn invalid_prefixes_and_non_normal_modes_never_replay_edits() {
    let mut s = Session::new("ab");
    s.keys("xdugu");
    s.check("b", 0, 0);
    s.keys("u");
    s.keys("d\x12g\x12");
    s.check("ab", 0, 0);
    s.keys("v\x12");
    assert!(matches!(s.view.mode(), Mode::Visual { .. }));
    s.keys("\x1biu\x12\x1b");
    s.check("uab", 0, 0);
}

#[test]
fn a_direct_reversal_or_external_edit_invalidates_incompatible_steps() {
    let mut s = Session::new("abc");
    let change = s.key(Key::Char('x')).unwrap();
    s.buffer.reverse(&mut s.view.caret, &change).unwrap();
    s.keys("u\x12");
    s.check("abc", 0, 0);
    s.keys("xu");
    let mut at = s.view.caret();
    s.buffer.insert(&mut at, "z").unwrap();
    s.keys("\x12u");
    s.check("zabc", 0, 0);
}

#[test]
fn continuous_insert_and_changing_commands_are_single_steps() {
    for (col, keys, result, row, end) in [
        (2, "AXY", "one twoXY", 0, 8),
        (4, "Ixy", "xyone two", 0, 1),
        (0, "cwthree", "three two", 0, 4),
        (2, "ccnew", "new", 0, 2),
        (2, "vhcXY", "oXY two", 0, 2),
        (3, "oXY", "one two\nXY", 1, 1),
        (2, "OXY", "XY\none two", 0, 1),
        (3, "a\x08\nxx\x7fy", "one\nxxywo", 1, 2),
    ] {
        let mut s = Session::at("one two", 0, col);
        s.keys(keys);
        s.keys("\x1b");
        s.check(result, row, end);
        let rev = s.buffer.revision();
        s.keys("u");
        s.check("one two", 0, col);
        assert_eq!(s.buffer.revision(), rev + 1);
        assert!(s.key(Key::Char('u')).is_none());
        s.key(Key::CtrlR);
        s.check(result, row, end);
        assert_eq!(s.buffer.revision(), rev + 2);
    }
}

#[test]
fn paste_splits_insert_runs_and_replays_without_interpreting_text() {
    let mut s = Session::new("");
    s.keys("iaa");
    s.key(Key::Paste("界\r\ndd"));
    s.keys("cc\x1b");
    s.check("aa界\nddcc", 1, 3);
    s.keys("u");
    s.check("aa界\ndd", 1, 1);
    s.keys("u");
    s.check("aa", 0, 1);
    s.keys("u");
    s.check("", 0, 0);
    s.keys("3\x12");
    s.check("aa界\nddcc", 1, 3);
}

#[test]
fn grouped_edits_can_join_and_remove_unicode_clusters_without_losing_bytes() {
    for (initial, keys, result) in [
        ("👩💻", "a\u{200d}", "👩‍💻"),
        ("👩💻", "a\u{200d}!", "👩‍💻!"),
        ("👩💻", "a\u{200d}\x08", ""),
        ("eb", "a\u{301}\x08X", "Xb"),
        ("e\r\n\u{301}x", "a\x7fY", "e\u{301}Yx"),
    ] {
        let mut s = Session::new(initial);
        s.keys(keys);
        s.keys("\x1b");
        assert_eq!(s.buffer.text(), result);
        s.keys("u");
        s.check(initial, 0, 0);
        s.keys("\x12");
        assert_eq!(s.buffer.text(), result);
    }
}

#[test]
fn views_cannot_extend_another_views_insert_step() {
    let mut s = Session::new("");
    let mut other = crate::editor::vim::View::new(&s.buffer, s.view.caret()).unwrap();
    s.keys("iA");
    for key in ['i', 'B'] {
        other.input(&mut s.buffer, Key::Char(key)).unwrap();
    }
    s.keys("CD\x1bu");
    assert_eq!(s.buffer.text(), "BA");
    s.keys("u");
    assert_eq!(s.buffer.text(), "A");
    s.keys("u");
    assert_eq!(s.buffer.text(), "");
}

#[test]
fn undo_evicts_only_whole_old_steps_and_discards_empty_insert_runs() {
    let mut s = Session::new("");
    for _ in 0..101 {
        s.keys("Aab\x1b");
    }
    s.keys("999u");
    assert_eq!(s.buffer.text(), "ab");
    s.keys("999\x12");
    assert_eq!(s.buffer.text(), "ab".repeat(101));
    let mut s = Session::new("one");
    s.keys("xiz\x08\x1bu");
    s.check("one", 0, 0);
}

#[test]
fn a_counted_undo_returns_a_reversible_record_for_the_whole_command() {
    let mut s = Session::new("a界b\ncder");
    s.keys("xlxG$xiZQ\x1b");
    let edited = s.buffer.text().to_owned();
    let cursor = s.view.caret();
    s.keys("4");
    let undo = s.key(Key::Char('u')).unwrap();
    s.check("a界b\ncder", 0, 0);
    s.buffer.reverse(&mut s.view.caret, &undo).unwrap();
    assert_eq!(s.buffer.text(), edited);
    assert_eq!(s.view.caret(), cursor);
}

#[test]
fn redo_uses_the_original_put_after_a_new_yank() {
    for (before, keys, result, row, col) in [
        ("xy-ab", "vly$2p", "xy-abxyxy", 0, 8),
        ("xy-ab", "vly$vh2P", "xy-xyxy", 0, 6),
        ("one\ntwo", "yyGp", "one\ntwo\none", 2, 0),
        ("one\ntwo", "yyG2P", "one\none\none\ntwo", 1, 0),
        ("one\ntwo", "yyGvlp", "one\n\none\no", 2, 0),
    ] {
        let mut s = Session::new(before);
        s.keys(keys);
        s.check(result, row, col);
        assert_eq!(s.buffer.revision(), 1);
        s.keys("u");
        assert_eq!(s.buffer.text(), before);
        s.keys("gg0yl");
        s.key(Key::CtrlR);
        s.check(result, row, col);
        s.captured(&before[..1], false);
        assert_eq!(s.buffer.revision(), 3);
        s.keys("2u");
        assert_eq!(s.buffer.text(), before);
        assert_eq!(s.buffer.revision(), 4);
    }
}

#[test]
fn visual_put_undo_restores_the_anchor_and_keeps_the_replacement_register() {
    let mut s = Session::new("xy-ab");
    s.keys("vly$vhpu");
    s.check("xy-ab", 0, 4);
    s.captured("ab", false);
    s.key(Key::CtrlR);
    s.check("xy-xy", 0, 4);
    s.captured("ab", false);
}

#[test]
fn a_rejected_put_or_identical_paste_keeps_the_redo_branch() {
    let mut s = Session::new("abc");
    s.keys("xu999999999999999999999999pvl");
    assert!(s.key(Key::Paste("ab")).is_none());
    s.key(Key::CtrlR);
    s.check("bc", 0, 0);
}

#[test]
fn shared_undo_cannot_strand_an_insertion_or_carry_it_across_the_replay() {
    let mut s = Session::new("");
    let mut other = crate::editor::vim::View::new(&s.buffer, s.view.caret()).unwrap();
    s.keys("iA");
    other.input(&mut s.buffer, Key::Char('u')).unwrap();
    s.keys("BC\x1b");
    s.check("BC", 0, 1);
    s.keys("u");
    s.check("", 0, 0);
    s.keys("iX");
    other.input(&mut s.buffer, Key::Char('u')).unwrap();
    s.keys("\x1b\x12");
    s.check("X", 0, 0);
}

#[test]
fn deleted_lines_do_not_block_counts_or_leave_invalid_visual_endpoints() {
    let mut s = Session::at("one\ntwo\nthree", 2, 4);
    let mut other = crate::editor::vim::View::new(&s.buffer, s.view.caret()).unwrap();
    let mut visual = crate::editor::vim::View::new(&s.buffer, s.view.caret()).unwrap();
    for c in ['v', 'k'] {
        visual.input(&mut s.buffer, Key::Char(c)).unwrap();
    }
    s.keys("dddd");
    assert_eq!(s.buffer.text(), "one");
    visual.input(&mut s.buffer, Key::Char('y')).unwrap();
    assert_eq!(visual.mode(), Mode::Normal);
    s.buffer.byte_offset(visual.caret().position).unwrap();
    for c in ['2', 'u'] {
        other.input(&mut s.buffer, Key::Char(c)).unwrap();
    }
    assert_eq!(s.buffer.text(), "one\ntwo\nthree");
    assert_eq!(
        other.caret().position,
        crate::editor::Caret::at(2, 4).position
    );
}

#[test]
fn traversal_with_no_net_text_change_still_breaks_an_open_insert_run() {
    let mut s = Session::new("");
    let mut other = crate::editor::vim::View::new(&s.buffer, s.view.caret()).unwrap();
    s.keys("ia\x1bxia");
    let rev = s.buffer.revision();
    for c in ['2', 'u'] {
        other.input(&mut s.buffer, Key::Char(c)).unwrap();
    }
    assert_eq!(s.buffer.revision(), rev);
    s.keys("b\x1bu");
    s.check("a", 0, 0);
    s.keys("u");
    s.check("", 0, 0);
}
