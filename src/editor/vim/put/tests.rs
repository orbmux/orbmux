use crate::editor::Register;
use crate::editor::vim::tests::Session;

#[test]
fn counted_character_put_is_one_edit_before_or_after_the_cursor() {
    for (keys, text, col) in [("2p", "abXYXYcd", 5), ("2P", "aXYXYbcd", 4)] {
        let mut s = Session::at("abcd", 0, 1);
        s.buffer.unnamed = Some(Register {
            text: "XY".into(),
            linewise: false,
        });
        s.keys(keys);
        s.check(text, 0, col);
        s.captured("XY", false);
        assert_eq!(s.buffer.revision(), 1);
    }
}

#[test]
fn putting_whole_lines_preserves_empty_lines_and_uses_the_first_nonblank() {
    for (before, keys, after, row, col) in [
        ("one\ntwo", "Gyyp", "one\ntwo\ntwo", 2, 0),
        ("a\nb\nc", "2yyGP", "a\nb\na\nb\nc", 2, 0),
        ("  xy\nabcd", "yyj2p", "  xy\nabcd\n  xy\n  xy", 2, 2),
        ("a\n\nb", "jyyjp", "a\n\nb\n", 3, 0),
        ("ab", "ddP", "ab\n", 0, 0),
        ("ab", "ddp", "\nab", 1, 0),
    ] {
        let mut s = Session::new(before);
        s.keys(keys);
        s.check(after, row, col);
    }
}

#[test]
fn characterwise_newlines_stay_literal_and_leave_the_cursor_at_the_start() {
    let mut s = Session::at("ab\r\ncd", 0, 1);
    s.keys("vjyp");
    s.check("abb\r\ncd\r\ncd", 0, 2);
    s.captured("b\r\ncd", false);
}

#[test]
fn multiline_put_starts_on_a_combining_mark_that_joins_the_previous_character() {
    let mut s = Session::new("x\n\u{301}z\nK");
    s.keys("j0vGyggp");
    s.check("x\u{301}z\nK\n\u{301}z\nK", 0, 0);
    s.captured("\u{301}z\nK", false);
}

#[test]
fn repeated_put_does_not_split_graphemes() {
    let mut s = Session::new("e\u{301}👩‍💻");
    s.keys("yl$2p");
    s.check("e\u{301}👩‍💻e\u{301}e\u{301}", 0, 3);
}

#[test]
fn visual_put_replaces_backward_selection_but_only_p_captures_it() {
    for (keys, captured) in [("vly$vh2p", "ab"), ("vly$vh2P", "xy")] {
        let mut s = Session::new("xy-ab");
        s.keys(keys);
        s.check("xy-xyxy", 0, 6);
        s.captured(captured, false);
        assert_eq!(s.buffer.revision(), 1);
    }
}

#[test]
fn visual_put_of_lines_separates_the_unselected_prefix_and_suffix() {
    for (keys, captured, linewise) in [("yyjlvlp", "bc", false), ("yyjlvlP", "  xy\n", true)] {
        let mut s = Session::new("  xy\nabcd");
        s.keys(keys);
        s.check("  xy\na\n  xy\nd", 2, 2);
        s.captured(captured, linewise);
        assert_eq!(s.buffer.revision(), 1);
    }
}

#[test]
fn missing_register_and_excessive_counts_do_not_change_text_or_register() {
    let mut s = Session::new("abc");
    s.keys("pP");
    s.check("abc", 0, 0);
    assert!(s.buffer.unnamed.is_none());
    s.keys("yew999999999999999999999999999999p");
    s.check("abc", 0, 2);
    s.captured("abc", false);
    assert_eq!(s.buffer.revision(), 0);
    s.keys("P");
    s.check("ababcc", 0, 4);
}
