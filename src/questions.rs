use serde::{Deserialize, Serialize};

/// The live question behind a request's human-readable transcript.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// Blocking Codex requests have IDs. Async messages take a plain-text reply.
    pub id: Option<String>,
    pub title: String,
    pub options: Vec<Choice>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}
