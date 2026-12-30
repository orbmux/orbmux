use super::*;
use crate::model::{
    Outcome, ProviderEvent as Update, Report, ThreadContext,
    lifecycle::{ReplyAction, RequestId, RequestKind},
};

fn started() -> (State, String) {
    let mut state = State::new(
        "host/thread".into(),
        None,
        ThreadContext {
            session_host: "host".into(),
            session_id: "s".into(),
            session_name: "Work".into(),
            thread_name: "Private first line".into(),
            directory: "/work".into(),
        },
    );
    state.queue_user_input("prompt".into(), None).unwrap();
    let id = state.begin().id;
    (state, id)
}

fn delta(text: &str) -> Update {
    Update::TextDelta { text: text.into() }
}

fn visible(handles: &[Handle]) -> Vec<(&str, &str)> {
    handles
        .iter()
        .filter_map(|h| Some((h.kind, h.text.as_deref()?)))
        .collect()
}

#[test]
fn stream_keeps_identity_across_coalescing_insertions_and_completion() {
    let (mut state, id) = started();
    state.apply(&id, delta("in")).unwrap();
    let (_, first) = reader(state.clone());
    assert_eq!(visible(&first), [("user", "prompt")]);
    assert_eq!(first[1].kind, "assistant");
    state.apply(&id, delta(" progress")).unwrap();
    let mut tool = state.history.last().unwrap().clone();
    tool.kind = "activity".into();
    tool.text = "private tool".into();
    state.history.insert(1, tool);
    let (entries, growing) = reader(state.clone());
    assert_eq!(entries.len(), growing.len());
    assert!(matches!(&entries[2], Entry::Agent(text) if text == "in progress"));
    assert_eq!(first[1].id, growing[2].id);
    assert_eq!(visible(&growing), [("user", "prompt")]);
    state.apply(&id, Update::Completed).unwrap();
    let (_, complete) = reader(state.clone());
    assert_eq!(first[1].id, complete[2].id);
    assert_eq!(
        visible(&complete),
        [("user", "prompt"), ("assistant", "in progress")]
    );
    assert!(complete.iter().all(|h| !h.id.contains(&id)));
    state.history[1].text = "different private tool".into();
    let (_, revised) = reader(state.clone());
    assert_eq!(growing[1].id, revised[1].id);
    state.thread = "host/different".into();
    assert_ne!(first[1].id, reader(state).1[2].id);
}

#[test]
fn answers_requests_tools_and_unsent_text_are_never_transcript_text() {
    let (mut state, id) = started();
    let q = RequestId::Text("private question ID".into());
    for event in [
        Update::Activity {
            text: "private tool".into(),
        },
        Update::Request {
            kind: RequestKind::Approval,
            id: RequestId::Text("private approval ID".into()),
            text: "private approval".into(),
            approval_choices: Default::default(),
        },
        delta("ordinary reply\n\nprivate"),
        Update::AsyncQuestion {
            id: q.clone(),
            text: "private question?".into(),
            delta: " question?".into(),
        },
        Update::RequestResolved {
            id: q,
            reply: Some(ReplyAction::Answer {
                text: "private answer".into(),
            }),
        },
        Update::Submitted {
            key: "v1".into(),
            text: "result one".into(),
        },
        Update::Submitted {
            key: "v2".into(),
            text: "result two".into(),
        },
        Update::Completed,
    ] {
        state.apply(&id, event).unwrap();
    }
    state
        .queue_user_input("private queue".into(), None)
        .unwrap();
    state.draft = Some("private draft".into());
    let (entries, handles) = reader(state.clone());
    assert_eq!(entries.len(), handles.len());
    assert_eq!(
        handles.iter().map(|h| h.kind).collect::<Vec<_>>(),
        [
            "user",
            "tool",
            "approval",
            "assistant",
            "question",
            "answer",
            "result",
            "result",
            "private",
            "private"
        ]
    );
    assert!(handles.iter().all(|h| !h.id.contains("private")));
    assert_eq!(
        handles.iter().map(|h| &h.id).collect::<HashSet<_>>().len(),
        handles.len()
    );
    assert_eq!(
        visible(&handles),
        [
            ("user", "prompt"),
            ("assistant", "ordinary reply\n\n"),
            ("result", "result one"),
            ("result", "result two")
        ]
    );
    state.turns[0].input.as_mut().unwrap().pi_command = true;
    assert!(visible(&reader(state.clone()).1).is_empty());
    state.turns[0].input.as_mut().unwrap().pi_command = false;
    state.history.clear();
    assert!(visible(&reader(state).1).is_empty());
}

#[test]
fn a_retracted_question_never_shares_its_handle_with_the_next_message() {
    let (mut state, id) = started();
    state.apply(&id, delta("private prefix")).unwrap();
    let (_, before) = reader(state.clone());
    for event in [
        Update::AsyncQuestion {
            id: RequestId::Text("q".into()),
            text: "private prefix?".into(),
            delta: "?".into(),
        },
        delta("\n\nnew message"),
        Update::Completed,
    ] {
        state.apply(&id, event).unwrap();
    }
    let (_, after) = reader(state);
    assert_eq!(after[1].kind, "question");
    assert_ne!(before[1].id, after[2].id);
    assert_eq!(
        visible(&after),
        [("user", "prompt"), ("assistant", "\n\nnew message")]
    );
}

#[test]
fn final_report_is_only_public_as_a_result() {
    let (mut state, _) = started();
    state
        .finish(
            Report {
                outcome: Outcome::Done,
                text: "submitted report".into(),
                peer_message: None,
            },
            123,
        )
        .unwrap();
    let (_, handles) = reader(state);
    assert_eq!(
        visible(&handles),
        [("user", "prompt"), ("result", "submitted report")]
    );
}

#[test]
fn malformed_duplicate_turn_ids_cannot_publish_unverified_results() {
    let (mut state, id) = started();
    state
        .apply(
            &id,
            Update::Submitted {
                key: "v1".into(),
                text: "verified".into(),
            },
        )
        .unwrap();
    let mut unverified = state.turns[0].clone();
    unverified.input.as_mut().unwrap().pi_command = true;
    unverified.submissions[0].text = "private command".into();
    state.turns.insert(0, unverified);
    let (_, handles) = reader(state);
    assert_eq!(
        visible(&handles),
        [("user", "prompt"), ("result", "verified")]
    );
    assert!(handles[0].text.is_none());
    assert!(handles[1].text.is_none());
}

#[test]
fn corrected_question_does_not_inherit_identical_text_from_a_later_reply() {
    let (mut state, id) = started();
    for event in [
        delta("\n\nsame words"),
        Update::AsyncQuestion {
            id: RequestId::Text("q".into()),
            text: "corrected question?".into(),
            delta: "\n\ncorrected question?".into(),
        },
        delta("\n\nsame words"),
        Update::Completed,
    ] {
        state.apply(&id, event).unwrap();
    }
    let (_, handles) = reader(state);
    assert_eq!(handles[1].kind, "assistant");
    assert!(handles[1].text.is_none());
    assert_eq!(handles[3].text.as_deref(), Some("\n\nsame words"));
}

#[test]
fn older_turns_keep_identity_and_worker_answers_are_render_only() {
    let (mut state, _) = started();
    state
        .finish(
            Report {
                outcome: Outcome::NeedsHuman,
                text: "private question".into(),
                peer_message: None,
            },
            123,
        )
        .unwrap();
    let (_, first) = reader(state.clone());
    state
        .queue_user_input("private answer".into(), None)
        .unwrap();
    state.begin();
    state
        .finish(
            Report {
                outcome: Outcome::Continue,
                text: "ordinary reply".into(),
                peer_message: None,
            },
            456,
        )
        .unwrap();
    let (_, handles) = reader(state);
    assert!(handles.starts_with(&first));
    assert_ne!(handles[0].id, handles[2].id);
    assert_eq!(
        visible(&handles),
        [("user", "prompt"), ("assistant", "ordinary reply")]
    );
}
