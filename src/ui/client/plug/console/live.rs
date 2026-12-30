//! The runtime owns the real Lua state. Each revocable target has its own local
//! editor and result history, even when two plugins share a checkout.
use super::*;
use crate::plugins::runtime::debug::{Request as DebugRequest, Target};

type Shared = Rc<RefCell<State>>;

#[derive(Clone, Default)]
pub(in crate::ui::client::plug) struct Session {
    pub(super) scratch: Shared,
    live: Rc<RefCell<VecDeque<(Target, Shared)>>>,
}

impl Pane {
    // Live edits can change a drawing without changing the usual inputs
    // (terminal size, thread counts, selection or filter).
    pub(in crate::ui::client::plug) fn redraw_plugin(&mut self, owner: &str) {
        for window in self.buffer.iter_mut().chain(match &mut self.root {
            Root::Covered(window) => Some(window.as_mut()),
            _ => None,
        }) {
            if window.owner != owner {
                continue;
            }
            if let Some(renderer) = &mut window.renderer {
                renderer.suspend();
            }
            if let Some(regions) = &mut window.regions {
                regions.invalidate();
            }
        }
        if self.panel.as_ref().is_some_and(|p| p.owner == owner) {
            self.changed = true;
            if let Some(panel) = &mut self.panel {
                panel.pending = true;
            }
        }
        if self.registry.statusline.as_deref() == Some(owner) {
            self.statusline.reload();
        }
    }
}

pub(super) enum Binding {
    Scratch,
    Opening(Session, mpsc::Receiver<Result<Target>>),
    Live(Target),
    Closed,
}

impl Session {
    fn document(&self, target: &Target) -> Shared {
        let mut live = self.live.borrow_mut();
        let state = live
            .iter()
            .position(|(id, _)| id.same(target))
            .and_then(|i| live.remove(i))
            .map(|(_, doc)| doc)
            .unwrap_or_default();
        // Keep the most recent editors, with a bound independent of plugin count.
        if live.len() == 8 {
            live.pop_front();
        }
        live.push_back((target.clone(), state.clone()));
        state
    }

    /// Drain replies even after q. A completed evaluation may have changed a
    /// cached drawing. Clear retired editors before making any results visible.
    pub(in crate::ui::client::plug) fn updates(&self) -> Vec<String> {
        let mut changed = Vec::new();
        self.live.borrow_mut().retain(|(target, state)| {
            let mut state = state.borrow_mut();
            state.poll();
            if state.detached || !target.valid() {
                state.retire();
                return false;
            }
            if std::mem::take(&mut state.changed) {
                changed.push(target.name.clone());
            }
            true
        });
        changed
    }

    pub(in crate::ui::client::plug) fn run(
        &self,
        panes: &mut Panes,
        area: Rect,
        command: Lua<'_>,
        submit: impl FnOnce(Job) -> Result<()>,
    ) {
        let context = if matches!(command, Lua::Eval(_))
            && panes
                .active()
                .plug
                .console
                .as_ref()
                .is_none_or(View::isolated)
        {
            Snapshot {
                windows: panes.visible_windows(area),
                threads: threads(&panes.active().plug.visible),
            }
        } else {
            Snapshot::default()
        };
        self.open(&mut panes.active().plug.console, command, context, submit);
    }

    pub(in crate::ui::client::plug) fn open(
        &self,
        modal: &mut Option<View>,
        command: Lua<'_>,
        context: Snapshot,
        submit: impl FnOnce(Job) -> Result<()>,
    ) {
        match command {
            Lua::Attach(name) => {
                let (reply, result) = mpsc::channel();
                let mut view = View::new(Shared::default(), false);
                view.binding = Binding::Opening(self.clone(), result);
                view.notice = Some(format!("Attaching to {name}…"));
                if submit(Job::Console(DebugRequest::Attach(name.into(), reply))).is_err() {
                    view.close_binding("Lua error · plugin worker unavailable");
                }
                *modal = Some(view);
            }
            Lua::Scratch => *modal = Some(View::new(self.scratch.clone(), true)),
            Lua::Reset | Lua::Eval(_) => {
                let view = modal.get_or_insert_with(|| View::new(self.scratch.clone(), false));
                view.refresh();
                if matches!(view.binding, Binding::Opening(..) | Binding::Closed) {
                    return;
                }
                view.history = None;
                view.scroll = 0;
                view.notice = None;
                let mut state = view.state.borrow_mut();
                if let Lua::Eval(source) = command {
                    let result = if let Binding::Live(target) = &view.binding {
                        state.evaluate_live(target, source, submit)
                    } else {
                        state.evaluate(source, context)
                    };
                    if let Err(err) = result {
                        drop(state);
                        view.error(&err.to_string());
                    }
                } else {
                    // Detach any pending reply. Reset never rewinds the actual
                    // plugin. Reloading it is a separate, explicit operation.
                    if matches!(view.binding, Binding::Live(_)) {
                        // A queued helper can still affect the board. Keep
                        // only the receiver to schedule a redraw at completion.
                        if let Some((source, _)) = &mut state.pending {
                            source.clear();
                            state.discard_reply = true;
                        }
                    } else {
                        state.worker = None;
                        state.pending = None;
                    }
                    state.history.clear();
                    view.notice = Some(match &view.binding {
                        Binding::Live(target) => format!(
                            "Lua reset · history cleared · :Plug reload {} to restore live state",
                            target.name
                        ),
                        _ => "Lua reset · globals and history cleared".into(),
                    });
                }
            }
        }
    }
}

impl State {
    fn evaluate_live(
        &mut self,
        target: &Target,
        source: &str,
        submit: impl FnOnce(Job) -> Result<()>,
    ) -> Result<()> {
        ensure!(
            self.pending.is_none(),
            "Lua busy · try again when the current run finishes"
        );
        let (reply, result) = mpsc::channel();
        submit(Job::Console(DebugRequest::Eval(
            target.clone(),
            source.into(),
            reply,
        )))?;
        self.pending = Some((source.to_owned(), result));
        Ok(())
    }
}

impl View {
    fn new(state: Shared, scratch: bool) -> Self {
        Self {
            state,
            binding: Binding::Scratch,
            scratch,
            history: None,
            scroll: 0,
            page: 1,
            notice: None,
        }
    }

    pub(in crate::ui::client::plug) fn isolated(&self) -> bool {
        matches!(self.binding, Binding::Scratch)
    }

    fn close_binding(&mut self, reason: &str) {
        self.state.borrow_mut().retire();
        self.binding = Binding::Closed;
        self.scratch = false;
        self.history = None;
        self.scroll = 0;
        self.notice = Some(plain(reason, 240));
    }

    pub(in crate::ui::client::plug) fn revoked(&self) -> bool {
        matches!(&self.binding, Binding::Live(target) if !target.valid() || self.state.borrow().detached)
    }

    pub(in crate::ui::client::plug) fn refresh(&mut self) {
        if let Binding::Opening(session, rx) = &self.binding {
            match rx.try_recv() {
                Ok(Ok(target)) => {
                    self.state = session.document(&target);
                    self.binding = Binding::Live(target);
                    self.scratch = true;
                    self.notice = None;
                }
                Ok(Err(err)) => self.close_binding(&format!("Lua error · {err}")),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.close_binding("Lua error · plugin worker stopped")
                }
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }
        self.state.borrow_mut().poll();
        if self.revoked() {
            self.close_binding(
                "Lua detached · plugin changed or access ended · attach again with :Lua NAME",
            );
        }
    }
}
