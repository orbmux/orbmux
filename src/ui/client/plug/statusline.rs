use super::*;
use crate::plugins::runtime::StatusCounts;

// A pane can be resized or change workspaces without a new Lua registration.
// The formatter has its own revision so it never invalidates a command or picker.
#[derive(Default)]
pub(super) struct Statusline {
    counts: Option<StatusCounts>,
    width: usize,
    revision: u64,
    in_flight: Option<Route>,
    text: Option<String>,
}

impl Statusline {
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

impl Pane {
    pub fn statusline(&mut self, client: &Client, width: usize) -> Option<String> {
        self.registry.statusline.as_ref()?;
        let route = self.route();
        let text = self.statusline.render(route, width, |job| client.send(job));
        Some(clip(text, width))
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
