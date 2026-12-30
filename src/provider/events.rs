use super::{Decision, codex::Message, text_input};
use crate::model::{
    ProviderEvent, check_text,
    lifecycle::{ApprovalChoices, ReadingUpdate, RequestId, RequestKind},
};
use crate::questions::{Choice, Question};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

pub enum Incoming {
    Event(ProviderEvent),
    CompactionStarted,
    Finished {
        remaining: Vec<ProviderEvent>,
        outcome: ProviderEvent,
    },
    Tool {
        id: Value,
        event: ProviderEvent,
    },
    Reject {
        id: Value,
        code: i32,
        reason: String,
        on_current_turn: bool,
    },
}

pub enum Outgoing {
    Response(Value),
    Steer(Value),
}

fn reading<T: DeserializeOwned>(source: &Value, key: &str) -> Result<Option<Option<T>>> {
    source
        .get(key)
        .map(|v| serde_json::from_value(v.clone()))
        .transpose()
        .with_context(|| format!("invalid Codex reading {key}"))
}

pub fn settings(source: &Value, effort_key: &str) -> Result<ProviderEvent> {
    Ok(ProviderEvent::Readings(ReadingUpdate {
        model: reading(source, "model")?,
        effort: reading(source, effort_key)?,
        ..ReadingUpdate::default()
    }))
}

enum Pending {
    Questions(Vec<Question>),
    AsyncQuestion {
        text: String,
        overlapping: bool,
        questions: Vec<Question>,
    },
    Approval(ApprovalChoices),
    Permissions(Value),
}

impl Pending {
    fn response(&self, action: &Decision) -> Result<Value> {
        match (self, action) {
            (Self::Questions(questions), Decision::Answer { text }) => {
                let answers = if questions.len() == 1 {
                    let id = questions[0]
                        .id
                        .clone()
                        .context("missing Codex question ID")?;
                    BTreeMap::from([(id, text.clone())])
                } else {
                    serde_json::from_str::<BTreeMap<String, String>>(text)
                        .context("supply a JSON object mapping each question ID to its answer")?
                };
                ensure!(
                    answers.len() == questions.len(),
                    "answer each question in this request"
                );
                let mut result = serde_json::Map::new();
                for question in questions {
                    let id = question.id.as_ref().context("missing Codex question ID")?;
                    let answer = answers
                        .get(id)
                        .with_context(|| format!("missing answer for {id}"))?;
                    check_text(answer)?;
                    result.insert(id.clone(), json!({"answers": [answer]}));
                }
                Ok(json!({"answers": result}))
            }
            (Self::Approval(choices), Decision::Approve | Decision::Decline) => {
                let (value, allowed) = if matches!(action, Decision::Approve) {
                    ("accept", choices.allow)
                } else {
                    ("decline", choices.decline)
                };
                ensure!(allowed, "Codex did not offer this decision");
                Ok(json!({"decision": value}))
            }
            (Self::Permissions(permissions), Decision::Approve | Decision::Decline) => {
                let granted = if matches!(action, Decision::Approve) {
                    permissions.clone()
                } else {
                    json!({})
                };
                Ok(json!({"permissions": granted, "scope":"turn"}))
            }
            _ => bail!("response does not match this request's kind"),
        }
    }
}

fn field<'a>(source: &'a Value, key: &str) -> Result<&'a str> {
    source[key]
        .as_str()
        .with_context(|| format!("missing Codex {key}"))
}

fn questions(params: &Value) -> Result<(Pending, String)> {
    let values = params["questions"]
        .as_array()
        .context("missing questions")?;
    ensure!(!values.is_empty(), "empty Codex question request");
    let mut ids = HashSet::new();
    let mut questions = Vec::new();
    let mut lines = Vec::new();
    for question in values {
        let id = field(question, "id")?;
        ensure!(ids.insert(id), "duplicate question ID {id}");
        let title = field(question, "question")?;
        lines.push(format!("[{id}] {title}"));
        let mut options = Vec::new();
        for option in question["options"].as_array().into_iter().flatten() {
            let label = field(option, "label")?;
            let description = option["description"].as_str().unwrap_or_default();
            lines.push(format!("  {label}  {description}"));
            if !label.trim().is_empty() {
                options.push(Choice {
                    label: label.into(),
                    description: description.into(),
                });
            }
        }
        questions.push(Question {
            id: Some(id.into()),
            title: title.into(),
            options,
        });
    }
    Ok((Pending::Questions(questions), lines.join("\n")))
}

// Codex normally supplies a rendered copy in text. Keep any accompanying
// context, but also handle snapshots that only supply the structured questions.
fn async_question(item: &Value) -> Option<(Vec<Question>, String)> {
    let questions = item["questions"].as_array()?;
    let rendered = item["text"].as_str().unwrap_or_default();
    let mut lines = Vec::new();
    if !rendered.trim().is_empty() {
        lines.push(rendered.to_owned());
    }
    let mut prompts = Vec::new();
    for question in questions {
        let Some(title) = question["title"].as_str().filter(|s| !s.trim().is_empty()) else {
            continue;
        };
        if !rendered.contains(title) {
            lines.push(title.into());
        }
        let mut options = Vec::new();
        if let Some(values) = question["options"].as_array() {
            for option in values.iter().filter_map(Value::as_str) {
                if option.trim().is_empty() {
                    continue;
                }
                options.push(Choice {
                    label: option.into(),
                    description: String::new(),
                });
                if !rendered
                    .lines()
                    .any(|line| line.trim_start_matches("- ") == option)
                {
                    lines.push(format!("- {option}"));
                }
            }
        }
        prompts.push(Question {
            id: None,
            title: title.into(),
            options,
        });
    }
    (!prompts.is_empty()).then(|| (prompts, lines.join("\n")))
}

pub struct TurnEvents {
    thread: String,
    turn: String,
    pending: HashMap<RequestId, Pending>,
    resolved: HashSet<RequestId>,
    // Keep the streamed prefix until completion, then only the ID to recognize replays.
    messages: HashMap<String, Option<String>>,
    last_text_item: Option<String>,
    // App Server retains a thread's original dynamic tools on resume.
    pub legacy_peer_turn: Option<String>,
    legacy_peer_message: Option<(String, crate::model::DirectedMessage)>,
    active_compaction: Option<String>,
    completed_compactions: HashSet<String>,
    pub last_error: Option<Value>,
}

impl TurnEvents {
    pub fn new(thread: String, turn: String) -> Self {
        Self {
            thread,
            turn,
            pending: HashMap::new(),
            resolved: HashSet::new(),
            messages: HashMap::new(),
            last_text_item: None,
            legacy_peer_turn: None,
            legacy_peer_message: None,
            active_compaction: None,
            completed_compactions: HashSet::new(),
            last_error: None,
        }
    }

    fn request(&mut self, id: &Value, method: &str, params: &Value) -> Result<Incoming> {
        let reject = |code, reason| Incoming::Reject {
            id: id.clone(),
            code,
            reason,
            on_current_turn: true,
        };
        if !matches!(
            method,
            "item/tool/requestUserInput"
                | "item/commandExecution/requestApproval"
                | "item/fileChange/requestApproval"
                | "item/permissions/requestApproval"
                | "item/tool/call"
        ) {
            return Ok(reject(
                -32601,
                format!("Unsupported Codex request {method}"),
            ));
        }
        ensure!(
            params["threadId"] == self.thread && params["turnId"] == self.turn,
            "request belongs to another Codex thread or turn"
        );
        if method == "item/tool/call" {
            if !matches!(
                params["tool"].as_str(),
                Some("orbmux_submit_result" | "orbmux_send_peer" | "orbmux_teammate_test")
            ) || !params["namespace"].is_null()
            {
                return Ok(reject(
                    -32601,
                    format!("Unsupported Codex tool {}", params["tool"]),
                ));
            }
            let key = field(params, "callId")?.to_owned();
            let event = if params["tool"] != "orbmux_submit_result" {
                let message = match serde_json::from_value(params["arguments"].clone()) {
                    Ok(message)
                        if matches!(message, crate::model::DirectedMessage::Test { .. })
                            == (params["tool"] == "orbmux_teammate_test") =>
                    {
                        message
                    }
                    _ => {
                        return Ok(reject(
                            -32602,
                            "Invalid arguments for this peer tool".into(),
                        ));
                    }
                };
                ProviderEvent::PeerMessage { key, message }
            } else {
                let text = field(&params["arguments"], "text")?.to_owned();
                check_text(&text)?;
                ProviderEvent::Submitted { key, text }
            };
            return Ok(Incoming::Tool {
                id: id.clone(),
                event,
            });
        }
        let (pending, kind, text) = if method == "item/tool/requestUserInput" {
            let (pending, text) = questions(params)?;
            (pending, RequestKind::Question, text)
        } else {
            // Include the command, target, reason, and any additional permissions in the prompt.
            let mut details = params
                .as_object()
                .context("missing approval parameters")?
                .clone();
            details.remove("threadId");
            details.remove("turnId");
            let title = match method {
                "item/fileChange/requestApproval" => "Allow these file changes?",
                "item/permissions/requestApproval" => "Grant these permissions for this turn?",
                _ if params["kind"] == "writeStdin" => "Allow input to the running command?",
                _ => "Allow this command?",
            };
            let text = format!("{title}\n{}", serde_json::to_string_pretty(&details)?);
            let pending = if method == "item/permissions/requestApproval" {
                let mut permissions = params["permissions"]
                    .as_object()
                    .context("missing permissions")?
                    .clone();
                permissions.retain(|_, value| !value.is_null());
                Pending::Permissions(Value::Object(permissions))
            } else {
                Pending::Approval(params["availableDecisions"].as_array().map_or_else(
                    ApprovalChoices::default,
                    |values| ApprovalChoices {
                        allow: values.iter().any(|v| v == "accept"),
                        decline: values.iter().any(|v| v == "decline"),
                    },
                ))
            };
            (pending, RequestKind::Approval, text)
        };
        let id: RequestId = serde_json::from_value(id.clone())?;
        ensure!(
            !self.resolved.contains(&id),
            "this Codex request was already resolved"
        );
        let approval_choices = match &pending {
            Pending::Approval(choices) => *choices,
            _ => ApprovalChoices::default(),
        };
        ensure!(
            !matches!(self.pending.get(&id), Some(Pending::AsyncQuestion { .. })),
            "conflicting Codex request ID"
        );
        self.pending.insert(id.clone(), pending);
        Ok(Incoming::Event(ProviderEvent::Request {
            id,
            kind,
            text,
            approval_choices,
        }))
    }

    pub fn questions_for(&self, event: &ProviderEvent) -> Vec<Question> {
        let (ProviderEvent::Request { id, .. } | ProviderEvent::AsyncQuestion { id, .. }) = event
        else {
            return Vec::new();
        };
        match self.pending.get(id) {
            Some(Pending::Questions(q) | Pending::AsyncQuestion { questions: q, .. }) => q.clone(),
            _ => Vec::new(),
        }
    }

    pub fn response(&self, id: &RequestId, action: &Decision) -> Result<Outgoing> {
        let pending = self
            .pending
            .get(id)
            .context("no open Codex request with this ID")?;
        if let (
            Pending::AsyncQuestion {
                text: question,
                overlapping,
                ..
            },
            Decision::Answer { text },
        ) = (pending, action)
        {
            check_text(text)?;
            // turn/steer has no question ID. Quote the selected question when
            // several were open, including the last one left to answer.
            let input = if *overlapping {
                format!(
                    "In reply to your question\n> {}\n\n{text}",
                    question.replace('\n', "\n> ")
                )
            } else {
                text.clone()
            };
            // An async message has no outstanding server RPC. Steer only the
            // turn that asked, and keep the question open on rejection.
            Ok(Outgoing::Steer(json!({
                "threadId": self.thread, "expectedTurnId": self.turn,
                "input": [text_input(input)]
            })))
        } else {
            pending.response(action).map(Outgoing::Response)
        }
    }

    pub fn resolve(&mut self, id: RequestId, reply: Option<Decision>) -> Option<ProviderEvent> {
        if reply.is_none() && matches!(self.pending.get(&id), Some(Pending::AsyncQuestion { .. })) {
            return None;
        }
        self.pending.remove(&id)?;
        self.resolved.insert(id.clone());
        Some(ProviderEvent::RequestResolved { id, reply })
    }

    pub fn translate(&mut self, message: Message) -> Result<Option<Incoming>> {
        let Message { method, params, id } = message;
        if let Some(id) = id {
            if params["threadId"]
                .as_str()
                .is_some_and(|v| v != self.thread)
                || params["turnId"].as_str().is_some_and(|v| v != self.turn)
            {
                return Ok(Some(Incoming::Reject {
                    id,
                    code: -32602,
                    reason: "request belongs to another Codex thread or turn".into(),
                    on_current_turn: false,
                }));
            }
            let reply =
                self.request(&id, &method, &params)
                    .unwrap_or_else(|error| Incoming::Reject {
                        id,
                        code: -32602,
                        reason: format!("{method}: {error:#}"),
                        on_current_turn: true,
                    });
            return Ok(Some(reply));
        }
        if params["threadId"] != self.thread {
            return Ok(None);
        }
        let event = match method.as_str() {
            "thread/settings/updated" => Some(settings(&params["threadSettings"], "effort")?),
            "serverRequest/resolved" => {
                self.resolve(serde_json::from_value(params["requestId"].clone())?, None)
            }
            "turn/completed" if params["turn"]["id"] == self.turn => {
                let turn = &params["turn"];
                let error = turn
                    .get("error")
                    .filter(|v| !v.is_null())
                    .cloned()
                    .or(self.last_error.take());
                let outcome = match field(turn, "status")? {
                    "completed" => ProviderEvent::Completed,
                    "failed" => ProviderEvent::Failed {
                        error: error.unwrap_or(Value::Null),
                    },
                    "interrupted" => ProviderEvent::Interrupted {
                        reason: error.and_then(|e| e["message"].as_str().map(str::to_owned)),
                    },
                    status => bail!("unexpected completed Codex turn status {status}"),
                };
                let mut remaining = Vec::new();
                if let Some(items) = turn["items"].as_array() {
                    for item in items {
                        if let Some(event) = self.completed_message(item)? {
                            remaining.push(event);
                        }
                    }
                }
                return Ok(Some(Incoming::Finished { remaining, outcome }));
            }
            _ if params["turnId"] != self.turn => None,
            "item/agentMessage/delta" | "item/plan/delta" => self
                .message_text(field(&params, "itemId")?, field(&params, "delta")?, false)
                .map(|text| ProviderEvent::TextDelta { text }),
            "thread/tokenUsage/updated" => {
                let usage = &params["tokenUsage"];
                // 'total' is cumulative billing. 'last' measures the occupied context.
                let used = match usage.get("last") {
                    Some(Value::Null) => Some(None),
                    Some(last) => reading(last, "totalTokens")?,
                    None => None,
                };
                Some(ProviderEvent::Readings(ReadingUpdate {
                    context_used: used,
                    context_limit: reading(usage, "modelContextWindow")?,
                    ..ReadingUpdate::default()
                }))
            }
            "model/rerouted" => Some(ProviderEvent::Readings(ReadingUpdate {
                model: reading(&params, "toModel")?,
                ..ReadingUpdate::default()
            })),
            "item/started" if params["item"]["type"] == "contextCompaction" => {
                let id = field(&params["item"], "id")?;
                if self.active_compaction.as_deref() == Some(id)
                    || self.completed_compactions.contains(id)
                {
                    return Ok(None);
                }
                self.active_compaction = Some(id.into());
                return Ok(Some(Incoming::CompactionStarted));
            }
            "item/started" | "item/completed" => {
                self.item(&params["item"], method == "item/completed")?
            }
            "thread/compacted" if self.active_compaction.is_some() => {
                self.finish_compaction("completed")
            }
            "thread/compacted" if self.completed_compactions.is_empty() => Some(clear_occupancy()),
            "error" => {
                let error = &params["error"];
                if params["willRetry"] == false {
                    self.last_error = Some(error.clone());
                }
                let message = field(error, "message")?;
                let text = if params["willRetry"] == true && self.active_compaction.is_some() {
                    format!("{COMPACTING} · {message}")
                } else {
                    message.into()
                };
                Some(ProviderEvent::Activity { text })
            }
            _ => None,
        };
        Ok(event.map(Incoming::Event))
    }

    // Both completion notifications can arrive after a fresh token reading.
    // Only the first notification for a compaction should clear occupancy.
    fn finish_compaction(&mut self, status: &str) -> Option<ProviderEvent> {
        self.completed_compactions
            .insert(self.active_compaction.take()?);
        Some(ProviderEvent::Activity {
            text: format!("Context compaction ({status})"),
        })
    }

    fn message_text(&mut self, id: &str, text: &str, completed: bool) -> Option<String> {
        let prefix = self
            .messages
            .entry(id.into())
            .or_insert_with(|| Some(String::new()));
        let mut new_paragraph = self
            .last_text_item
            .as_deref()
            .is_some_and(|last| last != id);
        let fragment = if completed {
            let streamed = prefix.take()?;
            match text.strip_prefix(&streamed) {
                Some(tail) => tail,
                None => {
                    // Preserve the partial stream and the provider's corrected final text.
                    new_paragraph = true;
                    text
                }
            }
        } else {
            prefix.as_mut()?.push_str(text);
            text
        };
        if fragment.is_empty() {
            return None;
        }
        self.last_text_item = Some(id.into());
        Some(if new_paragraph {
            format!("\n\n{fragment}")
        } else {
            fragment.to_owned()
        })
    }

    fn completed_agent_message(&mut self, item: &Value) -> Result<Option<ProviderEvent>> {
        let id = field(item, "id")?;
        if matches!(self.messages.get(id), Some(None)) {
            return Ok(None);
        }
        if let Some((questions, text)) = async_question(item) {
            let request_id = RequestId::Text(format!("codex-async/{id}"));
            ensure!(
                !self.pending.contains_key(&request_id) && !self.resolved.contains(&request_id),
                "conflicting Codex request ID"
            );
            let mut overlapping = false;
            for pending in self.pending.values_mut() {
                if let Pending::AsyncQuestion {
                    overlapping: other, ..
                } = pending
                {
                    *other = true;
                    overlapping = true;
                }
            }
            self.pending.insert(
                request_id.clone(),
                Pending::AsyncQuestion {
                    text: text.clone(),
                    overlapping,
                    questions,
                },
            );
            let delta = self.message_text(id, &text, true).unwrap_or_default();
            return Ok(Some(ProviderEvent::AsyncQuestion {
                id: request_id,
                text,
                delta,
            }));
        }
        let text = field(item, "text")?;
        if let Some(turn) = &self.legacy_peer_turn {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Envelope {
                orbmux_send_peer: String,
                message: crate::model::DirectedMessage,
            }
            if item["phase"] != "commentary" {
                self.legacy_peer_message = serde_json::from_str::<Envelope>(text)
                    .ok()
                    .filter(|e| &e.orbmux_send_peer == turn)
                    .map(|e| (id.into(), e.message));
            }
        }
        Ok(self
            .message_text(id, text, true)
            .map(|text| ProviderEvent::TextDelta { text }))
    }

    fn completed_message(&mut self, item: &Value) -> Result<Option<ProviderEvent>> {
        let text = match item["type"].as_str() {
            Some("agentMessage") => return self.completed_agent_message(item),
            Some("plan") => field(item, "text")?,
            Some("exitedReviewMode") => field(item, "review")?,
            _ => return Ok(None),
        };
        Ok(self
            .message_text(field(item, "id")?, text, true)
            .map(|text| ProviderEvent::TextDelta { text }))
    }

    pub fn final_peer_message(&mut self) -> Option<ProviderEvent> {
        let (id, message) = self.legacy_peer_message.take()?;
        (Some(&id) == self.last_text_item.as_ref()).then(|| ProviderEvent::PeerMessage {
            key: format!("final/{id}"),
            message,
        })
    }

    fn item(&mut self, item: &Value, completed: bool) -> Result<Option<ProviderEvent>> {
        let kind = field(item, "type")?;
        let status = if completed {
            item["status"].as_str().unwrap_or("completed")
        } else {
            "started"
        };
        let detail = match kind {
            "agentMessage" | "plan" | "exitedReviewMode" if completed => {
                return self.completed_message(item);
            }
            "commandExecution" => field(item, "command")?,
            "fileChange" => "File changes",
            "mcpToolCall" | "dynamicToolCall" => field(item, "tool")?,
            "contextCompaction" if completed => {
                let id = field(item, "id")?;
                if self.active_compaction.as_deref() == Some(id) {
                    return Ok(self.finish_compaction(status));
                }
                // Some servers only send the completed item.
                return Ok(self
                    .completed_compactions
                    .insert(id.into())
                    .then(clear_occupancy));
            }
            _ => return Ok(None),
        };
        if kind == "commandExecution" {
            return Ok(Some(ProviderEvent::Activity {
                text: format!("Shell command ({status})\n{detail}"),
            }));
        }
        Ok(Some(ProviderEvent::Activity {
            text: format!("{detail} ({status})"),
        }))
    }
}

pub(super) const COMPACTING: &str = "Compacting context";

pub(super) fn clear_occupancy() -> ProviderEvent {
    ProviderEvent::Readings(ReadingUpdate {
        context_used: Some(None),
        context_percent: Some(None),
        ..ReadingUpdate::default()
    })
}
