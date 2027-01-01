use super::thread::Entry;
use crate::model::lifecycle::{PendingRequest, RequestKind, Submission, failure_message};
use crate::model::{Event, Input, Source, State, lifecycle::TurnOutcome};
use crate::protocol::excerpts::verified_turns;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

#[cfg(test)]
mod tests;

/// One handle per host entry. Only the verified text can cross the reader
/// grant boundary. A private entry stays entirely outside the plugin model.
#[derive(Clone, PartialEq, Eq)]
pub struct Handle {
    pub id: String,
    pub kind: &'static str,
    pub text: Option<String>,
}

#[derive(Clone, Default)]
struct VerifiedInput {
    prompt: Option<String>,
    allow_results: bool,
}

#[derive(Default)]
struct Transcript {
    entries: Vec<Entry>,
    handles: Vec<Handle>,
    scope: Sha256,
    counts: HashMap<&'static str, usize>,
}

impl Transcript {
    fn begin(&mut self, thread: &str, turn: &str) {
        self.scope = Sha256::new();
        for field in [thread, turn] {
            self.scope.update((field.len() as u64).to_be_bytes());
            self.scope.update(field);
        }
        self.counts.clear();
    }

    fn push(&mut self, kind: &'static str, entry: Entry, text: Option<String>) {
        // Per-kind ordinals survive unrelated activity, coalesced deltas and
        // changing text. Never recycle a retracted question prefix's identity.
        let mut key = self.scope.clone().chain_update(kind);
        if let Entry::Result { id, .. } = &entry {
            key.update(id.as_bytes());
        } else {
            let count = self.counts.entry(kind).or_default();
            key.update((*count as u64).to_be_bytes());
            *count += 1;
        }
        self.handles.push(Handle {
            id: format!("{:x}", key.finalize()),
            kind,
            text,
        });
        self.entries.push(entry);
    }

    fn render(&mut self, kind: &'static str, entry: Entry) {
        self.push(kind, entry, None);
    }

    fn request(&mut self, request: &PendingRequest) {
        let kind = match request.kind {
            RequestKind::Question => "question",
            RequestKind::Approval => "approval",
        };
        self.render(kind, Entry::Request(request.clone()));
    }

    fn result(&mut self, submission: &Submission, verified: bool) {
        self.push(
            "result",
            Entry::Result {
                id: submission.id,
                text: submission.text.clone(),
                findings: submission.findings.clone(),
            },
            verified.then(|| submission.text.clone()),
        );
    }
}

fn peer_entry(state: &State, input: &Input, queued: bool) -> Entry {
    let source = input.from.as_ref().or(state.peer.as_ref());
    let label = input.kind.map_or("Message", |kind| kind.label());
    let label = source.map_or_else(|| "Peer turn".into(), |from| format!("{label} from {from}"));
    let label = if queued {
        format!("Queued · {label}")
    } else {
        label
    };
    Entry::Labeled(label, input.text.clone())
}

fn delivery(event: &Event, undelivered: &HashSet<&str>) -> Entry {
    let incoming = event.kind == "peer_received";
    let mut label = match &event.peer {
        Some(peer) => format!(
            "{} {} {}",
            peer.kind.map_or("Message", |k| k.label()),
            if incoming { "from" } else { "to" },
            peer.address
        ),
        None if incoming => "Peer delivery".into(),
        None => "Sent to peer".into(),
    };
    if !incoming
        && event
            .peer
            .as_ref()
            .is_some_and(|p| undelivered.contains(p.id.as_str()))
    {
        label.push_str(" · undelivered");
    }
    Entry::Labeled(label, event.text.clone())
}

/// Use the ordered event log for streaming text and activity, and the durable
/// turn records for submitted versions, original request IDs and older replies.
pub fn reader(mut state: State) -> (Vec<Entry>, Vec<Handle>) {
    // Verify against the original, ordered history before consuming it. Use
    // exactly the public conversation's slices, never the rendered strings.
    // Keep permission on the verified record even in malformed snapshots
    // that reuse a turn ID.
    let mut inputs = vec![VerifiedInput::default(); state.turns.len()];
    let mut replies = HashMap::new();
    for verified in verified_turns(&state) {
        inputs[verified.index] = VerifiedInput {
            prompt: verified.user.map(str::to_owned),
            allow_results: true,
        };
        for (index, text) in verified.reply_runs() {
            if !verified.is_submission(text) {
                replies.insert(index, text.to_owned());
            }
        }
    }
    let mut events: HashMap<String, Vec<(usize, Event)>> = HashMap::new();
    let undelivered = state.outbox.iter().map(|m| m.id.as_str()).collect();
    let message_ids: HashSet<_> = state
        .inbox
        .iter()
        .chain(state.turns.iter().filter_map(|t| t.input.as_ref()))
        .filter_map(|i| i.message_id.as_deref())
        .collect();
    let mut unbound = Vec::new();
    let mut legacy_inputs = Vec::new();
    // Consume the snapshot so large tool outputs move into the reader intact.
    for (index, mut event) in std::mem::take(&mut state.history).into_iter().enumerate() {
        if event.kind == "peer_received"
            && event
                .peer
                .as_ref()
                .is_some_and(|p| message_ids.contains(p.id.as_str()))
        {
            continue;
        }
        if let Some(id) = event.turn_id.take() {
            events.entry(id).or_default().push((index, event));
        } else if event.kind == "peer_received" && event.peer.is_some() {
            unbound.push(delivery(&event, &undelivered));
        } else if matches!(
            event.kind.as_str(),
            "user_turn" | "peer_turn" | "scheduled_turn"
        ) {
            legacy_inputs.push(event);
        }
    }
    let mut legacy_inputs = legacy_inputs.into_iter();
    let mut transcript = Transcript::default();
    for (turn, verified) in state.turns.iter().zip(inputs) {
        transcript.begin(&state.thread, &turn.id);
        let turn_events = events.remove(&turn.id).unwrap_or_default();
        if let Some(input) = &turn.input {
            match input.source {
                Source::User => {
                    transcript.push("user", Entry::User(input.text.clone()), verified.prompt)
                }
                Source::Peer => transcript.render("peer", peer_entry(&state, input, false)),
                Source::Autopilot => {
                    let goal = turn_events
                        .iter()
                        .find(|(_, e)| e.kind == "scheduled_turn")
                        .map_or(&input.text, |(_, e)| &e.text);
                    transcript.render(
                        "notice",
                        Entry::Labeled("Autopilot · scheduled turn".into(), goal.clone()),
                    );
                }
            }
        } else if let Some(input) = legacy_inputs.next() {
            match input.kind.as_str() {
                "peer_turn" => transcript.render("peer", Entry::Labeled("Peer".into(), input.text)),
                "scheduled_turn" => {
                    transcript.render("notice", Entry::Labeled("Autopilot".into(), input.text))
                }
                _ => transcript.render("user", Entry::User(input.text)),
            }
        }
        let mut requests = turn.requests();
        let mut last_request = None;
        let mut submissions = turn.submissions.iter();
        let mut streamed = false;
        for (index, event) in turn_events {
            match event.kind.as_str() {
                "peer_sent" | "peer_received" => {
                    transcript.render("peer", delivery(&event, &undelivered))
                }
                "no_progress" | "turn_limit" | "waiting_for_peer" => {
                    transcript.render("notice", Entry::Labeled("Autopilot".into(), event.text));
                }
                "agent_delta" => {
                    if streamed && let Some(Entry::Agent(text)) = transcript.entries.last_mut() {
                        text.push_str(&event.text);
                    } else {
                        // Codex separates text items in the flat turn reply. An intervening
                        // activity or request already separates them in the reader.
                        let mut text = event.text;
                        if streamed && text.starts_with("\n\n") {
                            text.drain(..2);
                        }
                        transcript.push("assistant", Entry::Agent(text), replies.remove(&index));
                    }
                    streamed = true;
                }
                "activity" => transcript.render(
                    "tool",
                    Entry::Tool {
                        summary: event.text,
                        output: String::new(),
                    },
                ),
                "command_detail" => {
                    if let Some(Entry::Tool { output, .. }) = transcript.entries.last_mut() {
                        *output = event.text;
                    }
                }
                "request" | "async_question" => {
                    if let Some(request) = requests.next() {
                        if event.kind == "async_question" {
                            // The completed question replaces any prefix already
                            // displayed as ordinary streaming agent text.
                            streamed = true;
                            if let Some(prefix) = request.text.strip_suffix(&event.text)
                                && !prefix.is_empty()
                                && let Some(Entry::Agent(text)) = transcript.entries.last_mut()
                                && let Some(before) = text.strip_suffix(prefix)
                            {
                                text.truncate(before.trim_end_matches('\n').len());
                                if text.is_empty() {
                                    transcript.entries.pop();
                                    transcript.handles.pop();
                                }
                            }
                        }
                        last_request = Some(&request.id);
                        transcript.request(request);
                    }
                }
                "question_answered" | "permission_allowed" | "permission_declined" => {
                    if let Some(id) = &event.request_id
                        && Some(id) != last_request
                        && let Some(request) = turn.requests().find(|r| &r.id == id)
                    {
                        transcript.render(
                            "notice",
                            Entry::Labeled("In reply to".into(), request.text.clone()),
                        );
                    }
                    if event.kind == "question_answered" {
                        transcript.render("answer", Entry::User(event.text));
                    } else {
                        transcript.render("notice", Entry::Notice(event.text));
                    }
                }
                "result_submitted" => {
                    // Older stores have ordered versions but no event marking their position.
                    for submission in submissions.by_ref() {
                        transcript.result(submission, verified.allow_results);
                        if submission.id.to_string() == event.text {
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
        if !streamed && !turn.reply.is_empty() {
            transcript.render("assistant", Entry::Agent(turn.reply.clone()));
        }
        for request in requests {
            transcript.request(request);
        }
        for submission in submissions {
            transcript.result(submission, verified.allow_results);
        }
        match &turn.outcome {
            Some(TurnOutcome::Failed { error }) => {
                transcript.render("failed", Entry::Failed(failure_message(error)))
            }
            Some(TurnOutcome::Interrupted { reason }) => transcript.render(
                "interrupted",
                Entry::Interrupted(
                    match reason.as_deref() {
                        Some("Stopped by user.") => "You interrupted this turn.",
                        other => other.unwrap_or_default(),
                    }
                    .into(),
                ),
            ),
            _ => {}
        }
    }
    transcript.begin(&state.thread, "");
    for entry in unbound {
        transcript.render("peer", entry);
    }
    for input in &state.inbox {
        let entry = match input.source {
            Source::Peer => peer_entry(&state, input, true),
            _ => Entry::Labeled("Queued".into(), input.text.clone()),
        };
        transcript.render("private", entry);
    }
    if let Some(draft) = state.draft {
        transcript.render("private", Entry::Draft(draft));
    }
    (transcript.entries, transcript.handles)
}
