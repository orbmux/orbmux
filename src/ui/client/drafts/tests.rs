use super::*;
use anyhow::Result;

fn fixture() -> Result<(tempfile::TempDir, Config)> {
    let dir = tempfile::tempdir()?;
    let mut config: Config = serde_json::from_str(
        r#"{"thread":"devbox/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
    )?;
    config.directory = dir.path().to_owned();
    Ok((dir, config))
}

fn reply() -> Target {
    Target::Reply {
        session: "origin/work".into(),
        thread: "devbox/thread".into(),
    }
}

#[test]
fn late_acknowledgement_never_consumes_the_newer_revision() -> Result<()> {
    let (_dir, cfg) = fixture()?;
    let book = Book::new(&cfg);
    let view = book.open(reply());
    view.insert("one");
    let ticket = view.begin()?;
    let cold = Book::new(&cfg);
    assert_eq!(cold.records()?[0].state, State::Uncertain);
    let peer = book.open(reply());
    peer.insert(" two");
    ticket.acknowledge()?;
    assert_eq!(view.text(), "one two");
    let fresh = Book::new(&cfg);
    assert_eq!(fresh.open(reply()).text(), "one two");
    Ok(())
}

#[test]
fn cleared_history_is_not_used_by_a_late_external_editor() -> Result<()> {
    let (_dir, cfg) = fixture()?;
    let book = Book::new(&cfg);
    let view = book.open(reply());
    view.insert("old draft");
    let before = view.record();
    view.insert("!");
    assert!(book.discard(&before).is_err());
    book.discard(&view.record())?;
    view.replace("late text");
    assert!(!view.live());
    assert!(book.records()?.is_empty());
    assert_eq!(book.open(reply()).text(), "");
    Ok(())
}

#[test]
fn failed_storage_keeps_dirty_text_and_can_retry() -> Result<()> {
    let (_dir, cfg) = fixture()?;
    let path = cfg.directory.join("private-drafts");
    std::fs::write(&path, "blocked")?;
    let book = Book::new(&cfg);
    let view = book.open(reply());
    view.insert("retained text");
    assert!(book.dirty());
    assert!(view.begin().is_err());
    assert_eq!(view.text(), "retained text");
    std::fs::remove_file(path)?;
    book.retry();
    assert!(!book.dirty());
    assert_eq!(Book::new(&cfg).open(reply()).text(), "retained text");
    Ok(())
}

#[test]
fn review_does_not_authorize_another_uncertain_send_or_a_new_fork() -> Result<()> {
    let (_dir, cfg) = fixture()?;
    let book = Book::new(&cfg);
    let primary = book.open(reply());
    primary.insert("original");
    let reviewed = book.attach(primary.record(), true);
    let sibling = book.attach(primary.record(), true);
    let ticket = reviewed.begin()?;
    drop(ticket); // No acknowledgement arrived.
    assert!(reviewed.begin().is_err());
    assert!(sibling.begin().is_err());
    let recovered = book.attach(primary.record(), true);
    Book::new(&cfg).open(reply()).insert(" elsewhere");
    recovered.insert(" here");
    assert!(recovered.record().conflict);
    assert!(recovered.begin().is_err());
    book.attach(recovered.record(), true)
        .begin()?
        .acknowledge()?;
    assert_eq!(book.records()?.len(), 1);
    Ok(())
}

#[test]
fn plugin_operations_require_the_original_view_selection_and_durable_revision() -> Result<()> {
    let (_dir, cfg) = fixture()?;
    let book = Book::new(&cfg);
    let view = book.open(reply());
    view.insert("café");
    let version = view.version()?;
    let peer = book.open(reply());
    assert!(peer.check_version(&version).is_err());
    view.apply_plugin(&version, &[], Some(0..3))?;
    assert!(view.check_version(&version).is_err());
    let selected = view.version()?;
    assert!(
        view.apply_plugin(&selected, &[(0..1, "C".into()), (3..4, "!".into())], None)
            .is_err()
    );
    assert_eq!(view.text(), "café");
    let other = Book::new(&cfg).open(reply());
    other.insert(" elsewhere");
    assert!(
        view.apply_plugin(&selected, &[(0..3, "old".into())], None)
            .is_err()
    );
    assert_eq!(view.text(), "café");
    assert_eq!(book.records()?.len(), 1);
    Ok(())
}

fn press(view: &View, text: &str) {
    for c in text.chars() {
        view.key(KeyEvent::from(crossterm::event::KeyCode::Char(c)));
    }
}

#[test]
fn vim_is_opt_in_per_view_and_insert_state_survives_redraw() -> Result<()> {
    use crossterm::event::{KeyCode, KeyModifiers};
    let (_dir, cfg) = fixture()?;
    let book = Book::new(&cfg);
    let modal = book.open(reply());
    let plain = book.open(reply());
    modal.set_vim(true);
    assert_eq!(modal.vim_mode(), Some("NORMAL"));
    assert!(modal.vim_idle());
    assert_eq!(plain.vim_mode(), None);
    assert!(!modal.vim_escape());
    press(&modal, "d");
    assert!(!modal.vim_idle());
    assert!(modal.vim_escape());
    press(&modal, "iA");
    modal.set_vim(true);
    assert_eq!(modal.vim_mode(), Some("INSERT"));
    modal.key(KeyEvent::from(KeyCode::F(3)));
    modal.key(KeyEvent::from(KeyCode::Enter));
    modal.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::ALT));
    press(&modal, "B");
    assert_eq!(plain.text(), "A\n\nB");
    assert!(modal.vim_escape());
    assert!(!modal.vim_escape());
    press(&modal, "u");
    assert_eq!(plain.text(), "");
    modal.key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
    assert_eq!(plain.text(), "A\n\nB");
    modal.set_vim(false);
    assert_eq!(modal.vim_mode(), None);
    press(&modal, "!i");
    assert_eq!(plain.text(), "A\n\nB!i");
    assert_eq!(Book::new(&cfg).open(reply()).text(), plain.text());
    Ok(())
}

#[test]
fn visual_draft_selection_tracks_edits_and_supports_authorized_formatting() -> Result<()> {
    let (_dir, cfg) = fixture()?;
    let book = Book::new(&cfg);
    let plain = book.open(reply());
    let modal = book.open(reply());
    modal.insert("a👩‍💻e\u{301}z");
    modal.set_vim(true);
    press(&modal, "0hhlvl");
    assert_eq!(modal.vim_mode(), Some("VISUAL"));
    assert_eq!(&modal.text()[modal.selection()], "👩‍💻e\u{301}");
    plain.apply_plugin(&plain.version()?, &[], Some(0..0))?;
    plain.insert("界\n");
    assert_eq!(&modal.text()[modal.selection()], "👩‍💻e\u{301}");
    let selected = modal.version()?;
    modal.apply_plugin(&selected, &[(modal.selection(), "OK".into())], None)?;
    assert_eq!(plain.text(), "界\naOKz");
    assert!(modal.vim_idle());
    press(&modal, "u");
    assert_eq!(plain.text(), "界\na👩‍💻e\u{301}z");
    modal.apply_plugin(&modal.version()?, &[], Some(0.."界\n".len()))?;
    assert_eq!(&modal.text()[modal.selection()], "界\n");
    assert!(modal.vim_escape());
    assert!(modal.vim_idle());
    Ok(())
}

#[test]
fn vim_draft_registers_are_private_and_literal_paste_and_editor_keep_history() -> Result<()> {
    let (_dir, cfg) = fixture()?;
    let book = Book::new(&cfg);
    let view = book.open(reply());
    view.set_vim(true);
    view.insert("dd:quit\nsecret");
    assert_eq!(view.text(), "dd:quit\nsecret");
    press(&view, "yy");
    let other = book.open(Target::Reply {
        session: "origin/work".into(),
        thread: "devbox/other".into(),
    });
    other.set_vim(true);
    press(&other, "p");
    assert_eq!(other.text(), "");
    press(&view, "p");
    assert_eq!(view.text(), "dd:quit\nsecret\nsecret");
    press(&view, "uA.");
    view.replace("edited");
    assert_eq!(view.vim_mode(), Some("INSERT"));
    press(&view, "?");
    assert_eq!(view.text(), "edited?");
    assert!(view.vim_escape());
    press(&view, "u");
    assert_eq!(view.text(), "edited");
    press(&view, "u");
    assert_eq!(view.text(), "dd:quit\nsecret.");
    book.discard(&view.record())?;
    view.set_vim(true);
    assert_eq!(view.vim_mode(), None);
    assert!(!view.vim_escape());
    let fresh = book.open(reply());
    fresh.set_vim(true);
    press(&fresh, "up");
    assert_eq!(fresh.text(), "");
    Ok(())
}

#[test]
fn formatter_saves_the_visible_vim_caret_at_the_end_of_a_line() -> Result<()> {
    for keys in ["", "v", "A"] {
        let (_dir, cfg) = fixture()?;
        let view = Book::new(&cfg).open(reply());
        view.insert("foo");
        view.set_vim(true);
        press(&view, keys);
        view.apply_plugin(&view.version()?, &[(0..3, "new界".into())], None)?;
        assert_eq!(view.caret(), if keys == "A" { "new界".len() } else { 3 });
        assert_eq!(
            Book::new(&cfg).open(reply()).caret(),
            view.caret(),
            "{keys}"
        );
    }
    Ok(())
}
