use super::*;

fn output(text: &str) -> Output {
    Output {
        text: text.into(),
        failed: false,
    }
}

#[test]
fn reset_discards_even_a_late_reply_and_closing_alone_keeps_history() {
    let session = Session::default();
    let mut modal = None;
    let (reply, result) = mpsc::channel();
    session.scratch.borrow_mut().pending = Some(("old".into(), result));
    session.open(
        &mut modal,
        Lua::Scratch,
        Snapshot::default(),
        |_| unreachable!(),
    );
    assert!(modal.as_ref().unwrap().busy());
    session.open(
        &mut modal,
        Lua::Reset,
        Snapshot::default(),
        |_| unreachable!(),
    );
    assert!(reply.send(Ok(output("late"))).is_err());
    assert!(session.scratch.borrow().history.is_empty());
    assert!(!modal.as_ref().unwrap().busy());

    for i in 0..HISTORY + 2 {
        session
            .scratch
            .borrow_mut()
            .record(format!("run={i}"), output("done"));
    }
    drop(modal.take());
    session.open(
        &mut modal,
        Lua::Scratch,
        Snapshot::default(),
        |_| unreachable!(),
    );
    let mut view = modal.unwrap();
    for _ in 0..HISTORY {
        view.key(KeyEvent::new(Key::Char('p'), KeyModifiers::CONTROL));
    }
    let frame = view.frame(80, 16, Theme::default()).0.join("\n");
    assert!(frame.contains("History 1/32 · run=2"));
    assert_eq!(session.scratch.borrow().history.len(), HISTORY);
}

#[test]
fn output_scroll_and_cursor_stay_in_bounds_after_resize() {
    let session = Session::default();
    let mut modal = None;
    session.open(
        &mut modal,
        Lua::Scratch,
        Snapshot::default(),
        |_| unreachable!(),
    );
    let mut view = modal.unwrap();
    view.paste("print(1)");
    session
        .scratch
        .borrow_mut()
        .record("long".into(), output("one\ntwo\nthree\nfour\nfive\nsix"));
    view.frame(40, 8, Theme::default());
    view.key(KeyEvent::new(Key::PageDown, KeyModifiers::NONE));
    view.key(KeyEvent::new(Key::PageDown, KeyModifiers::NONE));
    let frame = view.frame(40, 8, Theme::default()).0.join("\n");
    assert!(frame.contains("six") && !frame.contains("one"));
    view.key(KeyEvent::new(Key::PageUp, KeyModifiers::NONE));
    view.key(KeyEvent::new(Key::PageUp, KeyModifiers::NONE));
    for line in ["one", "two", "three", "four", "five", "six"] {
        let frame = view.frame(40, 6, Theme::default()).0.join("\n");
        assert!(frame.contains(line), "skipped {line} in {frame}");
        view.key(KeyEvent::new(Key::PageDown, KeyModifiers::NONE));
    }
    for w in 0..10 {
        for h in 0..10 {
            let (lines, caret) = view.frame(w, h, Theme::default());
            assert!(lines.len() <= h);
            assert!(caret.is_none_or(|(row, col)| row < h && col < w));
        }
    }
}

#[test]
fn thread_projection_cannot_leak_excerpts_even_if_the_source_has_a_grant() {
    let row = Summary {
        thread_name: "public".into(),
        session_name: "private".into(),
        workspace_name: "private".into(),
        last_user_message: Some("private".into()),
        last_agent_message: Some("private".into()),
        ..Default::default()
    };
    let projected = threads(&vec![row; 300]);
    assert_eq!(projected.len(), 256);
    let json = serde_json::to_string(&projected).unwrap();
    assert!(json.contains("public"));
    assert!(!json.contains("private"));
}

fn attached() -> Result<(
    crate::plugins::runtime::playground::Session,
    Session,
    Option<View>,
)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/debug.orbmux");
    let mut play = crate::plugins::runtime::playground::Session::open(&path, None, &[])?;
    let session = Session::default();
    let mut modal = None;
    session.open(
        &mut modal,
        Lua::Attach("debug"),
        Snapshot::default(),
        |job| play.dispatch(job).map(|_| ()),
    );
    let view = modal.as_mut().unwrap();
    view.refresh();
    assert!(matches!(view.binding, Binding::Live(_)));
    Ok((play, session, modal))
}

#[test]
fn live_reset_hides_unfinished_results_but_still_refreshes_the_changed_board() -> Result<()> {
    let (_play, session, mut modal) = attached()?;
    let mut queued = None;
    session.open(
        &mut modal,
        Lua::Eval("private = 1"),
        Snapshot::default(),
        |job| {
            queued = Some(job);
            Ok(())
        },
    );
    session.open(
        &mut modal,
        Lua::Reset,
        Snapshot::default(),
        |_| unreachable!(),
    );
    let Some(Job::Console(crate::plugins::runtime::debug::Request::Eval(_, _, reply))) = queued
    else {
        panic!()
    };
    let _ = reply.send(Ok(output("old result")));
    assert_eq!(session.updates(), ["debug.orbmux"]);
    let view = modal.as_mut().unwrap();
    assert!(view.state.borrow().history.is_empty());
    assert!(
        !view
            .frame(80, 20, Theme::default())
            .0
            .join("\n")
            .contains("old result")
    );
    Ok(())
}

#[test]
fn failed_worker_check_erases_the_editor_and_history_without_showing_worker_errors() -> Result<()> {
    let (_play, session, mut modal) = attached()?;
    let view = modal.as_mut().unwrap();
    view.paste("old editor");
    view.state
        .borrow_mut()
        .record("old input".into(), output("old result"));
    session.open(
        &mut modal,
        Lua::Eval("new input"),
        Snapshot::default(),
        |job| {
            let Job::Console(crate::plugins::runtime::debug::Request::Eval(_, _, reply)) = job
            else {
                panic!()
            };
            reply.send(Err(anyhow::anyhow!("sensitive error"))).unwrap();
            Ok(())
        },
    );
    let view = modal.as_mut().unwrap();
    let mut line = Some(query::CommandLine::default());
    line.as_mut().unwrap().paste("lua =old");
    let frame = view
        .with_command_line(80, 20, Theme::default(), &mut line)
        .0
        .join("\n");
    assert!(line.is_none());
    line = Some(query::CommandLine::default());
    view.with_command_line(80, 20, Theme::default(), &mut line);
    assert!(line.is_some());
    assert!(frame.contains("Lua detached"), "{frame}");
    assert!(view.state.borrow().history.is_empty());
    for text in [
        "old editor",
        "old input",
        "old result",
        "new input",
        "sensitive error",
    ] {
        assert!(!frame.contains(text));
    }
    Ok(())
}

#[test]
fn typeahead_waits_for_the_target_before_it_can_edit() {
    let mut pane = Pane::default();
    let mut queued = None;
    Session::default().open(
        &mut pane.console,
        Lua::Attach("board"),
        Snapshot::default(),
        |job| {
            queued = Some(job);
            Ok(())
        },
    );
    let typing = Event::Key(KeyEvent::new(Key::Char('i'), KeyModifiers::NONE));
    assert!(pane.defer_input(&typing));
    assert!(pane.defer_input(&Event::Paste("state.n = 1".into())));
    drop(queued);
    pane.console.as_mut().unwrap().refresh();
    assert!(!pane.defer_input(&typing));
}
