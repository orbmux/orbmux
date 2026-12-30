//! A viewing client's thread reader and inline composer.
use super::answers::Answers;
use super::layout::{
    Theme, clip, edges, fields, gutter, inline, inset, muted, padded, paint, prompt_band, wrap,
};
use crate::model::{
    Readings, ThreadSummary,
    lifecycle::{PendingRequest, RequestKind, Status},
    review::Finding,
};
use std::{borrow::Cow, collections::HashSet};
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

pub(super) const COMMAND_HINT: &str =
    "↑/↓ choose | Tab complete | Enter select | Ctrl+R refresh | Esc cancel";

/// Rows above and below the mandatory, expanding host transcript.
#[derive(Clone, Default)]
pub struct ReaderLayout {
    pub above: Vec<Region>,
    pub below: Vec<Region>,
}

#[derive(Clone)]
pub enum Region {
    Header,
    Divider,
    Text(String),
    Status,
}

/// A composer can arrange decorations and host hints around exactly one
/// private editor. No part of the layout carries the document or its cursor.
#[derive(Clone)]
pub struct ComposerLayout {
    pub rows: Vec<ComposerRow>,
    pub vim: bool,
}

impl Default for ComposerLayout {
    fn default() -> Self {
        Self {
            rows: vec![ComposerRow::Editor, ComposerRow::Controls],
            vim: false,
        }
    }
}

#[derive(Clone)]
pub enum ComposerRow {
    Editor,
    Controls,
    Text(String),
    Control(&'static str),
}

impl ComposerLayout {
    /// Resolve standard hints in the host, leaving room for at least one
    /// caret row. The mode stays visible even in a layout without controls.
    pub fn surround(
        &self,
        controls: &[String],
        mode: Option<&str>,
        width: usize,
        budget: usize,
        provider: bool,
    ) -> (Vec<String>, Vec<String>) {
        let mut above = Vec::new();
        let mut below = Vec::new();
        let mode = mode.filter(|_| self.vim);
        let mut remaining = budget;
        if let Some(mode) = mode
            && remaining > 0
        {
            below.push(muted(&clip(
                match mode {
                    "INSERT" => "INSERT · Enter newline · Esc normal",
                    "VISUAL" => "VISUAL · Esc normal",
                    _ => "NORMAL · i insert",
                },
                width,
            )));
            remaining -= 1;
        }
        let mut before = true;
        for row in &self.rows {
            if remaining == 0 {
                break;
            }
            let lines = if before { &mut above } else { &mut below };
            match row {
                ComposerRow::Editor => before = false,
                ComposerRow::Controls => {
                    let count = remaining.min(controls.len());
                    lines.extend_from_slice(&controls[..count]);
                    remaining -= count;
                }
                ComposerRow::Text(text) => {
                    lines.push(clip(text, width));
                    remaining -= 1;
                }
                ComposerRow::Control(key) => {
                    let label = match *key {
                        "send" if mode.is_none() || mode == Some("NORMAL") => "Enter send",
                        "draft" => "F5 draft",
                        "provider" if provider => "F2 provider",
                        "commands" => "Ctrl+O commands",
                        "external" => "Ctrl+G editor",
                        "close" if mode.is_none() || mode == Some("NORMAL") => "Esc keep",
                        _ => continue,
                    };
                    lines.push(muted(&clip(label, width)));
                    remaining -= 1;
                }
            }
        }
        (above, below)
    }
}

/// Entries are in display order. A streaming provider can extend the last agent entry.
pub enum Entry {
    User(String),
    Draft(String),
    Labeled(String, String),
    Notice(String),
    Agent(String),
    Tool {
        summary: String,
        output: String,
    },
    Request(PendingRequest),
    Result {
        id: Uuid,
        text: String,
        findings: Vec<Finding>,
    },
    Failed(String),
    Interrupted(String),
}

#[derive(Clone)]
pub enum Anchor {
    Latest,
    Offscreen,
    Request(PendingRequest),
    Review(Uuid),
}

pub struct ThreadFrame {
    pub lines: Vec<String>,
    /// Unused rows after the visible transcript and status, before the footer.
    padding: std::ops::Range<usize>,
    /// Zero-based terminal row and column, when composing.
    pub cursor: Option<(usize, usize)>,
    /// The action shown in this viewport, including its original request or result ID.
    pub anchor: Anchor,
    top: usize,
    max_top: usize,
    pub page_rows: usize,
    transcript: Option<Box<Transcript>>,
}

impl ThreadFrame {
    pub fn paint_padding(&mut self, width: usize, paint: impl FnOnce(&mut [String], usize)) {
        let margin = gutter(width);
        let lines = &mut self.lines[self.padding.clone()];
        paint(lines, width - 2 * margin);
        inset(lines, margin);
    }

    pub fn at_bottom(&self) -> bool {
        self.top == self.max_top
    }

    fn blocks(&self) -> &[Block] {
        self.transcript.as_ref().map_or(&[], |body| &body.blocks)
    }

    /// Prefer the activity group at the top of the reader, then the next group.
    pub fn nearest_tools(&self, entries: &[Entry]) -> Option<usize> {
        let blocks = self.blocks();
        let first = blocks
            .partition_point(|b| b.row <= self.top)
            .saturating_sub(1);
        blocks[first..]
            .iter()
            .chain(blocks[..first].iter().rev())
            .find(|b| matches!(entries.get(b.entry), Some(Entry::Tool { .. })))
            .map(|b| b.entry)
    }
}

/// First physical row of a transcript entry at the current pane width.
struct Block {
    entry: usize,
    row: usize,
}

#[derive(Default)]
enum Position {
    #[default]
    Open,
    At {
        entry: usize,
        line: usize,
    },
    Bottom,
}

/// New activity follows the thread setting unless a group was toggled individually.
#[derive(Clone, Default, PartialEq)]
struct ToolExpansion {
    default_open: bool,
    exceptions: HashSet<usize>,
}

/// Keep one view per thread and viewing client. New snapshots can reuse its draft and scroll.
#[derive(Default)]
pub struct ThreadView {
    pub answers: Vec<Answers>,
    pub composer: ComposerLayout,
    pub can_configure: bool,
    pub mode: Option<&'static str>,
    pub draft: Option<String>,
    pub draft_caret: Option<usize>,
    pub draft_selection: std::ops::Range<usize>,
    pub reply_parked: bool,
    pub selecting_command: bool,
    pub selecting_file: bool,
    pub first_prompt: bool,
    pub reply_key: Option<char>,
    pub question_position: Option<(usize, usize)>,
    position: Position,
    expansion: ToolExpansion,
}

impl ThreadView {
    pub fn answers_for(&self, summary: &ThreadSummary) -> Option<&Answers> {
        let request = summary.pending_request.as_ref()?;
        self.answers.iter().find(|a| a.request == *request)
    }

    fn answer_position(&self, summary: &ThreadSummary) -> Option<(usize, usize)> {
        self.answers_for(summary)
            .map(|a| a.position(self.draft.is_some()))
    }

    /// Deliberate scroll positions stay on their entry across stream edits.
    pub fn scroll_anchor(&self) -> Option<(usize, usize)> {
        match self.position {
            Position::At { entry, line } => Some((entry, line)),
            _ => None,
        }
    }

    pub fn remap(&mut self, moved: impl Fn(usize) -> Option<usize>) {
        if let Position::At { entry, .. } = &mut self.position
            && let Some(next) = moved(*entry)
        {
            *entry = next;
        }
        self.expansion.exceptions = self
            .expansion
            .exceptions
            .iter()
            .copied()
            .filter_map(moved)
            .collect();
    }

    /// Expand every group if any are closed, otherwise collapse them all.
    pub fn toggle_all_tools(&mut self, frame: &ThreadFrame) {
        if let Some(body) = &frame.transcript
            && body.has_tools
        {
            self.expansion.default_open = body.has_collapsed_tools;
            self.expansion.exceptions.clear();
        }
    }

    /// Toggle the run of consecutive tools starting at this transcript entry.
    pub fn toggle_tools(&mut self, first_entry: usize) {
        if !self.expansion.exceptions.insert(first_entry) {
            self.expansion.exceptions.remove(&first_entry);
        }
    }

    pub fn focus_attention(&mut self) {
        self.position = Position::Open;
    }

    pub fn request_arrived(&mut self) {
        // Keep a deliberate scroll into history, but following the tail
        // should behave like opening the reader at the new request.
        if matches!(self.position, Position::Bottom) {
            self.focus_attention();
        }
    }

    pub fn scroll_to_bottom(&mut self) {
        self.position = Position::Bottom;
    }

    pub fn scroll_by(&mut self, frame: &ThreadFrame, delta: isize) {
        let top = frame.top.saturating_add_signed(delta);
        let blocks = frame.blocks();
        if top >= frame.max_top {
            self.scroll_to_bottom();
        } else if let Some(b) = blocks[..blocks.partition_point(|b| b.row <= top)].last() {
            self.position = Position::At {
                entry: b.entry,
                line: top - b.row,
            };
        }
    }

    pub fn render(
        &self,
        summary: &ThreadSummary,
        entries: &[Entry],
        width: usize,
        height: usize,
        theme: Theme,
        keys: &[String],
    ) -> ThreadFrame {
        let body = (width > 0 && height > 0)
            .then(|| Box::new(self.transcript(summary, entries, width - 2 * gutter(width), theme)));
        self.viewport(summary, body, (width, height), theme, keys, None)
    }

    /// Only pass a previous frame from the same conversation snapshot. The
    /// composer and scrolling change the viewport without rewrapping history.
    pub fn render_cached(
        &self,
        summary: &ThreadSummary,
        entries: &[Entry],
        (width, height): (usize, usize),
        theme: Theme,
        keys: &[String],
        previous: Option<ThreadFrame>,
    ) -> ThreadFrame {
        self.render_layout(
            summary,
            entries,
            (width, height),
            theme,
            keys,
            (previous, None),
        )
    }

    pub fn render_layout(
        &self,
        summary: &ThreadSummary,
        entries: &[Entry],
        (width, height): (usize, usize),
        theme: Theme,
        keys: &[String],
        (previous, layout): (Option<ThreadFrame>, Option<&ReaderLayout>),
    ) -> ThreadFrame {
        if width > 0
            && height > 0
            && let Some(body) = previous.and_then(|frame| frame.transcript)
            && body.width == width - 2 * gutter(width)
            && body.theme == theme
            && body.expansion == self.expansion
            && body.question_position == self.question_position
            && body.answer_position == self.answer_position(summary)
        {
            return self.viewport(summary, Some(body), (width, height), theme, keys, layout);
        }
        if layout.is_none() {
            return self.render(summary, entries, width, height, theme, keys);
        }
        let body = (width > 0 && height > 0)
            .then(|| Box::new(self.transcript(summary, entries, width - 2 * gutter(width), theme)));
        self.viewport(summary, body, (width, height), theme, keys, layout)
    }

    fn viewport(
        &self,
        summary: &ThreadSummary,
        body: Option<Box<Transcript>>,
        (width, height): (usize, usize),
        theme: Theme,
        keys: &[String],
        layout: Option<&ReaderLayout>,
    ) -> ThreadFrame {
        let mut frame = ThreadFrame {
            lines: Vec::new(),
            padding: 0..0,
            cursor: None,
            anchor: Anchor::Latest,
            top: 0,
            max_top: 0,
            page_rows: 0,
            transcript: body,
        };
        let Some(transcript) = frame.transcript.as_deref() else {
            return frame;
        };
        let margin = gutter(width);
        let inner = width - 2 * margin;
        let mut name = inline(&summary.thread_name);
        if summary.archived {
            name.insert_str(0, "[Archived] ");
        }
        let scope = format!(" / {}", inline(&summary.session_name));
        let scoped = width >= 64
            && name.width() + scope.width() + summary.execution_host.width() + 2 <= inner;
        let title = if scoped {
            format!("{name}{scope}")
        } else {
            name.clone()
        };
        let (left, gap, host) = edges(&title, &summary.execution_host, inner);
        let label = if scoped {
            format!(
                "{}{}",
                paint(&name, theme.active_label.bold()),
                muted(&scope)
            )
        } else {
            paint(&left, theme.active_label.bold())
        };
        let title = format!("{}{label}{gap}{}", " ".repeat(margin), muted(&host));
        let default;
        let layout = match layout {
            Some(layout) => layout,
            None => {
                let mut above = vec![Region::Header];
                if height >= 17 {
                    above.push(Region::Divider);
                }
                default = ReaderLayout {
                    above,
                    below: vec![Region::Status],
                };
                &default
            }
        };
        let row = |region: &Region, anchor: &Anchor| match region {
            Region::Header => title.clone(),
            Region::Divider => muted(&"─".repeat(width)),
            Region::Text(text) => format!("{}{}", " ".repeat(margin), clip(text, inner)),
            Region::Status => {
                let status = match (anchor, &summary.pending_request) {
                    (Anchor::Offscreen, Some(request)) if request.kind == RequestKind::Question => {
                        let title = request.text.lines().next().unwrap_or_default();
                        clip(&format!("{} · {title}", summary.status.label()), inner)
                    }
                    _ => clip(summary.status.label(), inner),
                };
                format!("{}{}", " ".repeat(margin), paint(&status, theme.prompt))
            }
        };
        // Preserve the host question, choices and key hints even if the
        // provider asks for more decoration than this pane can hold.
        let reserve = match transcript.anchor {
            Anchor::Request(_) => 4,
            Anchor::Review(_) => 3,
            _ => 1,
        };
        let limit = if reserve > 1 {
            height.saturating_sub(reserve + 3)
        } else {
            height.saturating_sub(1)
        };
        let writing = self.draft_caret.is_some() && self.draft.is_some() && !self.reply_parked;
        // A custom reader may omit its header. While composing the host
        // always identifies the recipient, even when decorations are clipped.
        let mut header: Vec<_> = layout
            .above
            .iter()
            .filter(|r| !writing || !matches!(r, Region::Header))
            .take(if writing {
                limit.saturating_sub(1)
            } else {
                limit
            })
            .map(|r| row(r, &transcript.anchor))
            .collect();
        if writing && height >= 2 {
            header.insert(0, title.clone());
        }
        let (footer, cursor) = self.footer(
            summary,
            transcript,
            inner,
            height.saturating_sub(header.len()).max(1),
            theme,
            keys,
        );
        // Decorations yield to the host controls and a visible transcript row.
        let room = height
            .saturating_sub(footer.len() + reserve)
            .max(usize::from(writing && height >= 2));
        header.truncate(room);
        let below: Vec<_> = layout
            .below
            .iter()
            .filter(|r| {
                (!writing || !matches!(r, Region::Header))
                    && (!matches!(r, Region::Status)
                        || !matches!(transcript.anchor, Anchor::Review(_)))
            })
            .take(room - header.len())
            .collect();
        let mut available = height - header.len() - footer.len() - below.len();
        if height >= 22 && transcript.lines.len() < available {
            header.insert(0, String::new());
            available -= 1;
        }
        frame.page_rows = available;
        frame.max_top = transcript.lines.len().saturating_sub(available);
        frame.top = match self.position {
            Position::Open => {
                let top = transcript.anchor_row.unwrap_or(frame.max_top);
                transcript.selection.as_ref().map_or(top, |rows| {
                    rows.end.saturating_sub(available).clamp(top, rows.start)
                })
            }
            Position::At { entry, line } => transcript.row_of(entry, line),
            Position::Bottom => frame.max_top,
        }
        .min(frame.max_top);
        frame.anchor = if transcript.anchor_visible(frame.top, available) {
            transcript.anchor.clone()
        } else {
            Anchor::Offscreen
        };
        let header_rows = header.len();
        frame.lines = header;
        frame.lines.extend(
            transcript
                .lines
                .iter()
                .skip(frame.top)
                .take(available)
                .cloned(),
        );
        let footer_row = height - footer.len();
        let outcome_visible = transcript
            .outcome_row
            .is_some_and(|row| (frame.top..frame.top + available).contains(&row));
        inset(&mut frame.lines[header_rows..], margin);
        for (index, region) in below.iter().enumerate() {
            if matches!(region, Region::Status) {
                if outcome_visible {
                    continue;
                }
                if frame.lines.len() + below.len() - index < footer_row {
                    frame.lines.push(String::new());
                }
            }
            frame.lines.push(row(region, &frame.anchor));
        }
        frame.padding = frame.lines.len()..footer_row;
        frame.lines.resize(footer_row, String::new());
        frame.lines.extend(footer);
        inset(&mut frame.lines[footer_row..], margin);
        frame.cursor = cursor.map(|(row, col)| (footer_row + row, col + margin));
        frame
    }

    fn transcript(
        &self,
        s: &ThreadSummary,
        entries: &[Entry],
        width: usize,
        theme: Theme,
    ) -> Transcript {
        let mut body = Transcript {
            width,
            theme,
            expansion: self.expansion.clone(),
            question_position: self.question_position,
            answer_position: self.answer_position(s),
            selection: None,
            lines: Vec::new(),
            blocks: Vec::new(),
            anchor: Anchor::Latest,
            anchor_row: None,
            heading_rows: 1,
            outcome_row: None,
            has_tools: false,
            has_collapsed_tools: false,
            parked_draft: false,
        };
        let speaker = s
            .provider
            .as_deref()
            .map(inline)
            .unwrap_or_else(|| "Agent".into());
        let mut i = 0;
        while i < entries.len() {
            body.begin_entry(i);
            match &entries[i] {
                Entry::Draft(text) => {
                    body.parked_draft = true;
                    body.lines.extend(wrap("Parked draft", width));
                    body.lines.extend(wrap(text, width));
                }
                Entry::User(text) => {
                    if width < 4 {
                        body.lines.extend(wrap("You", width));
                        body.lines.extend(wrap(text, width));
                        i += 1;
                        continue;
                    }
                    let bar = paint("│", theme.prompt);
                    let content_width = width - 2;
                    let fill =
                        |line: &str, style| paint(&padded(&format!(" {line}"), width - 1), style);
                    body.lines
                        .push(format!("{bar}{}", fill("You", theme.surface.bold())));
                    for line in wrap(text, content_width) {
                        body.lines
                            .push(format!("{bar}{}", fill(&line, theme.surface)));
                    }
                }
                Entry::Labeled(label, text) => {
                    body.lines
                        .extend(wrap(label, width).iter().map(|l| muted(l)));
                    body.lines.extend(wrap(text, width));
                }
                Entry::Notice(text) => {
                    body.lines
                        .extend(wrap(text, width).iter().map(|l| muted(l)));
                }
                Entry::Agent(text) => {
                    body.lines
                        .push(paint(&clip(&speaker, width), theme.prompt.bold()));
                    body.lines.extend(wrap(text, width.min(82)));
                }
                Entry::Tool { .. } => {
                    let count = entries[i..]
                        .iter()
                        .take_while(|e| matches!(e, Entry::Tool { .. }))
                        .count();
                    let expanded =
                        self.expansion.default_open != self.expansion.exceptions.contains(&i);
                    body.has_tools = true;
                    body.has_collapsed_tools |= !expanded;
                    let rows = tools(
                        &entries[i..i + count],
                        expanded,
                        width.saturating_sub(2).max(1),
                    );
                    body.lines.extend(
                        rows.iter()
                            .map(|line| muted(&clip(&format!("│ {line}"), width))),
                    );
                    i += count;
                    continue;
                }
                Entry::Request(request) => {
                    let current = s.pending_request.as_ref().filter(|r| {
                        r.turn_id == request.turn_id && r.id == request.id && r.kind == request.kind
                    });
                    if let Some(r) = current {
                        self.pending(&mut body, s, r);
                    } else {
                        let (rows, _) =
                            request_lines(request, false, None, &s.execution_host, width);
                        body.lines.extend(rows);
                    }
                }
                Entry::Result { id, text, findings } => {
                    let review = s.pending_request.is_none()
                        && s.status == Status::ReadyForReview
                        && s.result_id == Some(*id);
                    if review {
                        body.focus(Anchor::Review(*id));
                    }
                    body.lines
                        .push(paint(&clip("Result", width), theme.active_label.bold()));
                    body.lines.extend(wrap(text, width));
                    for finding in findings {
                        let report = &finding.report;
                        body.lines.push(String::new());
                        body.lines.extend(wrap(
                            &format!(
                                "{} · {} · {}",
                                report.outcome.label(),
                                report.name,
                                finding.reviewer
                            ),
                            width,
                        ));
                        body.lines.extend(wrap(&report.text, width));
                    }
                    if review {
                        body.lines
                            .extend(wrap(&format!("{}  [Accept]", s.status.label()), width));
                    }
                }
                Entry::Failed(reason) | Entry::Interrupted(reason) => {
                    let status = if matches!(entries[i], Entry::Failed(_)) {
                        Status::Failed
                    } else {
                        Status::Interrupted
                    };
                    if status == s.status {
                        body.outcome_row = Some(body.lines.len());
                    }
                    body.lines
                        .push(paint(&clip(status.label(), width), theme.prompt.bold()));
                    if !reason.is_empty() {
                        body.lines.extend(wrap(reason, width));
                    }
                }
            }
            i += 1;
        }
        if let Some(pending) = &s.pending_request
            && body.anchor_row.is_none()
        {
            body.begin_entry(entries.len());
            self.pending(&mut body, s, pending);
        } else if ((entries.is_empty() && s.status != Status::Working)
            || (s.status == Status::Failed && !matches!(entries.last(), Some(Entry::Failed(_))))
            || (s.status == Status::Interrupted
                && !matches!(entries.last(), Some(Entry::Interrupted(_)))))
            && let Some(activity) = &s.activity
        {
            body.begin_entry(entries.len());
            body.lines.extend(wrap(activity, width));
        }
        body
    }

    fn pending(&self, body: &mut Transcript, summary: &ThreadSummary, request: &PendingRequest) {
        body.focus(Anchor::Request(request.clone()));
        if let Some(answers) = self.answers_for(summary) {
            body.selection = Some(answers.render(
                &mut body.lines,
                &summary.execution_host,
                self.question_position,
                body.width,
                body.theme,
                self.draft.is_some(),
            ));
        } else {
            let (rows, heading) = request_lines(
                request,
                true,
                self.question_position,
                &summary.execution_host,
                body.width,
            );
            body.heading_rows = heading;
            body.lines.extend(rows);
        }
    }

    fn footer(
        &self,
        s: &ThreadSummary,
        body: &Transcript,
        width: usize,
        height: usize,
        theme: Theme,
        keys: &[String],
    ) -> (Vec<String>, Option<(usize, usize)>) {
        let writing = self.draft.is_some() && !self.reply_parked;
        if self.selecting_file
            && let (Some(text), Some(caret)) = (&self.draft, self.draft_caret)
        {
            return super::layout::prompt_band_selected(
                text,
                caret,
                self.draft_selection.clone(),
                width,
                height.saturating_sub(4).max(1),
                theme,
            );
        }
        let (prompt, hint): (Cow<'_, str>, _) = match (self.draft.as_deref(), &body.anchor) {
            (Some(text), _) if self.selecting_command => (text.into(), COMMAND_HINT),
            (Some(text), _) if self.reply_parked => {
                (text.into(), "i edit | Local draft | Enter send")
            }
            (Some(text), _) if matches!(self.mode, Some("INSERT" | "VISUAL")) => {
                (text.into(), "F5 draft")
            }
            (Some(text), _) if self.answers_for(s).is_some_and(|a| !a.last()) => {
                (text.into(), "Enter next | F5 draft | Esc keep")
            }
            (Some(text), _) => (text.into(), "Enter send | F5 draft | Esc keep"),
            (_, Anchor::Request(r)) if r.kind == RequestKind::Approval => {
                let hint = match (r.approval_choices.allow, r.approval_choices.decline) {
                    (true, true) => "1 allow once | 2 decline",
                    (true, false) => "1 allow once",
                    (false, true) => "2 decline",
                    (false, false) => "No supported choices",
                };
                ("Answer the request above".into(), hint)
            }
            (_, Anchor::Request(_)) => ("Answer the question…".into(), "i or Enter to answer"),
            _ if body.parked_draft => ("Saved draft".into(), "Enter send draft"),
            _ if s.status == Status::Parked => ("Write a prompt…".into(), "i compose"),
            _ => {
                let activity = s
                    .activity
                    .as_deref()
                    .filter(|_| s.status == Status::Working);
                let prompt = activity.map(activity_label).unwrap_or_else(|| {
                    format!(
                        "Reply to {}…",
                        inline(s.provider.as_deref().unwrap_or("agent"))
                    )
                });
                let hint = if s.status == Status::TurnFinished {
                    "i or Enter to reply"
                } else {
                    "i reply"
                };
                (prompt.into(), hint)
            }
        };
        let hint = match (self.reply_key, hint.strip_prefix("i ")) {
            (Some(key), Some(action)) => format!("{key} {action}"),
            _ => hint.into(),
        };
        let mut hints = vec![hint];
        if self.draft.is_none()
            && let Some(answers) = self.answers_for(s)
        {
            let action = if answers.choice().is_none() {
                "write"
            } else if answers.last() {
                "send"
            } else {
                "next"
            };
            let reply = self.reply_key.unwrap_or('i');
            let movement = if matches!(reply, 'j' | 'k') {
                "↑/↓"
            } else {
                "j/k"
            };
            hints = vec![
                format!("{movement} choose"),
                format!("Enter {action}"),
                format!("{reply} answer"),
            ];
        }
        if writing {
            hints.push("Ctrl+G editor".into());
            hints.push("Ctrl+O commands".into());
        }
        if matches!(body.anchor, Anchor::Review(_)) && self.draft.is_none() && !body.parked_draft {
            hints.push("Enter accept".into());
        }
        if body.has_tools && !writing {
            hints.push(if body.has_collapsed_tools {
                "o expand all".into()
            } else {
                "o collapse all".into()
            });
        }
        hints.extend_from_slice(keys);
        let mut tail = if s.status == Status::Parked && s.readings == Readings::default() {
            Vec::new()
        } else {
            readings(&s.readings, width, theme)
        };
        let mut hints = fields(hints, width);
        let request = matches!(body.anchor, Anchor::Request(_));
        // Give answer rows (including free text) priority over secondary hints.
        let reserve = if body.selection.is_some()
            && !writing
            && let Some(rows) = body.anchor_rows()
        {
            rows.len() + 1
        } else if request {
            5
        } else {
            4
        };
        if request {
            let key_rows = height.saturating_sub(reserve + 1).max(1);
            if tail.len() + hints.len() > key_rows {
                tail.clear();
            }
            hints.truncate(key_rows);
        }
        tail.extend(hints.iter().map(|line| muted(line)));
        // Give short panes to the exchange first. Long drafts scroll inside
        // their band, leaving space for the last reply and the turn status.
        let (mut footer, below) = if writing && self.draft_caret.is_some() {
            if self.selecting_command {
                (vec![], tail)
            } else {
                self.composer.surround(
                    &tail,
                    self.mode,
                    width,
                    height.saturating_sub(if request { reserve } else { 1 }),
                    self.can_configure,
                )
            }
        } else {
            (vec![], tail)
        };
        let room = height
            .saturating_sub(footer.len() + below.len() + reserve)
            .max(1);
        let (band, cursor) = if writing && let Some(byte) = self.draft_caret {
            super::layout::prompt_band_selected(
                &prompt,
                byte,
                self.draft_selection.clone(),
                width,
                room,
                theme,
            )
        } else {
            prompt_band(&prompt, writing, width, room, theme)
        };
        let cursor = cursor.map(|(row, col)| (row + footer.len(), col));
        footer.extend(band);
        footer.extend(below);
        footer.truncate(height);
        (footer, cursor)
    }
}

struct Transcript {
    width: usize,
    theme: Theme,
    expansion: ToolExpansion,
    question_position: Option<(usize, usize)>,
    answer_position: Option<(usize, usize)>,
    selection: Option<std::ops::Range<usize>>,
    lines: Vec<String>,
    blocks: Vec<Block>,
    anchor: Anchor,
    anchor_row: Option<usize>,
    heading_rows: usize,
    outcome_row: Option<usize>,
    has_tools: bool,
    has_collapsed_tools: bool,
    parked_draft: bool,
}

impl Transcript {
    fn begin_entry(&mut self, entry: usize) {
        self.blocks.push(Block {
            entry,
            row: self.lines.len(),
        });
        if !self.lines.is_empty() {
            self.lines.push(String::new());
        }
    }

    fn row_of(&self, entry: usize, line: usize) -> usize {
        let next = self.blocks.partition_point(|b| b.entry <= entry);
        let Some(block) = self.blocks[..next].last() else {
            return 0;
        };
        let end = self.blocks.get(next).map_or(self.lines.len(), |b| b.row);
        (block.row + line).min(end.saturating_sub(1))
    }

    fn anchor_rows(&self) -> Option<std::ops::Range<usize>> {
        let start = self.anchor_row?;
        let next = self.blocks.partition_point(|b| b.row <= start);
        let end = self.blocks.get(next).map_or(self.lines.len(), |b| b.row);
        Some(start..end)
    }

    fn anchor_visible(&self, top: usize, available: usize) -> bool {
        if let Some(rows) = &self.selection {
            return (top..top + available).contains(&rows.start);
        }
        self.anchor_rows().is_none_or(|rows| {
            available > 0 && rows.start + self.heading_rows < top + available && top < rows.end
        })
    }

    fn focus(&mut self, anchor: Anchor) {
        self.anchor_row = Some(self.lines.len());
        self.anchor = anchor;
    }
}

fn request_lines(
    request: &PendingRequest,
    current: bool,
    position: Option<(usize, usize)>,
    host: &str,
    width: usize,
) -> (Vec<String>, usize) {
    let label = match (request.kind, current, position) {
        (RequestKind::Question, true, Some((i, n))) if n > 1 => format!("→ Question {i}/{n}"),
        (RequestKind::Question, true, _) => "→ Question".into(),
        (RequestKind::Question, false, _) => "Question".into(),
        (RequestKind::Approval, _, _) => "Permission requested".into(),
    };
    let mut lines: Vec<_> = wrap(&format!("{label} on {}", inline(host)), width)
        .iter()
        .map(|line| paint(line, clap::builder::styling::Style::new().bold()))
        .collect();
    let heading = lines.len();
    let text = command_prompt(request).unwrap_or_else(|| request.text.clone());
    lines.extend(wrap(&text, width));
    if current && request.kind == RequestKind::Approval {
        let choices = request.approval_choices;
        let labels = [
            choices.allow.then(|| "1 Allow once".into()),
            choices.decline.then(|| "2 Decline".into()),
        ];
        lines.extend(fields(labels.into_iter().flatten(), width));
    }
    (lines, heading)
}

/// Render the simple Codex command envelope as the question, reason, command
/// and directory. Richer permission requests retain their complete payload.
fn command_prompt(request: &PendingRequest) -> Option<String> {
    if request.kind != RequestKind::Approval {
        return None;
    }
    let json = request.text.strip_prefix("Allow this command?\n")?;
    let mut params: serde_json::Map<String, serde_json::Value> = serde_json::from_str(json).ok()?;
    let command = params.remove("command")?;
    let mut lines = vec!["Allow this command?"];
    let reason = params.remove("reason").unwrap_or_default();
    if !reason.is_null() {
        lines.push(reason.as_str()?);
    }
    lines.push(command.as_str()?);
    let cwd = params.remove("cwd").unwrap_or_default();
    let mut text = lines.join("\n");
    if !cwd.is_null() {
        text.push_str(&format!("\nDirectory: {}", cwd.as_str()?));
    }
    params.remove("itemId");
    params.is_empty().then_some(text)
}

// Older daemons recorded the whole shell invocation as the activity label.
// Keep it available in expanded details without filling the reply prompt.
fn activity_label(text: &str) -> String {
    if let Some((program, args)) = text.split_once(' ')
        && matches!(
            program.rsplit('/').next(),
            Some("zsh" | "bash" | "sh" | "fish")
        )
        && (args.starts_with("-lc ") || args.starts_with("-c "))
        && let Some((_, status)) = args.rsplit_once(" (")
        && matches!(status, "started)" | "completed)" | "failed)" | "declined)")
    {
        return format!("Shell command ({status}");
    }
    inline(text)
}

fn tools(group: &[Entry], expanded: bool, width: usize) -> Vec<String> {
    let count = group.len();
    let arrow = if expanded { '▾' } else { '▸' };
    let noun = if count == 1 { "action" } else { "actions" };
    let Some(Entry::Tool { summary, .. }) = group.last() else {
        unreachable!()
    };
    let summary = activity_label(summary);
    let mut lines = vec![clip(&format!("{arrow} {count} {noun} | {summary}"), width)];
    if expanded {
        let indent = if width >= 6 { 2 } else { 0 };
        for entry in group {
            if let Entry::Tool { summary, output } = entry {
                let mut details = wrap(summary, width - indent);
                if !output.is_empty() {
                    details.extend(wrap(output, width - indent));
                }
                inset(&mut details, indent);
                lines.extend(details);
            }
        }
    }
    lines
}

fn tokens(n: u64) -> String {
    if n >= 1_000 && n.is_multiple_of(1_000) {
        format!("{}k", n / 1_000)
    } else {
        n.to_string()
    }
}

fn readings(r: &Readings, width: usize, theme: Theme) -> Vec<String> {
    let model = inline(r.model.as_deref().unwrap_or("model —"));
    let effort = r
        .effort
        .as_ref()
        .map_or_else(|| "effort —".into(), |e| format!("{e} effort"));
    let mut identity = fields([model.clone(), effort], width);
    let used = r.context_used.map(tokens);
    let limit = r.context_limit.map(tokens);
    let mut context = match (&used, &limit) {
        (Some(used), Some(limit)) => format!("context {used} / {limit}"),
        (Some(used), None) => format!("context {used} tokens used / limit —"),
        (None, Some(limit)) => format!("context used — / {limit} token limit"),
        (None, None) => "context —".into(),
    };
    let percent = r
        .context_percent
        .or_else(|| {
            let limit = r.context_limit.filter(|&l| l > 0)?;
            Some(r.context_used? as f64 * 100.0 / limit as f64)
        })
        .filter(|p| p.is_finite());

    let mut metrics = Vec::new();
    if context.width() > width || (width < 26 && used.is_some() && limit.is_some()) {
        metrics.push("context".into());
        metrics.push(used.map_or_else(|| "used —".into(), |n| format!("{n} tokens used")));
        context = limit.map_or_else(|| "limit —".into(), |n| format!("{n} token limit"));
    }
    let mut meter = String::new();
    if let Some(percent) = percent {
        let reading = format!("({}% used)", (percent * 10.0).round() / 10.0);
        if context.width() + 1 + reading.width() <= width {
            context.push(' ');
            context.push_str(&reading);
            let cells = width.saturating_sub(context.width() + 1).min(6);
            if cells >= 3 {
                let filled = (percent.clamp(0.0, 100.0) * cells as f64 / 100.0).round() as usize;
                meter = format!("{}{}", "━".repeat(filled), "─".repeat(cells - filled));
                context = format!("{meter} {context}");
            }
        } else {
            metrics.push(context);
            context = reading;
        }
    }
    metrics.push(context);
    let mut metrics = fields(metrics, width);
    // Measure the plain fields before coloring the model and the meter.
    let same_line = width >= 60
        && identity.len() == 1
        && metrics.len() == 1
        && identity[0].width() + 3 + metrics[0].width() <= width;
    if let Some(first) = identity.first_mut()
        && first.starts_with(&model)
    {
        first.replace_range(..model.len(), &paint(&model, theme.prompt.bold()));
    }
    if !meter.is_empty() {
        for line in &mut metrics {
            if let Some(start) = line.find(&meter) {
                let filled = meter.trim_end_matches('─');
                let track = &meter[filled.len()..];
                let accent = if percent.is_some_and(|p| p >= 90.0) {
                    theme.prompt.bold()
                } else {
                    theme.prompt
                };
                line.replace_range(
                    start..start + meter.len(),
                    &format!("{}{}", paint(filled, accent), muted(track)),
                );
                break;
            }
        }
    }
    if same_line {
        identity[0].push_str(" | ");
        identity[0].push_str(&metrics[0]);
    } else {
        identity.extend(metrics);
    }
    identity
}
