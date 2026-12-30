//! Shared data stays outside the ordinary document store, inspector, pane
//! history and reload snapshots. Closing this overlay cancels its worker.
use super::*;
use crate::plugins::runtime::{
    regions::Layout,
    storage::view::{Action, Event, Review, Session},
};

pub(super) struct View {
    name: String,
    view: String,
    session: Session,
    review: Option<String>,
    offset: usize,
    ready: bool,
    size: (usize, usize),
    pending: bool,
    label: String,
    layout: Option<Layout>,
    sync_status: String,
    scroll: (usize, usize),
    failure: Option<&'static str>,
}

impl View {
    pub fn open(client: &Client, args: &str) -> Result<Self> {
        let usage = "Expected :Plug storage NAME VIEW PROFILE";
        let (name, rest) = args.split_once(char::is_whitespace).context(usage)?;
        let (view, profile) = rest
            .trim_start()
            .split_once(char::is_whitespace)
            .context(usage)?;
        let profile = profile.trim();
        ensure!(
            !profile.is_empty() && !args.chars().any(char::is_control),
            "{usage}"
        );
        ensure!(
            client.registry.loaded.contains_key(name),
            "Load this plugin first"
        );
        let (session, request) = Session::open(
            name.into(),
            view.into(),
            profile.into(),
            client.registry.generation,
        );
        client.send(Job::StorageView(Box::new(request)))?;
        Ok(Self {
            name: name.into(),
            view: view.into(),
            session,
            review: None,
            offset: 0,
            ready: false,
            size: (1, 1),
            pending: true,
            label: String::new(),
            layout: None,
            sync_status: String::new(),
            scroll: (0, 0),
            failure: None,
        })
    }

    fn show_review(&mut self, review: Review, sources: Vec<String>, offline: bool) {
        let scope = match (&review.workspace, review.workspace_id) {
            (Some(workspace), Some(id)) => format!("workspace {workspace} · {id}"),
            _ => "daemon-wide".to_owned(),
        };
        let rights = if review.writable {
            "read/write"
        } else {
            "read-only"
        };
        let sources = sources
            .iter()
            .map(|s| layout::inline(s))
            .collect::<Vec<_>>()
            .join("\n");
        self.label = format!(
            "{} · {} · {}",
            review.host,
            review.workspace.as_deref().unwrap_or("daemon-wide"),
            review.namespace
        );
        let mode = if offline {
            "Offline · use the last authorized snapshot. Remote revocation is checked on reconnect."
        } else {
            "Shared data can be cached on this device. A write review resumes eligible pending edits."
        };
        self.review = Some(format!(
            "Allow shared storage?\n{} · view {}\n{sources}\nSource {}\n\nDirect daemon {} · {}\nScope {scope}\nNamespace {} · {rights}\nGrant epoch {} · expires {} UTC (Unix seconds)\n\n{mode} This grant gives no thread or draft access.",
            self.name,
            self.view,
            review.source,
            review.host,
            review.daemon,
            review.namespace,
            review.epoch,
            review.expires_at
        ));
    }

    pub fn poll(&mut self) {
        if self.failure.is_some() {
            return;
        }
        loop {
            match self.session.events.try_recv() {
                Ok(Event::Review(review, sources, offline)) => {
                    self.show_review(*review, sources, offline)
                }
                Ok(Event::Failed(reason)) => {
                    self.failure = Some(reason);
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.failure = Some("Storage access ended");
                    break;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if self.failure.is_some() || !self.session.active() {
            self.failure.get_or_insert("Storage access ended");
            self.review = None;
            self.layout = None;
            self.label.clear();
            self.session.close();
        } else if let Some(frame) = self.session.take_frame() {
            self.layout = Some(frame.layout);
            self.pending &= !frame.acknowledged;
            self.sync_status = frame.status;
        }
    }

    pub fn key(&mut self, key: KeyEvent) {
        self.poll();
        if self.failure.is_some() || key.kind != KeyEventKind::Press || !key.modifiers.is_empty() {
            return;
        }
        if self.review.is_some() {
            match key.code {
                Key::Down | Key::Char('j') => self.offset += 1,
                Key::Up | Key::Char('k') => self.offset = self.offset.saturating_sub(1),
                Key::Home => self.offset = 0,
                Key::End => self.offset = usize::MAX,
                Key::Char(c @ ('y' | 'r'))
                    if self.ready
                        && self.session.send(Action::Accept {
                            write: c == 'y',
                            size: self.size,
                        }) =>
                {
                    self.review = None
                }
                _ => (),
            }
        } else if !self.pending
            && let Key::Char(c) = key.code
        {
            self.pending = self.session.send(Action::Key(c));
        }
    }

    pub fn frame(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        self.poll();
        let room = h.saturating_sub(1);
        let size = (w.max(1), room.max(1));
        if let Some(message) = self.failure {
            return (vec![clip(message, w), clip("q close", w)], None);
        }
        let mut frame = (vec![], None);
        let hint;
        if let Some(review) = &self.review {
            self.size = size;
            let body = layout::wrap(review, w);
            let end = body.len().saturating_sub(room);
            self.offset = self.offset.min(end);
            self.ready = self.offset == end && room > 0 && w >= 12;
            frame.0 = body.into_iter().skip(self.offset).take(room).collect();
            hint = if self.ready {
                "y allow   r read-only   Esc deny"
            } else {
                "j/k scroll   Esc deny"
            }
            .to_owned();
        } else if let Some(layout) = &self.layout {
            if !self.pending
                && self.size != size
                && self.session.send(Action::Resize(size.0, size.1))
            {
                self.pending = true;
                self.size = size;
            }
            if (layout.width, layout.height) == size {
                frame = canvas::compose_regions(
                    layout,
                    &mut self.scroll,
                    canvas::Palette::new(theme, &Default::default()),
                );
            }
            let rights = if self.session.writable() {
                "read/write"
            } else {
                "read-only"
            };
            hint = if self.sync_status.is_empty() {
                format!("q close · {rights} · {}", self.label)
            } else {
                format!("q close · {rights} · {} · {}", self.sync_status, self.label)
            };
        } else {
            self.size = size;
            hint = "Checking shared storage…   Esc cancel".to_owned();
        }
        if h > 0 {
            frame.0.resize(room, String::new());
            frame
                .0
                .push(layout::paint(&clip(&hint, w), theme.active_label.bold()));
        }
        frame
    }
}
