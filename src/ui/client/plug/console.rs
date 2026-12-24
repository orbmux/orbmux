//! The isolated console runs on its own worker. Live requests carry a
//! revocable target to the plugin worker, without sharing scratch globals.
mod live;
use live::Binding;
pub(super) use live::Session;
mod scratch;
#[cfg(test)]
mod tests;

use super::*;
use crate::plugins::{
    console::{Context as Snapshot, Evaluator, Output, Thread},
    git::plain,
};
use command_line::Lua;
use scratch::Scratch;
use std::{cell::RefCell, collections::VecDeque};

const HISTORY: usize = 32;

pub(super) fn threads(rows: &[Summary]) -> Vec<Thread> {
    rows.iter()
        .take(256)
        .map(|row| Thread {
            execution_host: plain(&row.execution_host, 256),
            thread_id: plain(&row.thread_id, 256),
            thread_name: plain(&row.thread_name, 256),
            status: plain(&row.status, 64),
            online: row.online,
        })
        .collect()
}

struct Request {
    source: String,
    context: Snapshot,
    reply: mpsc::Sender<Result<Output>>,
}

fn worker() -> std::io::Result<mpsc::SyncSender<Request>> {
    let (send, receive) = mpsc::sync_channel::<Request>(1);
    std::thread::Builder::new()
        .name("lua-console".into())
        .spawn(move || {
            let Ok(mut vm) = Evaluator::new() else { return };
            for request in receive {
                let output = vm.evaluate(&request.source, request.context);
                if request.reply.send(Ok(output)).is_err() {
                    break;
                }
            }
        })?;
    Ok(send)
}

#[derive(Default)]
struct State {
    scratch: Option<Scratch>,
    worker: Option<mpsc::SyncSender<Request>>,
    pending: Option<(String, mpsc::Receiver<Result<Output>>)>,
    changed: bool,
    discard_reply: bool,
    detached: bool,
    history: VecDeque<(String, Output)>,
}

impl State {
    fn scratch(&mut self) -> &mut Scratch {
        self.scratch.get_or_insert_with(Scratch::default)
    }

    fn record(&mut self, source: String, output: Output) {
        if self.history.len() == HISTORY {
            self.history.pop_front();
        }
        self.history.push_back((source, output));
    }

    fn poll(&mut self) {
        let Some((_, receiver)) = &self.pending else {
            return;
        };
        let output = match receiver.try_recv() {
            Ok(Ok(output)) => output,
            Err(mpsc::TryRecvError::Empty) => return,
            // A worker-side eligibility failure is never an evaluation
            // result. Retire the document and every retained source string.
            Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) if self.worker.is_none() => {
                self.retire();
                return;
            }
            Ok(Err(_)) | Err(mpsc::TryRecvError::Disconnected) => {
                self.worker = None;
                Output {
                    text: "Lua worker stopped · scratch globals reset".into(),
                    failed: true,
                }
            }
        };
        let (source, _) = self.pending.take().unwrap();
        if !std::mem::take(&mut self.discard_reply) {
            self.record(source, output);
        }
        self.changed = true;
    }

    fn retire(&mut self) {
        *self = Self {
            detached: true,
            ..Default::default()
        };
    }

    fn evaluate(&mut self, source: &str, context: Snapshot) -> Result<()> {
        ensure!(
            self.pending.is_none(),
            "Lua busy · try again when the current run finishes"
        );
        ensure!(
            source.len() <= crate::plugins::console::MAX_SOURCE,
            "Source limit exceeded (16 KiB)"
        );
        if self.worker.is_none() {
            self.worker = Some(worker().context("Could not start Lua")?);
        }
        let (reply, result) = mpsc::channel();
        let request = Request {
            source: source.to_owned(),
            context,
            reply,
        };
        // A dropped request also drops the reply sender, so poll handles
        // startup failure and a disconnected worker exactly the same way.
        let _ = self.worker.as_ref().unwrap().try_send(request);
        self.pending = Some((source.to_owned(), result));
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Effect {
    Stay,
    Close,
    Command,
    Eval(String),
}

pub(super) struct View {
    state: Rc<RefCell<State>>,
    binding: Binding,
    scratch: bool,
    history: Option<usize>,
    scroll: usize,
    page: usize,
    notice: Option<String>,
}

impl View {
    pub(super) fn opening(&self) -> bool {
        matches!(self.binding, Binding::Opening(..))
    }

    pub(super) fn busy(&self) -> bool {
        self.opening() || self.state.borrow().pending.is_some()
    }

    pub(super) fn error(&mut self, text: &str) {
        self.notice = Some(format!("Lua error · {}", plain(text, 160)));
    }

    pub(super) fn paste(&mut self, text: &str) {
        self.refresh();
        if self.scratch {
            let result = self.state.borrow_mut().scratch().paste(text);
            if let Err(err) = result {
                self.error(&err.to_string());
            }
        }
    }

    pub(super) fn key(&mut self, key: KeyEvent) -> Effect {
        if key.kind == KeyEventKind::Release {
            return Effect::Stay;
        }
        self.refresh();
        let mut state = self.state.borrow_mut();
        match key.code {
            Key::Char(c @ ('p' | 'n')) if key.modifiers == KeyModifiers::CONTROL => {
                if let Some(last) = state.history.len().checked_sub(1) {
                    let current = self.history.unwrap_or(last);
                    self.history = Some(if c == 'p' {
                        current.saturating_sub(1)
                    } else {
                        (current + 1).min(last)
                    });
                    self.scroll = 0;
                    self.notice = None;
                }
            }
            Key::PageUp => self.scroll = self.scroll.saturating_sub(self.page),
            Key::PageDown => self.scroll = self.scroll.saturating_add(self.page),
            _ if self.scratch => match state.scratch().input(key) {
                Ok(effect) => return effect,
                Err(err) => {
                    drop(state);
                    self.error(&err.to_string());
                }
            },
            Key::Esc | Key::Char('q') => return Effect::Close,
            Key::Char(':') => return Effect::Command,
            Key::Char('j') | Key::Down => self.scroll = self.scroll.saturating_add(1),
            Key::Char('k') | Key::Up => self.scroll = self.scroll.saturating_sub(1),
            _ => {}
        }
        Effect::Stay
    }

    pub(super) fn with_command_line(
        &mut self,
        w: usize,
        h: usize,
        theme: Theme,
        line: &mut Option<query::CommandLine>,
    ) -> Frame {
        // A revocation can arrive during layout. Discard input associated with
        // the retired instance, but allow a fresh :Lua NAME after detaching.
        let closed = matches!(self.binding, Binding::Closed);
        let frame = self.frame(w, h, theme);
        if !closed && matches!(self.binding, Binding::Closed) {
            *line = None;
        }
        frame
    }

    fn frame(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        if h == 0 || w == 0 {
            return (vec![], None);
        }
        self.refresh();
        let frame = self.render(w, h, theme);
        // A background callback can read protected data while we wrap output.
        if self.revoked() {
            self.refresh();
            return self.render(w, h, theme);
        }
        frame
    }

    fn render(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        let mut state = self.state.borrow_mut();
        let mut lines = Vec::new();
        let mut cursor = None;
        let mut output = Vec::new();
        let label = if let Some(notice) = &self.notice {
            notice.clone()
        } else if state.pending.is_some() {
            "Running Lua…".into()
        } else if !state.history.is_empty() {
            let count = state.history.len();
            let index = self.history.unwrap_or(count - 1).min(count - 1);
            let (source, result) = &state.history[index];
            let title = if result.failed {
                "Lua error"
            } else {
                "Lua result"
            };
            output = layout::wrap_lines(&result.text, w, false);
            if self.history.is_some() {
                format!(
                    "{title} · History {}/{} · {}",
                    index + 1,
                    count,
                    plain(source, w)
                )
            } else {
                title.into()
            }
        } else {
            String::new()
        };
        let heading = |s: &str| layout::paint(&clip(s, w), theme.active_label.bold());
        let body = h.saturating_sub(1);
        let hint = if self.scratch {
            let doc = state.scratch();
            let title = match &self.binding {
                Binding::Live(target) => format!(
                    "Lua live · {} #{} · {}",
                    target.name,
                    target.instance,
                    doc.mode()
                ),
                _ => format!("Lua scratch · {}", doc.mode()),
            };
            lines.push(heading(&title));
            let available = body.saturating_sub(1);
            let result_rows = if label.is_empty() {
                0
            } else {
                (1 + output.len()).min((available / 2).max(2).min(available.saturating_sub(1)))
            };
            let (content, caret) = doc.frame(w, available - result_rows, theme);
            cursor = caret.map(|(row, col)| (row + 1, col));
            lines.extend(content);
            if doc.mode() == "INSERT" {
                "Esc normal   Enter newline"
            } else {
                "Enter run   Ctrl+P/N history   PgUp/Dn output   :Lua reset   q close"
            }
        } else {
            "j/k scroll   Ctrl+P/N history   :Lua scratch   q close"
        };
        if !label.is_empty() && (lines.len() < body || lines.is_empty()) {
            lines.push(heading(&label));
            let space = body.saturating_sub(lines.len());
            self.page = space.max(1);
            self.scroll = self.scroll.min(output.len().saturating_sub(space));
            lines.extend(output.into_iter().skip(self.scroll).take(space));
        }
        if h > 1 {
            lines.resize(body, String::new());
            lines.push(layout::muted(&clip(hint, w)));
        }
        (lines, cursor)
    }
}
