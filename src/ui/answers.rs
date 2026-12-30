use super::layout::{Theme, inline, paint, wrap};
use crate::{
    model::{check_text, lifecycle::PendingRequest},
    questions::Question,
};
use anyhow::{Context, Result};
use std::{collections::BTreeMap, ops::Range};

/// One reader's progress through a single provider request.
pub struct Answers {
    pub request: PendingRequest,
    questions: Vec<Question>,
    completed: Vec<String>,
    selected: usize,
}

impl Answers {
    pub fn new(request: PendingRequest, questions: Vec<Question>) -> Option<Self> {
        if questions.is_empty() || (questions.len() == 1 && questions[0].options.is_empty()) {
            return None;
        }
        Some(Self {
            request,
            questions,
            completed: Vec::new(),
            selected: 0,
        })
    }

    pub fn current(&self) -> &Question {
        &self.questions[self.completed.len()]
    }

    pub fn last(&self) -> bool {
        self.completed.len() + 1 == self.questions.len()
    }

    pub fn position(&self, editing: bool) -> (usize, usize) {
        let row = if editing {
            self.current().options.len()
        } else {
            self.selected
        };
        (self.completed.len(), row)
    }

    pub fn move_by(&mut self, delta: isize) {
        // The last row opens the normal text composer.
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(self.current().options.len());
    }

    pub fn choice(&self) -> Option<&str> {
        self.current()
            .options
            .get(self.selected)
            .map(|o| o.label.as_str())
    }

    /// Keep intermediate answers local. Leave the final step intact on a failed send.
    pub fn answer(&mut self, text: String) -> Result<Option<String>> {
        check_text(&text)?;
        if !self.last() {
            self.completed.push(text);
            self.selected = 0;
            return Ok(None);
        }
        if self.questions.len() == 1 {
            return Ok(Some(text));
        }
        let pairs = self
            .questions
            .iter()
            .zip(self.completed.iter().chain([&text]));
        let reply = if self.current().id.is_some() {
            let mut answers = BTreeMap::new();
            for (q, a) in pairs {
                answers.insert(q.id.as_ref().context("missing question ID")?, a);
            }
            serde_json::to_string(&answers)?
        } else {
            pairs
                .map(|(q, a)| format!("{} {a}", q.title))
                .collect::<Vec<_>>()
                .join("\n")
        };
        Ok(Some(reply))
    }

    /// Return the selected rows so a short viewport can follow wrapped choices.
    pub fn render(
        &self,
        lines: &mut Vec<String>,
        host: &str,
        position: Option<(usize, usize)>,
        width: usize,
        theme: Theme,
        editing: bool,
    ) -> Range<usize> {
        let mut heading = match position {
            Some((i, n)) if n > 1 => format!("→ Question {i}/{n} on {}", inline(host)),
            _ => format!("→ Question on {}", inline(host)),
        };
        if self.questions.len() > 1 {
            heading.push_str(&format!(
                " · {}/{}",
                self.completed.len() + 1,
                self.questions.len()
            ));
        }
        lines.extend(
            wrap(&heading, width)
                .iter()
                .map(|line| paint(line, theme.active_label.bold())),
        );
        let q = self.current();
        if q.id.is_none() {
            // Async messages can include context before the rendered questions.
            for line in self.request.text.lines() {
                if !self.questions.iter().any(|q| {
                    line == q.title
                        || q.options
                            .iter()
                            .any(|o| line.strip_prefix("- ") == Some(o.label.as_str()))
                }) {
                    lines.extend(wrap(line, width));
                }
            }
        }
        let title = match &q.id {
            Some(id) => format!("[{id}] {}", q.title),
            None => q.title.clone(),
        };
        lines.extend(wrap(&title, width));
        let mut selection = 0..0;
        for i in 0..=q.options.len() {
            let selected = i == self.position(editing).1;
            let start = lines.len();
            let marker = if selected { "›" } else { "-" };
            let label = match q.options.get(i) {
                Some(option) if !option.description.is_empty() => {
                    format!("{}  {}", option.label, option.description)
                }
                Some(option) => option.label.clone(),
                None => "Write your own…".into(),
            };
            for line in wrap(&format!("{marker} {label}"), width) {
                lines.push(if selected {
                    paint(&line, theme.prompt.bold())
                } else {
                    line
                });
            }
            if selected {
                selection = start..lines.len();
            }
        }
        selection
    }
}
