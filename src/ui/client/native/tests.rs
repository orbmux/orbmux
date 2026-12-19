use super::*;
use crate::editor::{Caret, vim::Mode};

fn press(draft: &mut Draft, code: Key) {
    assert!(draft.key(KeyEvent::from(code)).unwrap());
}

fn focus(draft: &Draft) -> &View {
    let Draft::Buffered(editor) = draft else {
        panic!("no editor")
    };
    &editor.focus.as_ref().unwrap().0
}

#[test]
fn each_visit_opens_in_normal_at_the_last_grapheme_or_empty_line() {
    for (text, end) in [
        ("", Caret::at(0, 0)),
        ("one\n", Caret::at(1, 0)),
        ("one\r\n", Caret::at(1, 0)),
        ("one\na👩‍💻e\u{301}", Caret::at(1, 2)),
    ] {
        let mut draft = Draft::Plain(text.to_owned());
        for _ in 0..2 {
            press(&mut draft, Key::F(3));
            assert_eq!(focus(&draft).mode(), Mode::Normal);
            assert_eq!(focus(&draft).caret(), end);
            press(&mut draft, Key::Char('v'));
            press(&mut draft, Key::Char('0'));
            press(&mut draft, Key::F(3));
            assert!(!draft.active());
            assert_eq!(&*draft, text);
        }
    }
}

#[test]
fn an_unchanged_composer_visit_preserves_undo_but_a_replacement_clears_redo() {
    let mut draft = Draft::Plain("ab".into());
    for key in [Key::F(3), Key::Char('x'), Key::F(3)] {
        press(&mut draft, key);
    }
    draft.edit(|s| *s = "a".into());
    press(&mut draft, Key::F(3));
    press(&mut draft, Key::Char('u'));
    assert_eq!(&*draft, "ab");
    press(&mut draft, Key::F(3));
    draft.edit(|s| *s = "🦀".into());
    press(&mut draft, Key::F(3));
    assert!(
        draft
            .key(KeyEvent::new(Key::Char('r'), KeyModifiers::CONTROL))
            .unwrap()
    );
    assert_eq!(&*draft, "🦀");
}

#[test]
fn only_park_leaves_the_editor_and_passes_through_to_the_composer() {
    let mut draft = Draft::default();
    press(&mut draft, Key::F(3));
    for key in [Key::Char('i'), Key::F(2), Key::F(4), Key::Tab, Key::Enter] {
        press(&mut draft, key);
    }
    for ch in ['c', 'g', 'u'] {
        assert!(
            draft
                .key(KeyEvent::new(Key::Char(ch), KeyModifiers::CONTROL))
                .unwrap()
        );
    }
    assert!(draft.active());
    assert_eq!(&*draft, "\t\n");
    assert!(!draft.key(KeyEvent::from(Key::F(5))).unwrap());
    assert!(!draft.active());
}
