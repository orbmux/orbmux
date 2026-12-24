use super::*;
use crate::plugins::{
    config::{Segment, Styles, ViewStyle},
    runtime::StatusCounts,
};
use clap::builder::styling::Style;

// A pane can be resized or change workspaces without a new Lua registration.
// The formatter has its own revision so it never invalidates a command or picker.
#[derive(Default)]
pub(super) struct Statusline {
    counts: Option<StatusCounts>,
    width: usize,
    enabled_width: Option<usize>,
    revision: u64,
    in_flight: Option<Route>,
    text: Option<String>,
}

impl Statusline {
    pub(super) fn current(&self) -> Option<(StatusCounts, usize)> {
        Some((self.counts?, self.enabled_width?))
    }

    pub(super) fn install(&mut self, text: String) {
        self.width = self.enabled_width.unwrap_or_default();
        self.text = Some(text);
    }

    pub fn counts(&self) -> StatusCounts {
        self.counts.unwrap_or_default()
    }

    fn invalidate(&mut self) {
        self.revision += 1;
        self.text = None;
    }

    pub fn observe(&mut self, rows: &[Summary]) {
        let counts = StatusCounts::from_rows(rows);
        if self.counts.replace(counts) != Some(counts) {
            self.invalidate();
        }
    }

    pub fn clear(&mut self) {
        if self.counts.take().is_some() {
            self.invalidate();
        }
    }

    pub fn reload(&mut self) {
        // The worker can drop queued jobs from the previous generation.
        self.in_flight = None;
        self.invalidate();
    }

    fn render(
        &mut self,
        route: Route,
        width: usize,
        submit: impl FnOnce(Job) -> Result<()>,
    ) -> &str {
        if self.width != width {
            self.width = width;
            self.invalidate();
        }
        let route = Route {
            revision: self.revision,
            ..route
        };
        // Coalesce changes while Lua is busy. A full queue retries on the next frame.
        if let Some(counts) = self.counts
            && self.text.is_none()
            && self.in_flight.is_none()
            && submit(Job::Statusline(route, counts, width)).is_ok()
        {
            self.in_flight = Some(route);
        }
        self.text.as_deref().unwrap_or_default()
    }

    pub fn finish(&mut self, route: Route, result: Result<String, String>) {
        if self.in_flight != Some(route) {
            return;
        }
        self.in_flight = None;
        if self.revision == route.revision {
            self.text = Some(result.unwrap_or_else(|error| format!("Status line error · {error}")));
        }
    }
}

impl ViewStyle {
    pub(super) fn needs_counts(&self) -> bool {
        self.statusline.as_ref().is_some_and(|segments| {
            segments
                .iter()
                .any(|segment| matches!(segment, Segment::Count(_) | Segment::Formatter))
        })
    }

    pub(in crate::ui::client) fn theme(&self, mut theme: Theme) -> Theme {
        if theme.status_colors {
            if let Some(title) = self.highlights.get("Title") {
                theme.active_label = *title;
            }
            if let Some(accent) = self.highlights.get("Accent") {
                theme.prompt = *accent;
            }
        }
        theme
    }

    pub(in crate::ui::client) fn status_style(&self, theme: Theme) -> Option<Style> {
        if theme.status_colors {
            self.highlights.get("StatusLine").copied()
        } else {
            None
        }
    }
}

impl Pane {
    // Keep a cheap immutable snapshot while rendering mutates pane-local
    // state. This avoids copying every key and segment on each keystroke.
    pub(in crate::ui::client) fn styles(&self) -> std::sync::Arc<Styles> {
        self.registry.styles.clone()
    }

    pub(super) fn home_style<'a>(&self, styles: &'a Styles) -> Option<&'a ViewStyle> {
        match (&self.layout_name, &self.layout_window) {
            (Some(page), Some(name)) => styles.windows.get(&format!("{page}/{name}")),
            (_, name) => styles.home(name.as_deref()),
        }
    }

    pub(in crate::ui::client) fn screen_style<'a>(
        &self,
        styles: &'a Styles,
        screen: &Screen,
    ) -> Option<&'a ViewStyle> {
        match screen {
            Screen::Home if self.panels().is_some() => self.home_style(styles),
            Screen::New { picker: None, .. } => Some(&styles.composer),
            Screen::Thread(r)
                if r.command_output.is_none() && matches!(r.pilot_panel, PilotPanel::Closed) =>
            {
                if r.composer.is_some() && !r.view.reply_parked {
                    Some(&styles.composer)
                } else {
                    Some(&styles.reader)
                }
            }
            _ => None,
        }
    }

    // Only the existing formatter receives a callback, with this pane's
    // public counts and width. A literal-only line never schedules Lua work.
    pub(in crate::ui::client) fn statusline(
        &mut self,
        client: &Client,
        width: usize,
        style: &ViewStyle,
        legacy: bool,
    ) -> Option<String> {
        let segments = style.statusline.as_deref();
        let enabled = segments.map_or(legacy, |items| {
            items.iter().any(|s| matches!(s, Segment::Formatter))
        });
        let counts = self.statusline.counts();
        let route = self.route();
        self.statusline.enabled_width = (enabled && width > 0).then_some(width);
        let formatter = if enabled && self.registry.statusline.is_some() {
            Some(self.statusline.render(route, width, |job| client.send(job)))
        } else {
            None
        };
        let Some(segments) = segments else {
            return formatter.map(|s| clip(s, width));
        };
        if segments.is_empty() {
            return None;
        }
        let mut line = String::new();
        for segment in segments {
            match segment {
                Segment::Text(s) => line.push_str(s),
                Segment::Count(name) => {
                    line.push_str(&counts.get(name).expect("validated count").to_string())
                }
                Segment::Formatter => line.push_str(formatter.unwrap_or_default()),
            }
        }
        Some(clip(&line, width))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn submit(line: &mut Statusline, route: Route, width: usize) -> Option<Route> {
        let mut sent = None;
        line.render(route, width, |job| {
            let Job::Statusline(r, _, cells) = job else {
                panic!()
            };
            assert_eq!(cells, width);
            sent = Some(r);
            Ok(())
        });
        sent
    }

    #[test]
    fn statusline_coalesces_updates_and_rejects_stale_or_closed_pane_replies() {
        let mut pane = Pane::new();
        let route = pane.route();
        assert!(submit(&mut pane.statusline, route, 80).is_none());
        pane.observe(vec![]);
        let initial = submit(&mut pane.statusline, route, 80).unwrap();
        assert!(submit(&mut pane.statusline, route, 16).is_none());
        pane.statusline.finish(initial, Ok("too wide".into()));
        let narrow = submit(&mut pane.statusline, route, 16).unwrap();
        pane.observe(vec![Summary {
            status: "working".into(),
            online: true,
            ..Summary::default()
        }]);
        pane.statusline.finish(narrow, Err("outdated error".into()));
        let working = submit(&mut pane.statusline, route, 16).unwrap();
        pane.reset();
        pane.observe(vec![]);
        pane.statusline.finish(working, Ok("old workspace".into()));
        let empty = submit(&mut pane.statusline, route, 16).unwrap();
        assert_ne!(initial, empty);
        assert!(pane.statusline.text.is_none());
        let mut replacement = Pane::new();
        replacement.observe(vec![]);
        let next = replacement.route();
        let current = submit(&mut replacement.statusline, next, 80).unwrap();
        replacement
            .statusline
            .finish(initial, Ok("closed pane".into()));
        assert!(replacement.statusline.text.is_none());
        replacement.statusline.finish(current, Ok("current".into()));
        assert!(submit(&mut replacement.statusline, next, 80).is_none());
        assert_eq!(replacement.statusline.text.as_deref(), Some("current"));
    }

    #[test]
    fn statusline_retries_a_full_queue_but_caches_callback_errors_until_inputs_change() {
        let mut pane = Pane::new();
        pane.observe(vec![]);
        let first = pane.route();
        let line = &mut pane.statusline;
        line.render(first, 80, |_| anyhow::bail!("queue full"));
        let stale = submit(line, first, 80).unwrap();
        line.reload();
        let next = Route {
            generation: first.generation + 1,
            ..first
        };
        let new = submit(line, next, 80).unwrap();
        line.finish(stale, Ok("old generation".into()));
        assert!(line.text.is_none());
        line.finish(new, Err("failed".into()));
        assert!(submit(line, next, 80).is_none());
        assert!(line.text.as_deref().unwrap().contains("failed"));
        assert!(submit(line, next, 40).is_some());
    }
}
