//! Session and execution-host panels.
use super::layout::{
    NUMBER_LABEL_WIDTH, Theme, age, clip, fields, highlight, inline, muted, numbered_label, padded,
    paint, shortcuts, wrap,
};
use crate::model::{
    ThreadSummary,
    lifecycle::{RequestKind, Status},
};
use clap::builder::styling::{Ansi256Color, AnsiColor, Style};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Panel<'a> {
    Session { host: &'a str, id: &'a str },
    Host(&'a str),
}

impl Panel<'_> {
    pub fn threads(self, summaries: &[ThreadSummary]) -> impl Iterator<Item = &ThreadSummary> {
        summaries.iter().filter(move |s| match self {
            Self::Session { host, id } => s.session_host == host && s.session_id == id,
            Self::Host(host) => s.execution_host == host,
        })
    }
}

/// Selection is an execution host and thread ID, independent of row order and display names.
#[derive(Clone, Copy, Default)]
pub struct ThreadFocus<'a> {
    pub selected: Option<(&'a str, &'a str)>,
    pub current: Option<(&'a str, &'a str)>,
}

pub(crate) fn status_style(status: Status, theme: Theme) -> Style {
    let style = match status {
        Status::Parked => Style::new().dimmed(),
        Status::Working => AnsiColor::Cyan.on_default(),
        Status::WaitingForYou => AnsiColor::Yellow.on_default().bold(),
        Status::TurnFinished => AnsiColor::BrightBlue.on_default(),
        Status::Failed => AnsiColor::Red.on_default().bold(),
        Status::Interrupted => Ansi256Color(208).on_default(), // Orange
        Status::ReadyForReview => AnsiColor::Magenta.on_default().bold(),
        Status::Done => AnsiColor::Green.on_default(),
    };
    if theme.status_colors {
        style
    } else {
        style.fg_color(None)
    }
}

// Styling resets after each span. Restore reverse video on both sides of the
// label, including the padding out to the edge of the selected row.
fn paint_status(line: &str, range: Range<usize>, base: Style, accent: Style) -> String {
    let before = &line[..range.start];
    let after = &line[range.end..];
    let label = &line[range];
    format!("{base}{before}{base:#}{accent}{label}{accent:#}{base}{after}{base:#}")
}

pub fn panel_rows<'a>(
    rows: impl Iterator<Item = (&'a ThreadSummary, usize)>,
    panel: Panel<'_>,
    focus: ThreadFocus<'_>,
    width: usize,
    now: u64,
    theme: Theme,
    offline: impl Fn(&str) -> Option<String>,
) -> (Vec<String>, Option<Range<usize>>) {
    RowSlots {
        width,
        activity: true,
        model: true,
        empty: "No threads",
    }
    .render(rows, panel, focus, now, theme, offline)
}

pub struct RowSlots<'a> {
    pub width: usize,
    pub activity: bool,
    pub model: bool,
    pub empty: &'a str,
}

impl RowSlots<'_> {
    pub fn render<'a>(
        &self,
        rows: impl Iterator<Item = (&'a ThreadSummary, usize)>,
        panel: Panel<'_>,
        focus: ThreadFocus<'_>,
        now: u64,
        theme: Theme,
        offline: impl Fn(&str) -> Option<String>,
    ) -> (Vec<String>, Option<Range<usize>>) {
        let width = self.width;
        if width == 0 {
            return (Vec::new(), None);
        }
        let mut rows = rows.peekable();
        let heading = match panel {
            Panel::Session { host, id } => {
                let name = rows.peek().map_or(id, |(s, _)| &s.session_name);
                format!("{host} / {name}")
            }
            Panel::Host(host) => format!("Host {host}"),
        };
        let mut lines = vec![paint(&clip(&heading, width), theme.active_label.dimmed())];
        if let Panel::Host(host) = panel
            && let Some(contact) = offline(host)
        {
            lines.extend(wrap(&contact, width));
        }
        if rows.peek().is_none() {
            lines.push(muted(&clip(&format!("  {}", self.empty), width)));
            return (lines, None);
        }

        // Use the same tab stops in every panel, even when the names in one are short.
        let indent = if width >= 40 || focus.current.is_some() {
            2.min(width)
        } else {
            0
        };
        let row_width = width - indent;
        let gap = if row_width < 60 { 1 } else { 2 };
        let status_width = Status::WaitingForYou.label().width();
        let time_width = "999d ago".width();
        let with_status = row_width.saturating_sub(gap + status_width);
        let with_time = with_status.saturating_sub(gap + time_width);
        // Let secondary fields wrap before reducing the title to a few characters.
        let name_width = if with_time >= NUMBER_LABEL_WIDTH + 14 {
            (NUMBER_LABEL_WIDTH + (row_width / 3).clamp(18, 48)).min(with_time)
        } else if with_status >= NUMBER_LABEL_WIDTH + 5 {
            with_status
        } else {
            row_width
        };
        let status_col = name_width + gap;
        let time_col = status_col + status_width + gap;
        let mut highlight_range = None;
        for (s, number) in rows {
            let status = s.status.label();
            let elapsed = s.activity_at.map(|at| age(at, now));
            let time = elapsed.as_deref().unwrap_or("—");
            let provider = inline(s.provider.as_deref().unwrap_or("—"));
            let provider_col = time_col + time_width.max(time.width()) + gap;
            let mut parts = Vec::new();
            let mut primary = clip(&numbered_label(number, &s.thread_name), name_width);
            // Record byte ranges during layout so matching words in titles or activity
            // never pick up the status color. A narrow pane can split the label itself.
            let mut status_ranges = Vec::new();
            if status_col + status.width() <= row_width {
                primary.push_str(&" ".repeat(status_col - primary.width()));
                let start = indent + primary.len();
                status_ranges.push(Some(start..start + status.len()));
                primary.push_str(status);
            } else {
                status_ranges.push(None);
                parts = wrap(status, row_width);
                status_ranges.extend(parts.iter().map(|part| Some(indent..indent + part.len())));
            }
            for (col, value) in [(time_col, time), (provider_col, &provider)] {
                if col + value.width() <= row_width {
                    primary.push_str(&" ".repeat(col - primary.width()));
                    primary.push_str(value);
                } else {
                    parts.push(value.to_owned());
                }
            }
            let provider_inline = parts.is_empty();
            match panel {
                Panel::Session { host, .. } if host != s.execution_host => {
                    parts.push(s.execution_host.clone());
                }
                Panel::Host(_) => parts.push(format!("{} / {}", s.session_host, s.session_name)),
                _ => {}
            }
            if let Panel::Session { .. } = panel
                && let Some(contact) = offline(&s.execution_host)
            {
                parts.push(contact);
            }
            if let Some(request) = &s.pending_request {
                let kind = match request.kind {
                    RequestKind::Question => "Question",
                    RequestKind::Approval => "Approval",
                };
                parts.push(clip(&format!("{kind} · {}", request.text), row_width));
            }
            if self.activity
                && let Some(activity) = &s.activity
                && activity != status
                && !s
                    .pending_request
                    .as_ref()
                    .is_some_and(|r| &r.text == activity)
            {
                // Keep a repair's stop reason, failed check and output visible on narrow panes.
                parts.extend(activity.lines().take(3).map(|line| clip(line, row_width)));
            }
            let mut details = fields(parts, row_width);
            let mut suffix = String::new();
            if provider_inline
                && let [detail] = details.as_slice()
                && primary.width() + 3 + detail.width() <= row_width
            {
                suffix = format!("   {detail}");
                details.clear();
            }
            // A model name is useful only if it doesn't push an update onto another line.
            if self.model
                && provider_inline
                && let Some(model) = s.readings.model.as_deref().map(inline)
                && !model.trim().is_empty()
                && model != provider
                && primary.width() + 3 + model.width() + suffix.width() <= row_width
            {
                primary.push_str(" · ");
                primary.push_str(&model);
            }
            primary.push_str(&suffix);
            let key = Some((s.execution_host.as_str(), s.thread_id.as_str()));
            let selected_row = focus.selected == key;
            let accent = status_style(s.status, theme);
            let start = lines.len();
            for (index, row) in std::iter::once(primary).chain(details).enumerate() {
                let margin = if index == 0 && focus.current == key {
                    "* "
                } else {
                    "  "
                };
                let line = format!("{}{row}", &margin[..indent]);
                let base = if index > 0 {
                    Style::new().dimmed()
                } else {
                    Style::new()
                };
                let range = status_ranges.get(index).cloned().flatten();
                lines.push(match (selected_row, range) {
                    (true, Some(range)) => paint_status(
                        &padded(&line, width),
                        range,
                        Style::new().invert(),
                        accent.invert(),
                    ),
                    (true, None) => highlight(&line, width),
                    (false, Some(range)) => paint_status(&line, range, base, accent),
                    (false, None) => paint(&line, base),
                });
            }
            if selected_row {
                highlight_range = Some(start..lines.len());
            }
        }
        (lines, highlight_range)
    }
}

/// Plain-text snapshot for the fixture harness.
#[allow(
    dead_code,
    reason = "The live dashboard also needs the selected row range."
)]
pub fn render(
    threads: &[ThreadSummary],
    panel: Panel<'_>,
    selected: Option<(&str, &str)>,
    width: usize,
    now: u64,
    theme: Theme,
) -> String {
    let (mut lines, _) = panel_rows(
        panel.threads(threads).zip(0..),
        panel,
        ThreadFocus {
            selected,
            current: None,
        },
        width,
        now,
        theme,
        |_| None,
    );
    if width != 0 && panel.threads(threads).next().is_some() {
        lines.extend(shortcuts(["Enter open".into(), "s sessions".into()], width));
    }
    lines.join("\n")
}
