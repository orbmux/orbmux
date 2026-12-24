//! Selection, scrolling and Lua requests belong to the open view, even
//! when two panes share the same fallback document.
use super::{Key, KeyEvent, Query, query};
use crate::plugins::runtime::{
    Route, Summary, dashboard,
    regions::{Input, Layout},
};
use anyhow::{Result, ensure};
use std::collections::VecDeque;

struct Pending {
    route: Route,
    moving: bool,
    reply: Option<Result<Layout, String>>,
}

#[derive(Default)]
pub(super) struct Regions {
    pub live: bool,
    // Only the committed query participates in redraws and movements.
    pub query: Option<String>,
    pub prompt: Option<Query>,
    pub opening: Option<super::reader::Opening>,
    current: bool,
    size: (usize, usize),
    revision: u64,
    pending: Option<Pending>,
    keys: VecDeque<char>,
    redraw: bool,
    layout: Option<Layout>,
    scroll: (usize, usize),
    pub error: Option<String>,
}

impl Regions {
    pub(super) fn reload_selection(&self) -> (bool, Option<String>) {
        (
            self.layout.is_none(),
            self.layout
                .as_ref()
                .filter(|layout| !layout.private_selection)
                .and_then(|layout| layout.selected.clone()),
        )
    }

    pub(super) fn install(&mut self, layout: Layout) {
        self.size = (layout.width, layout.height);
        self.layout = Some(layout);
        self.current = true;
        self.redraw = false;
    }

    pub fn suspend(&mut self) {
        self.pending = None;
        self.invalidate();
    }

    pub fn restore_view(&mut self, previous: &mut Self, same_document: bool) {
        let compatible = same_document
            && self.live == previous.live
            && self.query.is_some() == previous.query.is_some();
        if compatible {
            self.query = previous.query.take();
            self.prompt = previous.prompt.take();
            self.scroll = previous.scroll;
        }
        // Even a cleared selection needs a layout so a deferred first redraw
        // cannot implicitly select the first thread after replacement.
        if let Some(mut layout) = previous.layout.take() {
            if !compatible || layout.private_selection {
                layout.selected = None;
            }
            layout.action = None;
            layout.titles.clear();
            layout.regions.clear();
            layout.drawings.clear();
            self.layout = Some(layout);
        }
        self.invalidate();
    }

    pub fn new(live: bool, filter: bool) -> Self {
        Self {
            live,
            query: filter.then(String::new),
            ..Self::default()
        }
    }

    pub fn start_filter(&mut self) -> bool {
        let Some(text) = self.query.clone() else {
            return false;
        };
        self.cancel_movement();
        self.prompt = Some(Query {
            cursor: text.len(),
            text,
        });
        true
    }

    pub fn edit_filter(&mut self, event: KeyEvent) -> bool {
        let Some(prompt) = &mut self.prompt else {
            return false;
        };
        if query::cancel(event) {
            self.prompt = None;
        } else if event.code == Key::Enter && event.modifiers.is_empty() {
            let text = self.prompt.take().unwrap().text;
            if self.query.as_ref() != Some(&text) {
                self.query = Some(text);
                // A new filter selects the first match. Discard any old layout
                // and let the next draw coalesce outstanding refreshes.
                self.layout = None;
                self.scroll = (0, 0);
                self.invalidate();
            }
        } else {
            prompt.edit(event);
        }
        true
    }

    pub(super) fn take_action(&mut self) -> Option<dashboard::Request> {
        let action = self.layout.as_mut()?.action.take()?;
        (self.current && !self.pending() && self.prompt.is_none()).then_some(*action)
    }

    pub(super) fn invalidate(&mut self) {
        self.opening = None;
        self.keys.clear();
        self.current = false;
        self.redraw = true;
        self.error = None;
    }

    pub fn changed(&mut self, threads: &[Summary]) {
        if !self.live {
            return;
        }
        self.invalidate();
        // A thread can disappear and reappear while the reader covers the view.
        // Retiring it here prevents an old selection from silently returning.
        if let Some(layout) = &mut self.layout
            && let Some(id) = &layout.selected
            // Live canvases reserve '/' for host thread addresses. A reload
            // drops the old rectangles before the next draw can bind them.
            && id.contains('/')
            && !threads.iter().any(|s| s.address() == *id)
        {
            layout.selected = None;
        }
    }

    // A movement can already be in flight when the previous highlight is
    // painted. Publish that accepted highlight, but never activate it while
    // typeahead could still change the destination.
    pub fn highlight(&self, threads: &[Summary]) -> Option<usize> {
        if !self.live || !self.current || self.prompt.is_some() {
            return None;
        }
        let layout = self.layout.as_ref()?;
        let id = layout.selected.as_ref()?;
        let index = layout
            .regions
            .iter()
            .find(|r| r.id == *id)?
            .thread?
            .checked_sub(1)?;
        threads
            .get(index)
            .filter(|row| row.address() == *id)
            .map(|_| index)
    }

    pub fn target(&self, threads: &[Summary]) -> Result<Option<String>> {
        if self.pending.is_some() || !self.keys.is_empty() {
            return Ok(None);
        }
        let Some(index) = self.highlight(threads) else {
            return Ok(None);
        };
        let row = &threads[index];
        ensure!(row.online, "{} is offline", row.execution_host);
        Ok(Some(row.address()))
    }

    pub fn pending(&self) -> bool {
        self.opening.is_some()
            || !self.keys.is_empty()
            || self.pending.as_ref().is_some_and(|p| p.reply.is_none())
    }

    // Keep type-ahead here so a slow callback cannot hold up close, pane
    // navigation or focus events in the terminal input loop.
    pub fn queue(&mut self, key: char) -> Result<()> {
        self.opening = None;
        ensure!(self.keys.len() < 64, "Too many pending movements");
        self.keys.push_back(key);
        Ok(())
    }

    pub fn cancel_movement(&mut self) {
        if let Some(layout) = &mut self.layout {
            layout.action = None;
        }
        self.opening = None;
        self.keys.clear();
        if self.pending.as_ref().is_some_and(|p| p.moving) {
            self.pending = None;
        }
    }

    pub fn finish(&mut self, route: Route, reply: Result<Layout, String>) {
        if let Some(pending) = &mut self.pending
            && pending.route == route
        {
            pending.reply = Some(reply);
        }
    }

    pub fn request(
        &mut self,
        route: Route,
        width: usize,
        height: usize,
        threads: &[Summary],
        submit: impl FnOnce(Route, Input) -> Result<()>,
    ) {
        let size = (width, height - usize::from(height > 1));
        if self.size != size {
            self.size = size;
            self.invalidate();
        }
        // Poll runs before we know the actual split or popup dimensions.
        // Accept replies here so even a resize in this frame invalidates a move.
        if self.pending.as_ref().is_some_and(|p| p.reply.is_none()) {
            return;
        }
        if let Some(pending) = self.pending.take()
            && !self.redraw
            && let Some(reply) = pending.reply
        {
            match reply {
                Ok(layout) => {
                    if layout.selected.is_none() {
                        self.scroll = (0, 0);
                    }
                    self.layout = Some(layout);
                    self.current = true;
                    self.error = None;
                }
                Err(error) => {
                    self.error = Some(error);
                    self.keys.clear();
                }
            }
        }
        let key = if self.redraw && width > 0 && height > 0 {
            None
        } else if let Some(key) = self.keys.pop_front()
            && self.visible().is_some()
        {
            Some(key)
        } else {
            return;
        };
        if let Err(error) = self.submit(route, key, threads, submit) {
            self.keys.clear();
            self.error = Some(error.to_string());
        } else {
            self.redraw = false;
            self.error = None;
        }
    }

    pub fn visible(&mut self) -> Option<(&Layout, &mut (usize, usize))> {
        let layout = self.layout.as_ref()?;
        self.current.then_some((layout, &mut self.scroll))
    }

    fn submit(
        &mut self,
        route: Route,
        key: Option<char>,
        threads: &[Summary],
        submit: impl FnOnce(Route, Input) -> Result<()>,
    ) -> Result<()> {
        let layout = self.layout.as_ref();
        let input = Input {
            dashboard: None,
            width: self.size.0,
            height: self.size.1,
            query: self.query.clone(),
            threads: if self.live {
                threads.to_vec()
            } else {
                Vec::new()
            },
            initial: layout.is_none(),
            selected: layout.and_then(|l| l.selected.clone()),
            movement: key.zip(layout).map(|(key, l)| (key, l.regions.clone())),
        };
        self.revision += 1;
        let route = Route {
            revision: self.revision,
            ..route
        };
        submit(route, input)?;
        self.pending = Some(Pending {
            route,
            moving: key.is_some(),
            reply: None,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTE: Route = Route {
        pane: 5,
        revision: 3,
        generation: 1,
    };

    fn draw(view: &mut Regions, width: usize) -> Option<(Route, Input)> {
        draw_with(view, width, &[])
    }

    fn draw_with(view: &mut Regions, width: usize, threads: &[Summary]) -> Option<(Route, Input)> {
        let mut job = None;
        view.request(ROUTE, width, 10, threads, |route, input| {
            job = Some((route, input));
            Ok(())
        });
        job
    }

    fn reviews() -> [Summary; 2] {
        ["laptop", "devbox"].map(|host| Summary {
            execution_host: host.into(),
            thread_id: "review".into(),
            online: true,
            status: "working".into(),
            ..Summary::default()
        })
    }

    fn bound(index: usize) -> Layout {
        use crate::plugins::runtime::{canvas::Highlight, regions::Item};
        Layout {
            regions: vec![Item {
                id: "devbox/review".into(),
                thread: Some(index),
                row: 1,
                column: 1,
                width: 10,
                height: 2,
                highlight: Highlight::Visual,
            }],
            ..layout("devbox/review")
        }
    }

    #[test]
    fn reload_excludes_private_ids_from_snapshot_and_deferred_redraw() {
        for (private_selection, expected) in [(true, None), (false, Some("marker"))] {
            let mut view = Regions::new(true, true);
            view.install(Layout {
                private_selection,
                ..layout("marker")
            });
            let (initial, selected) = view.reload_selection();
            assert!(!initial);
            assert_eq!(selected.as_deref(), expected);
            let mut next = Regions::new(true, true);
            next.restore_view(&mut view, true);
            let (_, input) = draw(&mut next, 120).unwrap();
            assert!(!input.initial && input.movement.is_none());
            assert_eq!(input.selected.as_deref(), expected);
        }
    }

    #[test]
    fn a_deferred_reload_only_keeps_selection_in_the_same_document_and_mode() {
        let rows = reviews();
        for (same_document, filter, expected) in [
            (true, true, Some("devbox/review")),
            (false, true, None),
            (true, false, None),
        ] {
            let mut view = Regions::new(true, true);
            view.query = Some("old".into());
            view.install(bound(2));
            let mut next = Regions::new(true, filter);
            next.restore_view(&mut view, same_document);
            assert_eq!(next.target(&rows).unwrap(), None);
            let (_, input) = draw_with(&mut next, 120, &rows).unwrap();
            assert!(!input.initial && input.movement.is_none());
            assert_eq!(input.selected.as_deref(), expected);
            assert_eq!(
                input.query.as_deref(),
                filter.then_some(if same_document { "old" } else { "" })
            );
        }
    }

    #[test]
    fn a_new_snapshot_retires_typeahead_and_requires_a_new_binding() {
        let mut rows = reviews();
        let mut view = Regions::new(true, false);
        let (route, input) = draw_with(&mut view, 120, &rows).unwrap();
        assert_eq!(input.threads, rows);
        view.finish(route, Ok(bound(2)));
        assert!(draw_with(&mut view, 120, &rows).is_none());
        assert_eq!(
            view.target(&rows).unwrap().as_deref(),
            Some("devbox/review")
        );
        view.queue('j').unwrap();
        assert_eq!(view.target(&rows).unwrap(), None);
        let (old, input) = draw_with(&mut view, 120, &rows).unwrap();
        assert_eq!(input.threads, rows);
        view.queue('j').unwrap();
        rows.swap(0, 1);
        view.changed(&rows);
        view.finish(old, Ok(layout("laptop/review")));
        let (fresh, input) = draw_with(&mut view, 120, &rows).unwrap();
        assert_eq!(input.selected.as_deref(), Some("devbox/review"));
        assert!(input.movement.is_none());
        assert_eq!(input.threads, rows);
        assert_eq!(view.target(&rows).unwrap(), None);
        view.finish(fresh, Ok(bound(1)));
        assert!(draw_with(&mut view, 120, &rows).is_none());
        assert_eq!(
            view.target(&rows).unwrap().as_deref(),
            Some("devbox/review")
        );
        rows[0].online = false;
        assert!(
            view.target(&rows)
                .unwrap_err()
                .to_string()
                .contains("offline")
        );
        view.changed(&rows);
        let (fresh, _) = draw_with(&mut view, 120, &rows).unwrap();
        view.finish(fresh, Err("invalid snapshot layout".into()));
        assert!(draw_with(&mut view, 120, &rows).is_none());
        assert_eq!(view.target(&rows).unwrap(), None);
    }

    #[test]
    fn a_failed_mapping_keeps_the_last_verified_selection_usable() {
        let rows = reviews();
        let mut view = Regions::new(true, false);
        let (route, _) = draw_with(&mut view, 120, &rows).unwrap();
        view.finish(route, Ok(bound(2)));
        draw_with(&mut view, 120, &rows);
        view.queue('!').unwrap();
        let (movement, _) = draw_with(&mut view, 120, &rows).unwrap();
        view.finish(movement, Err("unknown region ID".into()));
        draw_with(&mut view, 120, &rows);
        assert!(view.error.is_some());
        assert_eq!(
            view.target(&rows).unwrap().as_deref(),
            Some("devbox/review")
        );
    }

    #[test]
    fn disappearing_and_returning_before_a_redraw_does_not_restore_selection() {
        let rows = reviews();
        let mut view = Regions::new(true, false);
        let (route, _) = draw_with(&mut view, 120, &rows).unwrap();
        view.finish(route, Ok(bound(2)));
        draw_with(&mut view, 120, &rows);
        view.changed(&rows[..1]);
        view.changed(&rows);
        let (_, input) = draw_with(&mut view, 120, &rows).unwrap();
        assert!(!input.initial && input.selected.is_none());
    }

    #[test]
    fn a_thread_disappearing_during_a_deferred_reload_stays_unselected() {
        let rows = reviews();
        let mut previous = Regions::new(true, false);
        previous.install(bound(2));
        let mut view = Regions::new(true, false);
        view.restore_view(&mut previous, true);
        view.changed(&rows[..1]);
        view.changed(&rows);
        let (_, input) = draw_with(&mut view, 120, &rows).unwrap();
        assert!(!input.initial && input.selected.is_none());
    }

    #[test]
    fn static_views_do_not_receive_or_refresh_on_thread_data() {
        let rows = reviews();
        let mut view = Regions::default();
        let (route, input) = draw_with(&mut view, 120, &rows).unwrap();
        assert!(input.threads.is_empty());
        assert!(input.query.is_none());
        assert!(!view.start_filter());
        view.finish(route, Ok(layout("devbox/review")));
        view.changed(&rows);
        assert!(draw_with(&mut view, 120, &rows).is_none());
        assert_eq!(view.target(&rows).unwrap(), None);
    }

    #[test]
    fn editing_is_local_and_committing_retires_late_layouts_and_moves() {
        use crossterm::event::KeyModifiers;
        let rows = reviews();
        let mut view = Regions::new(true, true);
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let (first, input) = draw_with(&mut view, 120, &rows).unwrap();
        assert_eq!(input.query.as_deref(), Some(""));
        view.finish(first, Ok(bound(2)));
        draw_with(&mut view, 120, &rows);
        view.scroll = (7, 4);
        view.queue('j').unwrap();
        let (movement, _) = draw_with(&mut view, 120, &rows).unwrap();
        view.queue('j').unwrap();
        assert!(view.start_filter());
        view.finish(movement, Ok(layout("wrong-selection")));
        assert!(view.edit_filter(key(Key::Char('x'))));
        assert!(draw_with(&mut view, 120, &rows).is_none());
        assert!(view.target(&rows).unwrap().is_none());
        assert!(view.edit_filter(key(Key::Esc)));
        assert_eq!(
            view.target(&rows).unwrap().as_deref(),
            Some("devbox/review")
        );
        assert_eq!(view.scroll, (7, 4));

        assert!(view.start_filter());
        assert!(view.edit_filter(key(Key::Char('東'))));
        let (stale, resize) = draw_with(&mut view, 50, &rows).unwrap();
        assert_eq!(resize.query.as_deref(), Some(""));
        assert_eq!(resize.selected.as_deref(), Some("devbox/review"));
        assert!(view.edit_filter(key(Key::Enter)));
        view.finish(stale, Ok(bound(2)));
        let (fresh, filtered) = draw_with(&mut view, 50, &rows).unwrap();
        assert_eq!(filtered.query.as_deref(), Some("東"));
        assert!(filtered.initial && filtered.selected.is_none());
        assert!(view.target(&rows).unwrap().is_none());
        assert_eq!(view.scroll, (0, 0));
        view.finish(fresh, Ok(bound(2)));
        draw_with(&mut view, 50, &rows);
        view.queue('j').unwrap();
        let (_, movement) = draw_with(&mut view, 50, &rows).unwrap();
        assert_eq!(movement.query.as_deref(), Some("東"));
        assert!(movement.movement.is_some());
    }

    #[tokio::test]
    async fn leaving_a_card_cancels_the_pending_reader() {
        let rows = reviews();
        let mut view = Regions::new(true, false);
        let (route, _) = draw_with(&mut view, 120, &rows).unwrap();
        view.finish(route, Ok(bound(2)));
        draw_with(&mut view, 120, &rows);
        for action in ["focus", "movement", "layout", "snapshot"] {
            let job = tokio::spawn(std::future::pending());
            let handle = job.abort_handle();
            view.opening = Some(super::super::reader::Opening {
                target: "devbox/review".into(),
                started: std::time::Instant::now(),
                job,
            });
            match action {
                "focus" => view.cancel_movement(),
                "movement" => view.queue('j').unwrap(),
                "layout" => {
                    draw_with(&mut view, 50, &rows);
                }
                _ => view.changed(&rows[..1]),
            }
            tokio::task::yield_now().await;
            assert!(handle.is_finished() && view.opening.is_none(), "{action}");
        }
    }

    fn layout(selected: &str) -> Layout {
        Layout {
            titles: vec![],
            action: None,
            width: 120,
            height: 9,
            private_selection: false,
            selected: Some(selected.into()),
            regions: vec![],
            drawings: vec![],
        }
    }

    fn open() -> Regions {
        let mut view = Regions::default();
        let (route, input) = draw(&mut view, 120).unwrap();
        assert!(input.initial);
        assert_eq!(input.height, 9);
        view.finish(route, Ok(layout("first")));
        assert!(draw(&mut view, 120).is_none());
        view
    }

    fn move_down(view: &mut Regions) -> Route {
        view.queue('j').unwrap();
        let (route, input) = draw(view, 120).unwrap();
        assert!(!input.initial);
        assert_eq!(input.selected.as_deref(), Some("first"));
        assert_eq!(input.movement.unwrap().0, 'j');
        route
    }

    #[test]
    fn queued_movement_uses_each_accepted_selection_and_expires_on_blur_or_resize() {
        let mut view = open();
        let first = move_down(&mut view);
        view.queue('l').unwrap();
        assert!(draw(&mut view, 120).is_none());
        view.finish(first, Ok(layout("second")));
        let (second, input) = draw(&mut view, 120).unwrap();
        assert_eq!(input.selected.as_deref(), Some("second"));
        assert_eq!(input.movement.unwrap().0, 'l');
        view.queue('j').unwrap();
        view.cancel_movement();
        view.finish(second, Ok(layout("third")));
        assert!(draw(&mut view, 120).is_none());
        assert!(!view.pending());
        view.queue('j').unwrap();
        let (third, _) = draw(&mut view, 120).unwrap();
        view.queue('l').unwrap();
        assert!(draw(&mut view, 50).is_none());
        view.finish(third, Ok(layout("third")));
        let (redraw, input) = draw(&mut view, 50).unwrap();
        assert_eq!(input.selected.as_deref(), Some("second"));
        assert!(input.movement.is_none());
        view.finish(
            redraw,
            Ok(Layout {
                width: 50,
                ..layout("second")
            }),
        );
        assert!(draw(&mut view, 50).is_none());
        assert!(!view.pending());
    }

    #[test]
    fn a_reply_arriving_in_the_resize_frame_cannot_move_selection() {
        let mut view = open();
        let route = move_down(&mut view);
        view.finish(route, Ok(layout("second")));
        let (redraw, input) = draw(&mut view, 50).unwrap();
        assert_eq!(input.selected.as_deref(), Some("first"));
        assert!(input.movement.is_none());
        assert!(!input.initial);
        assert!(draw(&mut view, 80).is_none());
        assert!(draw(&mut view, 50).is_none());
        view.finish(redraw, Err("obsolete".into()));
        let (_, input) = draw(&mut view, 50).unwrap();
        assert_eq!(input.selected.as_deref(), Some("first"));
        assert!(view.error.is_none());
    }

    #[test]
    fn unfocused_moves_are_discarded_and_failed_moves_can_be_retried() {
        let mut view = open();
        let old = move_down(&mut view);
        view.cancel_movement();
        let route = move_down(&mut view);
        view.finish(old, Ok(layout("second")));
        assert!(draw(&mut view, 120).is_none());
        assert!(view.pending());
        view.finish(route, Err("unknown target".into()));
        assert!(draw(&mut view, 120).is_none());
        assert_eq!(view.error.as_deref(), Some("unknown target"));
        let retry = move_down(&mut view);
        view.finish(retry, Ok(layout("second")));
        assert!(draw(&mut view, 120).is_none());
        assert!(view.error.is_none());
        let (_, input) = draw(&mut view, 50).unwrap();
        assert_eq!(input.selected.as_deref(), Some("second"));
    }

    #[test]
    fn a_failed_layout_does_not_loop_and_an_empty_layout_stays_unselected() {
        let mut view = Regions::default();
        let (route, _) = draw(&mut view, 50).unwrap();
        view.finish(route, Err("duplicate id".into()));
        assert!(draw(&mut view, 50).is_none());
        assert!(draw(&mut view, 50).is_none());
        let (route, input) = draw(&mut view, 120).unwrap();
        assert!(input.initial);
        view.finish(
            route,
            Ok(Layout {
                selected: None,
                ..layout("")
            }),
        );
        assert!(draw(&mut view, 120).is_none());
        let (_, input) = draw(&mut view, 50).unwrap();
        assert!(!input.initial);
        assert!(input.selected.is_none());
    }
}
