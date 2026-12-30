//! A narrow projection of one addressed thread for authorized plugin views.
use super::{HttpError, Json, Query, Runtime, Selection, State, StatusCode, http_error};
use crate::{
    config::address_parts,
    model::{
        Event, Source, State as Thread, TurnRecord,
        lifecycle::{RequestKind, TurnOutcome},
    },
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

pub(crate) const PATH: &str = "/plugin-excerpts";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Excerpts {
    pub execution_host: String,
    pub thread_id: String,
    pub session_host: String,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_user_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_agent_message: Option<String>,
}

pub(crate) fn tail(text: &str) -> Option<String> {
    let mut remaining = 256;
    let mut span = None;
    for (index, grapheme) in text.grapheme_indices(true).rev() {
        let length = grapheme.chars().count();
        if length > remaining {
            break;
        }
        remaining -= length;
        // Trim whole clusters so a leading combining mark keeps its base.
        if !grapheme
            .chars()
            .all(|c| c.is_whitespace() || c.is_control())
        {
            span.get_or_insert(index..index + grapheme.len()).start = index;
        }
    }
    Some(crate::ui::layout::inline(&text[span?]))
}

pub(super) async fn read(
    State(host): State<Arc<Runtime>>,
    Query(selection): Query<Selection>,
) -> Result<Json<Excerpts>, HttpError> {
    let key = selection
        .thread
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "missing thread".into()))?;
    let (execution_host, thread_id) = address_parts(&key).map_err(http_error)?;
    let threads = host.lock();
    let catalog = &threads.store.data;
    let thread = catalog.thread(&key).map_err(http_error)?;
    let context = &thread.context;
    let session = format!("{}/{}", context.session_host, context.session_id);
    if thread.archived
        || thread.thread != key
        || catalog.session(&session).map_err(http_error)?.archived
    {
        return Err((StatusCode::NOT_FOUND, "thread unavailable".into()));
    }
    let (last_user_message, last_agent_message) = messages(thread);
    Ok(Json(Excerpts {
        execution_host: execution_host.into(),
        thread_id: thread_id.into(),
        session_host: context.session_host.clone(),
        session_id: context.session_id.clone(),
        last_user_message,
        last_agent_message,
    }))
}

fn starts_turn(event: &Event) -> bool {
    matches!(
        event.kind.as_str(),
        "user_turn" | "peer_turn" | "scheduled_turn"
    )
}

// Walk the durable claims backwards. Each claim writes a matching start
// event. Older, unbound transcripts cannot establish message provenance.
pub(crate) struct VerifiedTurn<'a> {
    pub index: usize,
    pub turn: &'a TurnRecord,
    pub user: Option<&'a str>,
    events: &'a [Event],
    offset: usize,
}

pub(crate) fn verified_turns(thread: &Thread) -> impl Iterator<Item = VerifiedTurn<'_>> {
    let mut history = thread.history.as_slice();
    thread
        .turns
        .iter()
        .enumerate()
        .rev()
        .map_while(move |(index, turn)| {
            let start = history.iter().rposition(starts_turn)?;
            let events = &history[start..];
            history = &history[..start];
            (events[0].turn_id.as_ref() == Some(&turn.id)).then_some((index, turn, events, history))
        })
        .filter_map(|(index, turn, events, history)| {
            let input = turn.input.as_ref()?;
            // Provider operations can carry command arguments and tool output.
            if input.pi_command || input.codex_command.is_some() {
                return None;
            }
            // A command worker can end with a question. Its answer starts
            // another user turn, unlike an in-turn question_answered event.
            let user = (input.source == Source::User
                && input.test_origin.is_none()
                && events[0].kind == "user_turn"
                && events[0].text == input.text
                && !history
                    .iter()
                    .rev()
                    .take_while(|e| !starts_turn(e))
                    .any(|e| e.kind == "needs_human"))
            .then_some(input.text.as_str());
            Some(VerifiedTurn {
                index,
                turn,
                user,
                events,
                offset: history.len(),
            })
        })
}

impl<'a> VerifiedTurn<'a> {
    pub fn replies(&self) -> impl Iterator<Item = &'a str> {
        self.reply_runs().map(|(_, text)| text)
    }

    /// Pair each verified message with its first delta in the original history.
    /// A corrected question can discard earlier messages, so matching by
    /// position in the rendered transcript or by text alone is ambiguous.
    pub fn reply_runs(&self) -> impl Iterator<Item = (usize, &'a str)> {
        let offset = self.offset;
        if matches!(self.turn.outcome, Some(TurnOutcome::Completed)) {
            agent_messages(self.turn, self.events).unwrap_or_default()
        } else {
            Vec::new()
        }
        .into_iter()
        .map(move |(index, text)| (offset + index, text))
    }

    pub fn is_submission(&self, text: &str) -> bool {
        // A worker's final report can double as both a delta and a submission.
        self.turn
            .submissions()
            .any(|(_, result)| text.contains(result.trim()) || result.contains(text.trim()))
    }
}

fn messages(thread: &Thread) -> (Option<String>, Option<String>) {
    let (mut user, mut agent) = (None, None);
    for verified in verified_turns(thread) {
        if user.is_none() {
            user = verified.user.and_then(tail);
        }
        if agent.is_none() {
            agent = verified
                .replies()
                .last()
                .filter(|text| !verified.is_submission(text))
                .and_then(tail);
        }
        if user.is_some() && agent.is_some() {
            break;
        }
    }
    (user, agent)
}

// Follow the reader's agent runs without materializing tool output, requests
// or a second transcript. The flat reply can also contain questions. Use it
// only as backing storage for verified, contiguous agent_delta ranges.
fn agent_messages<'a>(turn: &'a TurnRecord, events: &[Event]) -> Option<Vec<(usize, &'a str)>> {
    let mut requests = turn.requests();
    let mut cursor = 0;
    let mut start = None;
    let mut messages = Vec::new();
    for (index, event) in events
        .iter()
        .enumerate()
        .filter(|(_, e)| e.turn_id.as_ref() == Some(&turn.id))
    {
        let mut end = cursor;
        match event.kind.as_str() {
            "agent_delta" | "async_question" => {
                if !turn.reply[cursor..].starts_with(&event.text) {
                    return None;
                }
                cursor += event.text.len();
                if event.kind == "agent_delta" {
                    start.get_or_insert((index, end));
                    continue;
                }
                // A question can be partly or entirely streamed as agent
                // deltas before its identity is known. Remove that prefix.
                let question = requests.next()?;
                if question.kind != RequestKind::Question {
                    return None;
                }
                if event.text.strip_prefix("\n\n") == Some(question.text.as_str()) {
                    // Codex uses the same separator for a new message and a
                    // corrected question. Earlier deltas could be its old text.
                    start = None;
                    messages.clear();
                    continue;
                }
                let prefix = question.text.strip_suffix(&event.text)?;
                if !prefix.is_empty() {
                    turn.reply[start?.1..end].strip_suffix(prefix)?;
                    end -= prefix.len();
                }
            }
            "needs_human" => return None,
            "request" => {
                if requests.next()?.text != event.text {
                    return None;
                }
            }
            "activity"
            | "peer_sent"
            | "peer_received"
            | "question_answered"
            | "permission_allowed"
            | "permission_declined"
            | "result_submitted"
            | "no_progress"
            | "turn_limit"
            | "waiting_for_peer" => {}
            _ => continue,
        }
        if let Some((index, from)) = start.take() {
            let text = &turn.reply[from..end];
            if !text.trim().is_empty() {
                messages.push((index, text));
            }
        }
    }
    if cursor != turn.reply.len() || requests.next().is_some() {
        return None;
    }
    if let Some((index, from)) = start {
        let text = &turn.reply[from..];
        if !text.trim().is_empty() {
            messages.push((index, text));
        }
    }
    Some(messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Outcome, ProviderEvent as Event, Report, ThreadContext,
        lifecycle::{ReplyAction, RequestId, RequestKind},
    };

    fn new() -> Thread {
        Thread::new(
            "host/a".into(),
            None,
            ThreadContext {
                session_host: "host".into(),
                session_id: "s".into(),
                session_name: "Work".into(),
                thread_name: "Private first line".into(),
                directory: "/work".into(),
            },
        )
    }

    fn start(thread: &mut Thread, text: &str) -> String {
        thread.queue_user_input(text.into(), None).unwrap();
        thread.begin().id
    }

    fn report(thread: &mut Thread, outcome: Outcome, text: &str) {
        thread
            .finish(
                Report {
                    outcome,
                    text: text.into(),
                    peer_message: None,
                },
                123,
            )
            .unwrap();
    }

    #[test]
    fn bounds_tails_by_code_points_without_splitting_graphemes() {
        let wide = "界".repeat(255);
        assert_eq!(tail(&format!("old e\u{301}{wide}")), Some(wide));
        let fits = format!("👩‍💻{}", "x".repeat(253));
        assert_eq!(tail(&format!("old {fits}")), Some(fits));
        assert_eq!(tail(&format!("a{}", "\u{301}".repeat(256))), None);
        assert_eq!(tail(" \u{301}word"), Some(" \u{301}word".into()));
        assert_eq!(tail("One\ntwo\tthree\x1b"), Some("One two three".into()));
        assert_eq!(tail(" \r\n"), None);
    }

    #[test]
    fn only_started_user_turns_and_completed_agent_messages_are_visible() {
        let mut thread = new();
        thread.draft = Some("private".into());
        thread.queue_user_input("submitted".into(), None).unwrap();
        assert_eq!(messages(&thread), (None, None));
        let id = thread.begin().id;
        thread.queue_user_input("queued".into(), None).unwrap();
        thread
            .apply(
                &id,
                Event::TextDelta {
                    text: "initial".into(),
                },
            )
            .unwrap();
        assert_eq!(messages(&thread), (Some("submitted".into()), None));
        for event in [
            Event::Activity {
                text: "private tool".into(),
            },
            Event::Request {
                kind: RequestKind::Approval,
                id: RequestId::Text("p".into()),
                text: "private approval".into(),
                approval_choices: Default::default(),
            },
            Event::TextDelta {
                text: "\n\nordinary ".into(),
            },
            Event::TextDelta {
                text: "reply\n\nWhich private".into(),
            },
            Event::AsyncQuestion {
                id: RequestId::Text("q".into()),
                text: "Which private option?".into(),
                delta: " option?".into(),
            },
            Event::RequestResolved {
                id: RequestId::Text("q".into()),
                reply: Some(ReplyAction::Answer {
                    text: "private answer".into(),
                }),
            },
            Event::Submitted {
                key: "v1".into(),
                text: "private submission".into(),
            },
            Event::Completed,
        ] {
            thread.apply(&id, event).unwrap();
        }
        assert_eq!(
            messages(&thread),
            (Some("submitted".into()), Some("ordinary reply".into()))
        );
        thread.history.retain(|e| e.kind != "async_question");
        assert_eq!(messages(&thread).1, None);
    }

    #[test]
    fn a_corrected_question_cannot_publish_its_earlier_stream() {
        let mut thread = new();
        let id = start(&mut thread, "initial");
        for event in [
            Event::TextDelta {
                text: "private version".into(),
            },
            Event::AsyncQuestion {
                id: RequestId::Text("q".into()),
                text: "corrected question?".into(),
                delta: "\n\ncorrected question?".into(),
            },
            Event::Completed,
        ] {
            thread.apply(&id, event).unwrap();
        }
        assert_eq!(messages(&thread).1, None);
    }

    #[test]
    fn provider_commands_are_not_conversation_prompts_or_replies() {
        let mut thread = new();
        start(&mut thread, "/private-command secret");
        report(&mut thread, Outcome::Continue, "private command output");
        let input = thread.turns[0].input.as_mut().unwrap();
        input.pi_command = true;
        assert_eq!(messages(&thread), (None, None));
    }

    #[test]
    fn worker_questions_answers_and_submissions_do_not_become_messages() {
        let mut thread = new();
        start(&mut thread, "initial");
        report(&mut thread, Outcome::NeedsHuman, "private question");
        assert_eq!(messages(&thread), (Some("initial".into()), None));
        start(&mut thread, "private answer");
        report(&mut thread, Outcome::Done, "private submission");
        assert_eq!(messages(&thread), (Some("initial".into()), None));
        start(&mut thread, "follow-up");
        report(&mut thread, Outcome::Continue, "ordinary reply");
        assert_eq!(
            messages(&thread),
            (Some("follow-up".into()), Some("ordinary reply".into()))
        );
    }

    #[test]
    fn no_legacy_fallback_or_peer_scheduled_or_interrupted_text() {
        let mut thread = new();
        start(&mut thread, "initial");
        report(&mut thread, Outcome::Continue, "finished");
        thread.begin();
        report(&mut thread, Outcome::Continue, "next reply");
        thread
            .queue_user_input("private peer".into(), None)
            .unwrap();
        thread.inbox.front_mut().unwrap().source = crate::model::Source::Peer;
        let id = thread.begin().id;
        thread
            .apply(
                &id,
                Event::TextDelta {
                    text: "partial".into(),
                },
            )
            .unwrap();
        thread
            .apply(&id, Event::Interrupted { reason: None })
            .unwrap();
        assert_eq!(
            messages(&thread),
            (Some("initial".into()), Some("next reply".into()))
        );
        thread.turns[0].input = None;
        thread.history.clear();
        assert_eq!(messages(&thread), (None, None));
    }
}
