//! Host-only chooser. All keys and previews stay outside Lua.
use super::{Book, Record, State, Target};
use crate::ui::client::{
    Api, ClientWindow, Conversation, Frame, Instant, Key, ReaderUpdate, Screen, Theme,
    decisions::Selection, layout, plug,
};
use anyhow::{Result, ensure};

pub(in crate::ui::client) struct Recovery {
    rows: Vec<Record>,
    selected: usize,
    confirm: bool,
    preview: Option<usize>,
    message: String,
}

impl Record {
    fn label(&self) -> String {
        let target = match &self.target {
            Target::First { thread, .. } => format!("First prompt · {thread}"),
            Target::Reply { thread, .. } => format!("Reply · {thread}"),
            Target::Answer { thread, .. } => format!("Answer · {thread}"),
            Target::New { session, .. } => format!("New prompt · {session}"),
        };
        let status = match self.state {
            State::Editing => "",
            State::Uncertain => "Uncertain · ",
            State::Failed => "Failed · ",
        };
        let conflict = if self.conflict { "Conflict · " } else { "" };
        format!("{conflict}{status}{target}")
    }

    fn destination(&self) -> String {
        match &self.target {
            Target::New {
                name,
                host,
                provider,
                ..
            } => format!(
                "{} · {} · {}",
                name,
                host.as_deref().unwrap_or("Choose host"),
                crate::ui::provider::description(provider, None)
            ),
            Target::Answer {
                session,
                turn,
                request,
                ..
            } => format!("{session} · turn {turn} · request {request:?}"),
            Target::First { session, .. } | Target::Reply { session, .. } => session.clone(),
        }
    }
}

impl Recovery {
    pub(in crate::ui::client) fn contains_discarded(
        &self,
        ids: &std::collections::HashSet<uuid::Uuid>,
    ) -> bool {
        self.rows.iter().any(|r| ids.contains(&r.id))
    }

    fn list(book: &Book) -> Self {
        book.retry();
        let data = book.records();
        let message = if data.is_err() || book.dirty() {
            "Private storage unavailable · r retry · keep this client open".into()
        } else {
            String::new()
        };
        let rows = data.unwrap_or_else(|_| {
            book.pages
                .borrow()
                .iter()
                .filter_map(|p| {
                    let page = p.borrow();
                    (page.live && page.dirty).then(|| page.record.clone())
                })
                .collect()
        });
        Self {
            rows,
            selected: 0,
            confirm: false,
            preview: None,
            message,
        }
    }

    pub(in crate::ui::client) fn frame(&self, w: usize, h: usize, theme: Theme) -> Frame {
        let record = self.rows.get(self.selected);
        let mut headings = vec!["Private drafts".to_owned()];
        let mut details = vec![];
        if !self.message.is_empty() {
            headings.push(self.message.clone());
        }
        if let Some(record) = record {
            if self.confirm {
                let revision = record
                    .revision
                    .map(|id| id.to_string()[..8].to_owned())
                    .unwrap_or_default();
                let revision = format!("revision {revision}");
                let heading = format!("{} · {revision}", record.label());
                headings = vec![
                    "Discard draft? [y/N]".into(),
                    if layout::clip(&heading, w) == heading {
                        heading
                    } else {
                        revision
                    },
                ];
            }
            details.push(record.destination());
            if let Some(offset) = self.preview {
                let text = layout::wrap_lines(&record.text, w, false);
                let mut lines = headings
                    .into_iter()
                    .map(|s| layout::clip(&s, w))
                    .collect::<Vec<_>>();
                let room = h.saturating_sub(lines.len() + 1);
                lines.extend(text.into_iter().skip(offset).take(room));
                lines.push(layout::muted(&layout::clip(
                    "Read only · j/k scroll · D discard · Esc back",
                    w,
                )));
                lines.truncate(h);
                return (lines, None);
            }
        } else if self.message.is_empty() {
            headings.push("No private drafts".into());
        }
        let labels = self
            .rows
            .iter()
            .map(|record| format!("{} · {}", record.label(), layout::inline(&record.text)))
            .collect::<Vec<_>>();
        let keys: &[&str] = if self.confirm {
            &["y discard everywhere", "n cancel"]
        } else {
            &[
                "j/k select",
                "Enter review",
                "D discard",
                "r retry",
                "Esc back",
            ]
        };
        (
            layout::chooser(
                &headings,
                &labels,
                self.selected,
                &details,
                keys,
                (w, h),
                theme,
            ),
            None,
        )
    }
}

impl ClientWindow {
    pub(in crate::ui::client) fn show_drafts(&mut self, discard: bool) -> Result<()> {
        let mut recovery = Recovery::list(&self.drafts);
        if discard {
            let Screen::Thread(reader) = &self.screen else {
                anyhow::bail!("Select a draft in :Drafts and press D")
            };
            let active = reader
                .composer
                .as_ref()
                .map(|d| d.id())
                .or(reader.closed_draft);
            let target = Target::thread(&reader.data, reader.data.summary.pending_request.as_ref());
            recovery.selected = recovery
                .rows
                .iter()
                .position(|row| match active {
                    Some(id) => row.id == id,
                    None => !row.conflict && row.target == target,
                })
                .ok_or_else(|| anyhow::anyhow!("No matching draft · select one in :Drafts"))?;
            recovery.confirm = true;
        }
        self.recovery = Some(recovery);
        Ok(())
    }

    pub(in crate::ui::client) async fn recovery_key(
        &mut self,
        key: Key,
        api: &Api<'_>,
        plugins: &plug::Client,
    ) {
        let Some(mut dialog) = self.recovery.take() else {
            return;
        };
        if dialog.confirm {
            self.notice = if key == Key::Char('y') {
                match self.drafts.discard(&dialog.rows[dialog.selected]) {
                    Ok(()) => "Draft discarded".into(),
                    Err(error) => error.to_string(),
                }
            } else {
                "Discard cancelled".into()
            };
            return;
        }
        if let Some(offset) = &mut dialog.preview {
            match key {
                Key::Down | Key::Char('j') => *offset = offset.saturating_add(1),
                Key::Up | Key::Char('k') => *offset = offset.saturating_sub(1),
                Key::Char('D') => {
                    dialog.preview = None;
                    dialog.confirm = true;
                }
                Key::Esc | Key::Char('q') => {
                    dialog.preview = None;
                    dialog.message.clear();
                }
                _ => {}
            }
        } else {
            match key {
                Key::Esc | Key::Char('q') => return,
                Key::Char('r') => dialog = Recovery::list(&self.drafts),
                Key::Down | Key::Char('j') => {
                    dialog.selected = (dialog.selected + 1).min(dialog.rows.len().saturating_sub(1))
                }
                Key::Up | Key::Char('k') => dialog.selected = dialog.selected.saturating_sub(1),
                Key::Char('D') if !dialog.rows.is_empty() => dialog.confirm = true,
                Key::Enter if !dialog.rows.is_empty() => {
                    let record = &dialog.rows[dialog.selected];
                    match self.recover(record, api, plugins).await {
                        Ok(()) => return,
                        Err(_) => {
                            dialog.message =
                                "Original target unavailable or draft changed · read only".into();
                            dialog.preview = Some(0);
                        }
                    }
                }
                _ => {}
            }
        }
        self.recovery = Some(dialog);
    }

    async fn recover(
        &mut self,
        record: &Record,
        api: &Api<'_>,
        plugins: &plug::Client,
    ) -> Result<()> {
        ensure!(
            self.drafts
                .records()?
                .iter()
                .any(|r| r.id == record.id && r.revision == record.revision),
            "Draft changed"
        );
        match &record.target {
            Target::New {
                session,
                name,
                directory,
                host,
                ..
            } => {
                Target::check_placement(api, session, host.as_deref()).await?;
                let return_to = match &self.screen {
                    Screen::Thread(reader) => Some(reader.key.clone()),
                    _ => None,
                };
                self.remember_reader();
                self.screen = Screen::New {
                    bound_workspace: None,
                    session: session.clone(),
                    name: name.clone(),
                    directory: directory.clone(),
                    return_to,
                    picker: None,
                    confirmed_host: None,
                    commands: None,
                    draft: self.drafts.attach(record.clone(), true),
                };
            }
            Target::First { thread, .. }
            | Target::Reply { thread, .. }
            | Target::Answer { thread, .. } => {
                let started = Instant::now();
                let ReaderUpdate::Full(mut data, menu) =
                    Conversation::load(api, thread, true, None).await?
                else {
                    anyhow::bail!("Missing thread snapshot");
                };
                let answer = record.target.check(&data)?;
                data.focus_question(answer.as_ref());
                self.install_reader(thread.clone(), *data, menu, started);
                let Screen::Thread(reader) = &mut self.screen else {
                    unreachable!()
                };
                reader.answer_to = answer;
                reader.selection = reader.answer_to.clone().map(Selection::Request);
                reader.data.focus_question(reader.answer_to.as_ref());
                reader.attach_draft(self.drafts.attach(record.clone(), true));
            }
        }
        self.pending = None;
        plugins.leave_panel(self);
        self.notice.clear();
        Ok(())
    }
}
