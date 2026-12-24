use super::*;

fn key(code: Key) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn keys(scratch: &mut Scratch, input: &str) {
    for c in input.chars() {
        assert_eq!(scratch.input(key(Key::Char(c))).unwrap(), Effect::Stay);
    }
}

#[test]
fn enter_runs_only_the_current_line_or_exact_visual_graphemes() -> Result<()> {
    let mut scratch = Scratch::default();
    scratch.paste("bad\r\n=1 +\r\n  2\r\nbad")?;
    keys(&mut scratch, "gg0j");
    assert_eq!(scratch.input(key(Key::Enter))?, Effect::Eval("=1 +".into()));
    keys(&mut scratch, "j2lvk0");
    assert_eq!(scratch.mode(), "VISUAL");
    assert_eq!(
        scratch.input(key(Key::Enter))?,
        Effect::Eval("=1 +\n  2".into())
    );
    assert_eq!(scratch.mode(), "NORMAL");
    assert_eq!(scratch.doc.buffer().text(), "bad\n=1 +\n  2\nbad");
    keys(&mut scratch, "$vl");
    assert_eq!(scratch.input(key(Key::Enter))?, Effect::Eval("+\n".into()));
    keys(&mut scratch, "0x");
    assert_eq!(scratch.input(key(Key::Enter))?, Effect::Eval("1 +".into()));

    let mut scratch = Scratch::default();
    scratch.paste("x日e\u{301}y")?;
    keys(&mut scratch, "0lvl");
    assert_eq!(
        scratch.input(key(Key::Enter))?,
        Effect::Eval("日e\u{301}".into())
    );
    Ok(())
}

#[test]
fn insert_paste_and_pending_commands_cannot_trigger_console_actions() -> Result<()> {
    let mut scratch = Scratch::default();
    keys(&mut scratch, "iq:");
    assert_eq!(scratch.mode(), "INSERT");
    assert_eq!(scratch.input(key(Key::Enter))?, Effect::Stay);
    scratch.paste(":q\n=42")?;
    assert_eq!(scratch.doc.buffer().text(), "q:\n:q\n=42");
    assert_eq!(scratch.mode(), "INSERT");
    scratch.input(key(Key::Esc))?;
    keys(&mut scratch, "d");
    assert_eq!(scratch.input(key(Key::Enter))?, Effect::Stay);
    keys(&mut scratch, "dqd:");
    keys(&mut scratch, "vg");
    assert_eq!(scratch.input(key(Key::Enter))?, Effect::Stay);
    scratch.input(key(Key::Esc))?;
    for kind in [KeyEventKind::Repeat, KeyEventKind::Release] {
        assert_eq!(
            scratch.input(KeyEvent::new_with_kind(
                Key::Enter,
                KeyModifiers::NONE,
                kind
            ))?,
            Effect::Stay
        );
    }
    assert_eq!(
        scratch.input(KeyEvent::new(Key::Enter, KeyModifiers::CONTROL))?,
        Effect::Stay
    );
    assert_eq!(scratch.input(key(Key::Char(':')))?, Effect::Command);
    assert_eq!(scratch.input(key(Key::Char('q')))?, Effect::Close);
    Ok(())
}

#[test]
fn rejected_changes_preserve_text_caret_and_undo_history() -> Result<()> {
    let mut scratch = Scratch::default();
    let full = "a".repeat(MAX_BYTES);
    assert!(scratch.paste(&format!("{full}x")).is_err());
    assert_eq!(scratch.doc.buffer().text(), "");
    scratch.paste(&full)?;
    keys(&mut scratch, "A");
    assert!(scratch.input(key(Key::Char('!'))).is_err());
    assert!(scratch.input(key(Key::Enter)).is_err());
    scratch.input(key(Key::Esc))?;
    assert!(scratch.input(key(Key::Char('o'))).is_err());
    assert_eq!(scratch.mode(), "NORMAL");
    keys(&mut scratch, "x");
    assert_eq!(scratch.doc.buffer().text().len(), MAX_BYTES - 1);
    for count in ["99999", "99999999999999999999999999"] {
        keys(&mut scratch, count);
        assert!(scratch.input(key(Key::Char('p'))).is_err());
    }
    keys(&mut scratch, "u");
    assert_eq!(scratch.doc.buffer().text(), full);
    scratch.input(KeyEvent::new(Key::Char('r'), KeyModifiers::CONTROL))?;
    keys(&mut scratch, "p");
    assert_eq!(scratch.doc.buffer().text(), full);
    keys(&mut scratch, "v");
    assert!(scratch.paste("日").is_err());
    scratch.paste("b")?;
    assert!(scratch.doc.buffer().text().ends_with('b'));
    Ok(())
}

#[test]
fn ordinary_documents_can_exceed_the_scratch_limit() -> Result<()> {
    let mut regular = Document::new(String::new());
    let id = regular.open();
    let line = "x".repeat(MAX_BYTES + 1);
    regular.input(id, vim::Key::Paste(&line))?;
    for c in "yyp".chars() {
        regular.input(id, vim::Key::Char(c))?;
    }
    assert_eq!(regular.buffer().text(), format!("{line}\n{line}"));
    Ok(())
}

#[test]
fn viewport_follows_wrapped_caret_even_on_tiny_terminals() -> Result<()> {
    let mut scratch = Scratch::default();
    scratch.paste("abcd\nxyz")?;
    let theme = Theme::default();
    assert_eq!(scratch.frame(3, 0, theme), (vec![], None));
    assert_eq!(scratch.frame(0, 3, theme), (vec![], None));
    assert_eq!(
        scratch.frame(1, 1, theme),
        (vec!["z".to_owned()], Some((0, 0)))
    );
    Ok(())
}
