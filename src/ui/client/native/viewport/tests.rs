use super::Viewport;
use crate::editor::{
    Buffer, Caret,
    vim::{Key, View},
};
use crate::ui::layout::{self, Theme};

fn editor(text: &str, line: usize, col: usize) -> (Buffer, View) {
    let buffer = Buffer::new(text);
    let view = View::new(&buffer, Caret::at(line, col)).unwrap();
    (buffer, view)
}

#[test]
fn plugin_buffers_show_their_own_title_mode_and_keys() {
    let (mut buffer, mut view) = editor("hi", 0, 1);
    let mut viewport = Viewport::default();
    for (mode, keys) in [("NORMAL", "q close"), ("INSERT", "Esc Normal")] {
        if mode == "INSERT" {
            view.input(&mut buffer, Key::Char('i')).unwrap();
        }
        let (rows, caret) = viewport.draw(&buffer, &view, "Notes", (40, 4), Theme::default(), keys);
        assert!(rows[0].contains("Notes"));
        assert_eq!(&rows[1..3], ["hi", ""]);
        assert!(rows[3].contains(&format!("{mode} · {keys}")));
        assert_eq!(caret, Some((1, 1)));
    }
}

#[test]
fn small_panes_drop_the_title_and_abbreviate_the_mode() {
    let (buffer, view) = editor("hi", 0, 0);
    let (rows, caret) =
        Viewport::default().draw(&buffer, &view, "Notes", (6, 2), Theme::default(), "q close");
    assert_eq!(rows[0], "hi");
    assert!(rows[1].contains("N     "));
    assert_eq!(caret, Some((0, 0)));
}

#[test]
fn wraps_graphemes_and_preserves_whitespace_and_empty_lines() {
    let text = " e\u{301}👩‍💻界 \r\n\t!\n\n";
    let (buffer, view) = editor(text, 0, 3);
    let (rows, caret) =
        Viewport::default().draw(&buffer, &view, "Edit", (5, 7), Theme::default(), "q close");
    assert_eq!(&rows[1..6], [" e\u{301}👩‍💻", "界 ", "    !", "", ""]);
    assert_eq!(caret, Some((2, 0)));
    assert_eq!(buffer.text(), text);
}

#[test]
fn insert_at_an_exact_wrap_boundary_uses_a_fresh_cell() {
    let (mut buffer, mut view) = editor("abc\nxyz", 0, 2);
    let mut viewport = Viewport::default();
    let (rows, _) = viewport.draw(&buffer, &view, "New", (3, 5), Theme::default(), "q close");
    assert_eq!(&rows[1..4], ["abc", "xyz", ""]);
    view.input(&mut buffer, Key::Char('A')).unwrap();
    let (rows, caret) = viewport.draw(&buffer, &view, "New", (3, 5), Theme::default(), "q close");
    assert_eq!(&rows[1..4], ["abc", "", "xyz"]);
    assert_eq!(caret, Some((2, 0)));
}

#[test]
fn visual_breaks_have_a_cell_and_styling_stops_at_each_row() {
    let (mut buffer, mut view) = editor("abc\r\nxyz", 0, 1);
    for key in ['v', 'j'] {
        view.input(&mut buffer, Key::Char(key)).unwrap();
    }
    let mut viewport = Viewport::default();
    let (rows, caret) = viewport.draw(
        &buffer,
        &view,
        "Notes",
        (40, 4),
        Theme::default(),
        "q close",
    );
    assert_eq!(rows[1], format!("a{}", layout::highlight("bc ", 3)));
    assert_eq!(rows[2], format!("{}z", layout::highlight("xy", 2)));
    assert!(rows[3].contains("VISUAL"));
    assert_eq!(caret, Some((2, 1)));
    let (rows, caret) = viewport.draw(&buffer, &view, "Notes", (3, 4), Theme::default(), "q close");
    assert_eq!(rows[1], layout::highlight(" ", 1));
    assert_eq!(rows[2], format!("{}z", layout::highlight("xy", 2)));
    assert_eq!(caret, Some((2, 1)));
    assert_eq!(buffer.text(), "abc\r\nxyz");
}

#[test]
fn scrolls_only_when_the_caret_leaves_the_visible_rows() {
    let (mut buffer, mut view) = editor("top\nabcdefghi\nend\n", 1, 8);
    let mut viewport = Viewport::default();
    for (keys, body, caret) in [
        ("", ["def", "ghi"], (2, 2)),
        ("3h", ["def", "ghi"], (1, 2)),
        ("3h", ["abc", "def"], (1, 2)),
        ("G", ["end", ""], (2, 0)),
        ("gg", ["top", "abc"], (1, 2)),
    ] {
        for key in keys.chars() {
            view.input(&mut buffer, Key::Char(key)).unwrap();
        }
        let (rows, cursor) =
            viewport.draw(&buffer, &view, "New", (3, 4), Theme::default(), "q close");
        assert_eq!(&rows[1..3], body, "{keys}");
        assert_eq!(cursor, Some(caret), "{keys}");
    }
}

#[test]
fn tiny_panes_and_untrusted_controls_stay_within_the_pane() {
    let text = "界\x1b[2J\u{9b}\r\x07";
    let (buffer, view) = editor(text, 0, 0);
    let mut viewport = Viewport::default();
    let frame = |viewport: &mut Viewport, size| {
        viewport.draw(
            &buffer,
            &view,
            "A\x1b[2J",
            size,
            Theme::default(),
            "q close",
        )
    };
    assert_eq!(frame(&mut viewport, (0, 1)), (vec![], None));
    assert_eq!(frame(&mut viewport, (1, 0)), (vec![], None));
    assert_eq!(
        frame(&mut viewport, (1, 1)),
        (vec!["…".into()], Some((0, 0)))
    );
    let (rows, caret) = frame(&mut viewport, (40, 3));
    assert!(!rows[0].contains("\x1b[2J"));
    assert!(!rows[1].chars().any(char::is_control));
    assert!(rows[1].starts_with('界'));
    assert_eq!(caret, Some((1, 0)));
    assert_eq!(buffer.text(), text);
}
