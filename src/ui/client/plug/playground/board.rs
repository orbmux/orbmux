//! Reuse the normal document, selection, filter, viewport and canvas code.
//! A local dispatch finishes before the next key can target the window.
use super::*;
use crate::plugins::runtime::canvas::Input;

#[derive(Default)]
pub(super) struct Board {
    store: buffers::Store,
    pub window: Option<buffers::Window>,
}

impl Board {
    pub(super) fn open(
        &mut self,
        id: u64,
        spec: crate::plugins::runtime::BufferSpec,
        query: Option<&str>,
    ) -> Result<()> {
        ensure!(
            spec.panels.is_none(),
            "Multi-window dashboard unavailable in the playground"
        );
        let mut window = self.store.open(id, spec)?;
        if let Some(regions) = &mut window.regions
            && let Some(filter) = &mut regions.query
            && let Some(query) = query
        {
            *filter = query.into();
        }
        self.window = Some(window);
        Ok(())
    }

    pub(super) fn invalidate(&mut self) {
        if let Some(window) = &mut self.window {
            if let Some(regions) = &mut window.regions {
                regions.invalidate();
            }
            if let Some(renderer) = &mut window.renderer {
                renderer.suspend();
            }
        }
    }

    pub(super) fn snapshot(&self, session: &Session, request: &mut refresh::Request) {
        request.documents = self.store.documents();
        let Some(window) = &self.window else { return };
        let Some(id) = window.panel else { return };
        let regions = window.regions.as_deref();
        let (initial, selected) = regions.map_or((true, None), regions::Regions::reload_selection);
        request.frames.insert(
            id,
            refresh::Frame {
                width: window.size.0,
                height: window.size.1,
                counts: StatusCounts::from_rows(&session.dashboard.threads),
                dashboard: Some(Arc::new(session.dashboard.clone())),
                threads: session.dashboard.threads.clone(),
                query: regions.and_then(|r| r.query.clone()),
                initial,
                selected,
            },
        );
    }

    pub(super) fn replace(
        &mut self,
        session: &Session,
        update: &mut refresh::Update,
    ) -> Result<()> {
        let Some(old) = &mut self.window else {
            return Ok(());
        };
        let Some(next) = old.panel.and_then(|id| update.panels.remove(&id)) else {
            return Ok(());
        };
        let mut window = self.store.open(next.id, next.spec)?;
        window.restore_view(old);
        window.size = old.size;
        if let (Some(renderer), Some(canvas)) = (&mut window.renderer, next.canvas) {
            renderer.install(canvas, StatusCounts::from_rows(&session.dashboard.threads));
        }
        if let (Some(regions), Some(layout)) = (&mut window.regions, next.regions) {
            regions.install(layout);
        }
        self.window = Some(window);
        Ok(())
    }

    pub(super) fn frame(
        &mut self,
        session: &mut Session,
        w: usize,
        h: usize,
    ) -> Result<(Frame, Option<data::Request>)> {
        let window = self.window.as_mut().context("No board")?;
        let id = window.panel.context("View unavailable")?;
        window.size = (w, h);
        let route = session.route();
        let mut action = None;
        if let Some(regions) = &mut window.regions {
            // The first pass queues a draw or movement. The next one accepts
            // the reply against this frame's dimensions, as in a live pane.
            for _ in 0..2 {
                let mut job = None;
                regions.request(
                    route,
                    w,
                    h,
                    &session.dashboard.threads,
                    |route, mut input| {
                        input.dashboard = Some(Arc::new(session.dashboard.clone()));
                        job = Some(Job::Regions(route, id, input));
                        Ok(())
                    },
                );
                let Some(job) = job else { break };
                for reply in session.dispatch(job)? {
                    if let Reply::Regions(route, _, result) = reply {
                        regions.finish(route, result);
                    }
                }
            }
            action = regions.take_action();
        }
        if let Some(renderer) = &mut window.renderer {
            let input = Input::new(w, h, StatusCounts::from_rows(&session.dashboard.threads));
            let mut job = None;
            renderer.request(route, input, |r| {
                job = Some(Job::Canvas(r, id, input));
                Ok(())
            });
            if let Some(job) = job {
                for reply in session.dispatch(job)? {
                    if let Reply::Canvas(route, _, result) = reply {
                        renderer.finish(route, result);
                    }
                }
            }
        }
        let style = crate::plugins::config::ViewStyle::default();
        let palette = canvas::Palette::new(Theme::default(), &style);
        Ok((window.frame("", w, h, palette, "q exit"), action))
    }
}
