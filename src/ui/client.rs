mod command_line;
mod native;
mod panes;
mod plug;
mod refresh;
use super::{
    autopilot::{Details as PilotDetails, Panel as PilotPanel},
    commands::{self, Picker as CommandPicker},
    dashboard::{self, Panel},
    layout::{self, Theme, clip, fields, wrap_lines},
    live,
    parallax::Parallax,
    prompt_editor,
    sessions::{Deletion, Sessions},
    terminal::{self, Shortcut, Shortcuts, Terminal},
    thread::{Anchor, Entry, ThreadFrame, ThreadView},
};
use crate::{
    api::{self, Api},
    catalog::{ParkDraft, Session, SessionName},
    config::Config,
    hosts::{HostInfo, HostPanel, Placement},
    model::{
        Control, Provider, ProviderSettings, State, ThreadSummary, check_text,
        lifecycle::{PendingRequest, RequestKind, Status},
        now,
    },
    plugins::runtime::Navigation,
    provider::{Decision, RequestReply, commands as agent_commands},
    tmux::handoff::{Origin, Settings},
    workspaces::{Browser as WorkspaceBrowser, Choice, Projects},
    worktrees::git::Checkout,
};
use anyhow::{Result, ensure};
use crossterm::{
    event::{self, Event, KeyCode as Key, KeyEvent, KeyEventKind, KeyModifiers},
    terminal::{size, window_size},
};
use native::Draft;
use panes::{Axis, Panes, Rect};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

const REFRESH: Duration = Duration::from_millis(500);
const LAST_SESSION: &str = "last-session.json";
pub(super) type Frame = (Vec<String>, Option<(usize, usize)>);

enum Input<'a> {
    Field(&'a mut String),
    Draft(&'a mut Draft),
}

impl Input<'_> {
    fn edit(self, edit: impl FnOnce(&mut String)) {
        match self {
            Self::Field(text) => edit(text),
            Self::Draft(draft) => draft.edit(edit),
        }
    }

    fn paste(mut self, text: &str) -> Result<()> {
        if let Self::Draft(draft) = &mut self
            && draft.paste(text)?
        {
            return Ok(());
        }
        self.edit(|s| s.push_str(&text.replace("\r\n", "\n").replace('\r', "\n")));
        Ok(())
    }
}

struct ExternalPrompt<'a> {
    draft: &'a mut Draft,
    previous: Option<&'a str>,
    question: Option<&'a str>,
}

impl ExternalPrompt<'_> {
    fn edit(self, origin: Option<&Origin>) -> Result<()> {
        self.draft.edit(|draft| {
            prompt_editor::Prompt {
                draft,
                previous: self.previous,
                question: self.question,
            }
            .edit(origin)
        })
    }
}

pub(super) fn edit_text(text: &mut String, key: KeyEvent) {
    match key.code {
        Key::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => text.clear(),
        Key::Char(c)
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            text.push(c)
        }
        Key::Backspace => {
            if let Some((end, _)) = text.grapheme_indices(true).next_back() {
                text.truncate(end);
            }
        }
        _ => {}
    }
}

fn address(s: &ThreadSummary) -> String {
    format!("{}/{}", s.execution_host, s.thread_id)
}

fn session_key(s: &ThreadSummary) -> String {
    format!("{}/{}", s.session_host, s.session_id)
}

fn thread_target(s: &ThreadSummary) -> [(&'static str, String); 2] {
    [("thread", address(s)), ("session", session_key(s))]
}

fn session_panel<'a>(row: &'a ThreadSummary, ancestors: &[String]) -> Panel<'a> {
    // Parent sessions are managed upstream. Their local work remains visible here.
    if ancestors.contains(&row.session_host) {
        Panel::Host(&row.execution_host)
    } else {
        Panel::Session {
            host: &row.session_host,
            id: &row.session_id,
        }
    }
}

struct Conversation {
    revision: Option<Uuid>,
    autopilot: PilotDetails,
    summary: ThreadSummary,
    active_turn_id: Option<String>,
    entries: Vec<Entry>,
    questions: Vec<PendingRequest>,
    saved_draft: bool,
    can_configure: bool,
    provider_settings: ProviderSettings,
    default_provider: Option<Provider>,
    command_context: agent_commands::CommandContext,
    location: String,
    working_directory: Option<PathBuf>,
}

enum ReaderUpdate {
    Full(Box<Conversation>, Option<agent_commands::Menu>),
    Checkout(Option<Checkout>, Option<String>),
}

impl Conversation {
    fn focus_question(&mut self, preferred: Option<&PendingRequest>) {
        if let Some(question) = preferred
            .filter(|r| self.questions.contains(r))
            .or_else(|| self.questions.last())
        {
            self.summary.pending_request = Some(question.clone());
        }
    }

    fn question_index(&self) -> Option<usize> {
        let current = self.summary.pending_request.as_ref()?;
        self.questions.iter().position(|q| q == current)
    }

    fn last_agent_message(&self) -> Option<&str> {
        self.entries.iter().rev().find_map(|entry| match entry {
            Entry::Agent(text) | Entry::Result { text, .. } if !text.trim().is_empty() => {
                Some(text.as_str())
            }
            _ => None,
        })
    }

    fn needs_first_prompt(&self) -> bool {
        !self.saved_draft && !self.autopilot.has_goal() && self.summary.status == Status::Parked
    }

    fn untouched(&self) -> bool {
        self.needs_first_prompt()
            && !self.summary.archived
            && self.entries.is_empty()
            && self.active_turn_id.is_none()
            && self.questions.is_empty()
            && self.summary.pending_request.is_none()
            && self.summary.result_id.is_none()
            && self.summary.activity.is_none()
            && self.summary.activity_at.is_none()
    }

    fn set_location(&mut self, checkout: Option<Checkout>, error: Option<String>) {
        let directory = &self.command_context.directory;
        self.working_directory = error.is_none().then(|| directory.clone());
        self.location = match (checkout, error) {
            (Some(tree), _) => format!(
                "{} · {}",
                tree.branch.as_deref().unwrap_or("detached HEAD"),
                directory.display()
            ),
            (_, Some(error)) => format!("{} · {error}", directory.display()),
            _ => directory.display().to_string(),
        };
    }

    async fn load(
        api: &Api<'_>,
        key: &str,
        with_menu: bool,
        since: Option<Uuid>,
    ) -> Result<ReaderUpdate> {
        #[derive(serde::Deserialize)]
        struct Snapshot {
            reader_revision: Option<Uuid>,
            summary: ThreadSummary,
            default_provider: Option<Provider>,
            command_menu: Option<agent_commands::Menu>,
            checkout: Option<Checkout>,
            checkout_error: Option<String>,
        }
        let mut request = api
            .get("/status")
            .query(&[("thread", key), ("reader", "true")]);
        if with_menu {
            request = request.query(&[("command_menu", true)]);
        } else if let Some(revision) = since {
            request = request.query(&[("since", revision)]);
        }
        // Read metadata without buffering the flattened event log in serde.
        // Older daemons omit the revision and always return the full state.
        let body = api::body(request).await?;
        let Snapshot {
            reader_revision,
            summary,
            default_provider,
            command_menu,
            checkout,
            checkout_error,
        } = serde_json::from_str(&body)?;
        ensure!(address(&summary) == key, "orb returned a different thread");
        if !with_menu && since.is_some() && since == reader_revision {
            return Ok(ReaderUpdate::Checkout(checkout, checkout_error));
        }
        let state: State = serde_json::from_str(&body)?;
        drop(body);
        ensure!(state.thread == key, "orb returned a different thread");
        let mut data = Self {
            revision: reader_revision,
            command_context: agent_commands::CommandContext::new(
                &state,
                default_provider.unwrap_or_default(),
            ),
            autopilot: PilotDetails::from_thread(&state, &summary),
            summary,
            questions: crate::catalog::optional_questions(&state)
                .cloned()
                .collect(),
            can_configure: state.can_configure_provider(),
            active_turn_id: state.active.as_ref().map(|turn| turn.id.clone()),
            provider_settings: state.provider_settings.clone(),
            default_provider,
            saved_draft: state.draft.is_some(),
            location: String::new(),
            working_directory: None,
            entries: live::transcript(state),
        };
        data.set_location(checkout, checkout_error);
        Ok(ReaderUpdate::Full(Box::new(data), command_menu))
    }
}

struct Reader {
    pilot_panel: PilotPanel,
    commands: CommandPicker,
    command_output: Option<commands::Output>,
    key: String,
    data: Conversation,
    loaded_at: Instant,
    view: ThreadView<Draft>,
    shown: Option<ThreadFrame>,
    // Capture the request when composing begins, even if a new snapshot arrives.
    answer_to: Option<PendingRequest>,
    selected_question: Option<PendingRequest>,
    native: bool,
}

impl Reader {
    fn has_agent_commands(&self) -> bool {
        matches!(
            self.data
                .provider_settings
                .provider
                .or(self.data.default_provider),
            Some(Provider::Codex | Provider::Pi)
        )
    }

    fn load_commands(&mut self, api: &Api<'_>, refresh: bool) {
        let mut request = api
            .get(agent_commands::PATH)
            .query(&self.target())
            .timeout(agent_commands::TIMEOUT + Duration::from_secs(5));
        if refresh {
            request = request.header(reqwest::header::CACHE_CONTROL, "no-cache");
        }
        self.commands.refresh(request);
    }

    async fn sync_commands(&mut self, api: &Api<'_>) {
        let visible = self.command_output.is_none()
            && matches!(self.pilot_panel, PilotPanel::Closed)
            && self.answer_to.is_none()
            && !self.view.reply_parked
            && self.view.draft.as_ref().is_some_and(|text| {
                !text.active() && commands::command_text(text, self.has_agent_commands())
            });
        if visible {
            self.commands
                .update(self.view.draft.as_deref().unwrap(), false)
                .await;
            if !self.view.selecting_command {
                self.commands.reset();
                if self.has_agent_commands()
                    && self.data.working_directory.is_some()
                    && !self.commands.reusable()
                {
                    self.load_commands(api, false);
                }
            }
        }
        self.view.selecting_command = visible;
    }

    async fn command_key(
        &mut self,
        api: &Api<'_>,
        key: KeyEvent,
        notice: &mut String,
    ) -> Result<bool> {
        if !matches!(self.pilot_panel, PilotPanel::Closed) || self.answer_to.is_some() {
            return Ok(false);
        }
        if self.view.draft.is_none()
            && key.code == Key::Char('/')
            && self.view.reply_key != Some('/')
            && !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            self.view.draft = Some(Draft::Plain("/".into()));
            return Ok(true);
        }
        if !self.view.selecting_command {
            return Ok(false);
        }
        if key.code == Key::Char('r') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.load_commands(api, true);
            return Ok(true);
        }
        let Some(text) = &mut self.view.draft else {
            return Ok(false);
        };
        let menu = &mut self.commands;
        match key.code {
            Key::Up => menu.move_by(text, -1),
            Key::Down => menu.move_by(text, 1),
            Key::Enter | Key::Tab => match menu.choose(text, key.code == Key::Tab).await? {
                commands::Choice::Edit(next) => text.edit(|s| *s = next),
                commands::Choice::Run(command) => {
                    let output: String = api::json(
                        api.post(agent_commands::PATH)
                            .query(&self.target())
                            .json(&command)
                            .timeout(agent_commands::TIMEOUT + Duration::from_secs(5)),
                    )
                    .await?;
                    if output.contains('\n') {
                        self.command_output = Some(commands::Output::new(&command.name, output));
                    } else {
                        *notice = output;
                    }
                    self.view.draft = None;
                    self.refresh(api, true).await?;
                    if self.native
                        && self.view.first_prompt
                        && self.data.can_configure
                        && (command.provider == Provider::Codex
                            || agent_commands::directory_command(&command.name))
                    {
                        self.view.draft = Some(Draft::default());
                    }
                }
            },
            Key::F(4 | 5) => {}
            _ => {
                menu.reset();
                return Ok(false);
            }
        }
        Ok(true)
    }

    async fn refresh(&mut self, api: &Api<'_>, with_menu: bool) -> Result<()> {
        let started = Instant::now();
        let next = Conversation::load(api, &self.key, with_menu, None).await?;
        self.apply_snapshot(started, next, with_menu);
        Ok(())
    }

    fn apply_snapshot(&mut self, started: Instant, update: ReaderUpdate, with_menu: bool) {
        self.loaded_at = started;
        let was_available = self.data.working_directory.is_some();
        let (context_changed, menu) = match update {
            ReaderUpdate::Checkout(checkout, error) => {
                self.data.set_location(checkout, error);
                (false, None)
            }
            ReaderUpdate::Full(mut next, menu) => {
                next.focus_question(self.answer_to.as_ref().or(self.selected_question.as_ref()));
                if next.summary.pending_request.is_some()
                    && next.summary.pending_request != self.data.summary.pending_request
                {
                    self.view.request_arrived();
                }
                let changed = self.data.command_context != next.command_context;
                self.shown = None;
                self.data = *next;
                self.view.first_prompt &= self.data.needs_first_prompt();
                (changed, menu)
            }
        };
        if context_changed || was_available != self.data.working_directory.is_some() {
            let menu = menu.or_else(|| {
                (!with_menu).then(|| {
                    self.data
                        .command_context
                        .builtins(self.data.working_directory.is_some())
                })
            });
            self.commands = CommandPicker::new(menu, started);
            self.view.selecting_command = false;
        }
    }

    fn pilot_key(&self, key: char) -> char {
        if self.view.reply_key == Some(key) {
            key.to_ascii_uppercase()
        } else {
            key
        }
    }

    fn navigation(&self, width: usize, switch: Option<&str>, at_bottom: bool) -> Vec<String> {
        let mut hints = Vec::new();
        if self.data.questions.len() > 1 && self.view.draft.is_none() {
            hints.push("Tab next question".into());
        }
        let active = self.data.active_turn_id.is_some();
        if self.view.draft.is_none() || self.view.reply_parked {
            if !at_bottom {
                hints.push("Esc to bottom".into());
            } else if active {
                hints.push("Esc interrupt".into());
            }
        }
        if self.answer_to.is_none() && !self.view.selecting_command {
            hints.push("/ commands".into());
        }
        if self.data.can_configure {
            let selected = super::provider::description(
                &self.data.provider_settings,
                self.data.default_provider,
            );
            hints.push(format!("F2 provider · {selected}"));
        }
        if self.view.draft.is_none() {
            hints.push(
                if self.native {
                    "q close tab"
                } else if active || !at_bottom {
                    "Backspace dashboard"
                } else {
                    "Esc dashboard"
                }
                .into(),
            );
            let pilot = &self.data.autopilot;
            if width >= 80 || pilot.has_goal() {
                hints.push(format!("{} Autopilot", self.pilot_key('a')));
            }
            let (key, action) = pilot.control();
            if pilot.has_goal() || key == 'r' {
                hints.push(format!("{} {action}", self.pilot_key(key)));
            }
        }
        if let Some(key) = switch {
            hints.push(format!("{key} switch view"));
        }
        if self.view.draft.is_none() {
            hints.push(if width < 64 { "?" } else { "? keys" }.into());
            if width >= 120 {
                hints.push(clip(&self.data.location, width - 2 * layout::gutter(width)));
            }
        }
        hints
    }

    fn frame(
        &mut self,
        w: usize,
        h: usize,
        theme: Theme,
        switch: Option<&str>,
        parallax: Option<&mut Parallax>,
    ) -> Frame {
        let title = || {
            if let Some(request) = &self.answer_to {
                format!("Answer / {}", request.text)
            } else {
                let action = if self.view.first_prompt {
                    "Prompt"
                } else {
                    "Reply"
                };
                format!("{action} / {}", self.data.summary.thread_name)
            }
        };
        if let Some(draft) = &mut self.view.draft
            && let Some(frame) = draft.frame(title, (w, h), theme)
        {
            return frame;
        }
        self.view.question_position = self
            .data
            .question_index()
            .map(|i| (i + 1, self.data.questions.len()));
        let margin = layout::gutter(w);
        let suggestions = self
            .view
            .draft
            .as_deref()
            .filter(|_| self.view.selecting_command)
            .map(|text| {
                self.commands
                    .rows(text, w - 2 * margin, h.saturating_sub(5).min(5), theme)
            })
            .unwrap_or_default();
        // The footer takes up transcript rows. If scrolling or reflow changes
        // the Esc action, update its hint using the already wrapped transcript.
        let previous = self.shown.take();
        let at_bottom = previous.as_ref().is_none_or(ThreadFrame::at_bottom);
        let render = |at_bottom, previous| {
            self.view.render_cached(
                &self.data.summary,
                &self.data.entries,
                (w, h - suggestions.len()),
                theme,
                &self.navigation(w, switch, at_bottom),
                previous,
            )
        };
        let mut frame = render(at_bottom, previous);
        if frame.at_bottom() != at_bottom {
            frame = render(frame.at_bottom(), Some(frame));
        }
        if let Some(mark) = parallax
            && self.view.first_prompt
            && self.data.untouched()
            && !self.view.selecting_command
            && !self.view.reply_parked
            && self.answer_to.is_none()
            && self.view.draft.as_deref().is_none_or(str::is_empty)
        {
            frame.paint_padding(w, |lines, width| mark.paint(lines, width));
        }
        let mut lines = std::mem::take(&mut frame.lines);
        let cursor = frame.cursor;
        let insert = cursor.map_or(lines.len(), |(row, _)| row + 1);
        lines.splice(
            insert..insert,
            suggestions
                .into_iter()
                .map(|line| format!("{}{line}", " ".repeat(margin))),
        );
        self.shown = Some(frame);
        (lines, cursor)
    }

    async fn command(&self, api: &Api<'_>, action: Control) -> Result<()> {
        api::body(api.control(action).query(&self.target())).await?;
        Ok(())
    }

    fn begin_reply(&mut self) -> bool {
        if !matches!(self.pilot_panel, PilotPanel::Closed)
            || self.view.draft.is_some()
            || (self.data.saved_draft && self.data.summary.pending_request.is_none())
            || self
                .data
                .summary
                .pending_request
                .as_ref()
                .is_some_and(|r| r.kind == RequestKind::Approval)
        {
            return false;
        }
        self.answer_to = self.data.summary.pending_request.clone();
        if self.answer_to.is_some() {
            self.view.focus_attention();
        }
        self.view.draft = Some(Draft::default());
        true
    }

    async fn autopilot_key(&mut self, api: &Api<'_>, key: KeyEvent, height: usize) -> Result<bool> {
        if self.view.draft.is_some() {
            return Ok(false);
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            // Only editing keys pass through to the shared text editor. A
            // modified Enter must never submit a hidden conversation action.
            return Ok(match self.pilot_panel {
                PilotPanel::Closed => false,
                PilotPanel::Details { .. } => true,
                PilotPanel::Edit(_) => matches!(key.code, Key::Enter | Key::Esc | Key::F(4 | 5)),
            });
        }
        let code = match (&self.pilot_panel, key.code) {
            (PilotPanel::Closed, Key::Char(c)) => {
                let Some(key) = ['a', 'p', 'r']
                    .into_iter()
                    .find(|&key| self.pilot_key(key) == c)
                else {
                    return Ok(false);
                };
                Key::Char(key)
            }
            (_, code) => code,
        };
        let action = match (&mut self.pilot_panel, code) {
            (PilotPanel::Edit(form), Key::Enter) => {
                let Some(action) = form.advance()? else {
                    return Ok(true);
                };
                action
            }
            (PilotPanel::Edit(form), Key::BackTab) => {
                form.back();
                return Ok(true);
            }
            (PilotPanel::Edit(_), Key::Esc) | (PilotPanel::Closed, Key::Char('a')) => {
                self.pilot_panel = PilotPanel::Details { scroll: 0 };
                return Ok(true);
            }
            (PilotPanel::Edit(_), code) => return Ok(matches!(code, Key::F(4) | Key::F(5))),
            (_, Key::Char('p')) => Control::Pause,
            (_, Key::Char('r')) => Control::Resume,
            (PilotPanel::Details { .. }, Key::Char('g')) => {
                self.pilot_panel = PilotPanel::Edit(Default::default());
                return Ok(true);
            }
            (PilotPanel::Details { .. }, Key::Esc | Key::Char('a')) => {
                self.pilot_panel = PilotPanel::Closed;
                return Ok(true);
            }
            (PilotPanel::Details { scroll }, code) => {
                match code {
                    Key::Up => *scroll = scroll.saturating_sub(1),
                    Key::Down => *scroll = scroll.saturating_add(1),
                    Key::PageUp => *scroll = scroll.saturating_sub(height.max(1)),
                    Key::PageDown => *scroll = scroll.saturating_add(height.max(1)),
                    Key::Char('q') => return Ok(false),
                    _ => {}
                }
                return Ok(true);
            }
            _ => return Ok(false),
        };
        self.command(api, action).await?;
        if matches!(self.pilot_panel, PilotPanel::Edit(_)) {
            self.pilot_panel = PilotPanel::Closed;
        }
        self.refresh(api, false).await?;
        Ok(true)
    }

    fn target(&self) -> [(&str, String); 2] {
        thread_target(&self.data.summary)
    }

    async fn respond(
        &self,
        api: &Api<'_>,
        request: &PendingRequest,
        decision: Decision,
    ) -> Result<()> {
        let reply = RequestReply {
            turn_id: request.turn_id.clone(),
            id: request.id.clone(),
            decision,
        };
        api::body(api.respond(reply).query(&self.target())).await?;
        Ok(())
    }

    async fn send_text(&mut self, api: &Api<'_>) -> Result<()> {
        let text = self
            .view
            .draft
            .as_deref()
            .expect("composer is open")
            .to_owned();
        check_text(&text)?;
        if let Some(request) = &self.answer_to {
            let current = self.data.summary.pending_request.as_ref();
            ensure!(
                current.is_some_and(|r| r.turn_id == request.turn_id && r.id == request.id),
                "This question has closed. Press Esc to discard the answer."
            );
            self.respond(api, request, Decision::Answer { text })
                .await?;
        } else {
            ensure!(
                self.data.summary.pending_request.is_none(),
                "A request arrived while you were writing. Press Esc to review it."
            );
            self.command(api, Control::FollowUp { text }).await?;
        }
        self.view.draft = None;
        self.answer_to = None;
        Ok(())
    }
}

enum Screen {
    List,
    Workspaces(WorkspaceBrowser),
    CreateSession(SessionName),
    RenameThread {
        target: [(&'static str, String); 2],
        name: String,
        previous: Box<Screen>,
    },
    Delete(Deletion),
    Pairs(super::pairs::Picker),
    Provider {
        form: super::provider::Form,
        previous: Box<Screen>,
    },
    New {
        session: String,
        name: String,
        return_to: Option<String>,
        text: Draft,
        directory: PathBuf,
        request_id: Uuid,
        provider_settings: ProviderSettings,
        picker: Option<HostChoice>,
    },
    Thread(Box<Reader>),
}

struct HostChoice {
    host: String,
    send: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListMode {
    Active,
    Hosts,
    Sessions,
    Members,
}

#[derive(Default)]
enum ReaderPrefix {
    #[default]
    Idle,
    Pending,
    Browsing(Box<Reader>),
}

impl ReaderPrefix {
    async fn show_list(&mut self, app: &mut Dashboard, api: &Api<'_>, config: &Config) {
        let Screen::Thread(reader) = std::mem::replace(&mut app.screen, Screen::List) else {
            unreachable!("only a thread reader arms the session list")
        };
        let previous_session = std::mem::replace(
            &mut app.sessions.selected,
            session_key(&reader.data.summary),
        );
        *self = match app.open_session(api, config).await {
            Ok(()) => Self::Browsing(reader),
            Err(error) => {
                app.sessions.selected = previous_session;
                app.screen = Screen::Thread(reader);
                app.notice = error.to_string();
                Self::Idle
            }
        };
    }

    async fn resolve(
        &mut self,
        app: &mut Dashboard,
        api: &Api<'_>,
        config: &Config,
        action: Shortcut,
    ) -> Option<Shortcut> {
        if matches!(self, Self::Pending) && matches!(action, Shortcut::Unbound) {
            self.show_list(app, api, config).await;
        }
        if let Self::Browsing(reader) = std::mem::take(self) {
            // Chords still act on the original reader. Navigation uses the visible rows.
            app.screen = Screen::Thread(reader);
            if matches!(
                action,
                Shortcut::Unbound | Shortcut::SelectIndex(_) | Shortcut::Prefix
            ) {
                app.remember_reader();
                app.screen = Screen::List;
            }
            if matches!(action, Shortcut::Unbound) {
                return None;
            }
        }
        if matches!(action, Shortcut::Prefix)
            && !app.help
            && matches!(app.screen, Screen::Thread(_))
            && app.focused_thread().is_some()
        {
            *self = Self::Pending;
        }
        Some(action)
    }
}

struct Dashboard {
    plug: plug::Pane,
    parallax: Parallax,
    pending: Option<refresh::Pending>,
    screen: Screen,
    reader_views: HashMap<String, (ThreadView<Draft>, Option<PendingRequest>)>,
    starting_directory: PathBuf,
    rows: Vec<ThreadSummary>,
    hosts: Vec<HostInfo>,
    selected: String,
    current_thread: String,
    // The last session entered in this pane, independent of picker highlights.
    last_session: Option<String>,
    list_mode: ListMode,
    archived_threads: bool,
    sessions: Sessions,
    ancestors: Vec<String>,
    scroll: usize,
    notice: String,
    connection_error: String,
    native_reader: Option<bool>,
    settings: Settings,
    has_tmux_target: bool,
    can_quit: bool,
    own_status_line: bool,
    workspace: Option<String>,
    empty_sessions: Vec<Session>,
    help: bool,
}

impl Dashboard {
    fn new(
        config: &Config,
        settings: Settings,
        directory: Option<PathBuf>,
        native_reader: Option<bool>,
        attached: bool,
    ) -> Self {
        Self {
            plug: plug::Pane::new(),
            parallax: Parallax::new(terminal::tmux_style(&settings.window_style)),
            pending: None,
            has_tmux_target: attached,
            can_quit: !attached,
            own_status_line: attached || std::env::var_os("TMUX").is_none(),
            settings,
            native_reader,
            workspace: None,
            empty_sessions: vec![],
            help: false,
            screen: Screen::List,
            reader_views: HashMap::new(),
            starting_directory: directory
                .map(|path| config.workspace.join(path))
                .unwrap_or_else(|| config.workspace.clone()),
            rows: vec![],
            hosts: vec![],
            selected: String::new(),
            current_thread: String::new(),
            last_session: None,
            list_mode: ListMode::Active,
            archived_threads: false,
            sessions: Sessions::default(),
            ancestors: config
                .parent
                .as_ref()
                .map(|p| p.path.clone())
                .unwrap_or_default(),
            scroll: 0,
            notice: String::new(),
            connection_error: String::new(),
        }
    }

    fn sibling(&self, config: &Config) -> Self {
        let mut app = Self::new(config, self.settings.clone(), None, None, !self.can_quit);
        app.has_tmux_target = self.has_tmux_target;
        app.starting_directory = self.starting_directory.clone();
        app.workspace = self.workspace.clone();
        app.selected = self.selected.clone();
        app.last_session.clone_from(&self.last_session);
        if let Screen::Thread(reader) = &self.screen {
            app.sessions.selected = session_key(&reader.data.summary);
            app.list_mode = ListMode::Members;
        } else {
            app.sessions.selected = self.sessions.selected.clone();
            app.list_mode = self.list_mode;
            app.sessions.archived = self.sessions.archived;
        }
        app
    }

    fn selected_index(&self) -> Option<usize> {
        self.rows.iter().position(|s| address(s) == self.selected)
    }

    fn focused_thread(&self) -> Option<&ThreadSummary> {
        match &self.screen {
            Screen::Thread(reader)
                if reader.command_output.is_none()
                    && matches!(reader.pilot_panel, PilotPanel::Closed) =>
            {
                Some(&reader.data.summary)
            }
            Screen::List if self.list_mode != ListMode::Sessions => {
                self.selected_index().map(|i| &self.rows[i])
            }
            _ => None,
        }
    }

    fn rename_thread(&mut self) {
        if self.help {
            return;
        }
        if let Some(thread) = self.focused_thread() {
            self.screen = Screen::RenameThread {
                target: thread_target(thread),
                name: thread.thread_name.clone(),
                previous: Box::new(std::mem::replace(&mut self.screen, Screen::List)),
            };
            self.notice.clear();
        }
    }

    fn current_session(&self) -> Option<(String, &str)> {
        let row = match &self.screen {
            Screen::Thread(reader) => Some(&reader.data.summary),
            Screen::New { session, name, .. } => return Some((session.clone(), name)),
            _ if matches!(self.list_mode, ListMode::Sessions | ListMode::Members) => {
                return self
                    .sessions
                    .current()
                    .map(|s| (s.key(), s.session_name.as_str()));
            }
            _ => self.selected_index().map(|i| &self.rows[i]),
        };
        row.map(|r| (session_key(r), r.session_name.as_str()))
            .or_else(|| {
                self.empty_sessions
                    .first()
                    .map(|s| (s.key(), s.session_name.as_str()))
            })
    }

    fn show_sessions(&mut self) {
        self.sessions.feedback = None;
        if let Some((key, _)) = self.current_session() {
            self.sessions.archived = self.sessions.records.get(&key).is_some_and(|s| s.archived);
            self.sessions.selected = key;
        } else if matches!(self.list_mode, ListMode::Active | ListMode::Hosts) {
            self.sessions.archived = false;
        }
        self.remember_reader();
        self.screen = Screen::List;
        self.archived_threads = false;
        self.list_mode = ListMode::Sessions;
    }

    async fn refresh(&mut self, api: &Api<'_>, config: &Config) -> Result<()> {
        self.pending = None;
        match &mut self.screen {
            Screen::List
            | Screen::New {
                picker: Some(_), ..
            } => self.refresh_list(api, config, self.list_mode).await?,
            Screen::Pairs(picker) => picker.refresh(api).await?,
            Screen::Thread(reader) => {
                reader.refresh(api, false).await?;
                if self.plug.needs_list() {
                    self.refresh_list(api, config, self.list_mode).await?;
                }
            }
            Screen::New { .. }
            | Screen::RenameThread { .. }
            | Screen::Provider { .. }
            | Screen::Workspaces(_)
            | Screen::CreateSession(_)
            | Screen::Delete(_) => {}
        }
        Ok(())
    }

    async fn initial_list(&mut self, api: &Api<'_>, config: &Config) -> Result<()> {
        let list = refresh::List::load(api).await?;
        // Check the saved address against the same snapshot used for the first frame.
        if let Ok(bytes) = std::fs::read(config.directory.join(LAST_SESSION))
            && let Ok(key) = serde_json::from_slice::<String>(&bytes)
            && let Some(session) = list
                .records
                .get(&key)
                .or_else(|| list.local.iter().find(|s| s.key() == key))
            && !session.archived
            && session.deletion_pending.is_none()
        {
            self.sessions.selected = key;
            self.list_mode = ListMode::Members;
        }
        self.apply_list(config, self.list_mode, list)
    }

    fn save_last_session(&self, config: &Config) -> Result<()> {
        if let Some(key) = &self.last_session {
            let lock = config.lock_navigation()?;
            crate::store::write_snapshot(&config.directory.join(LAST_SESSION), &lock, key)?;
        }
        Ok(())
    }

    async fn refresh_list(&mut self, api: &Api<'_>, config: &Config, mode: ListMode) -> Result<()> {
        self.pending = None;
        self.apply_list(config, mode, refresh::List::load(api).await?)
    }

    fn apply_list(
        &mut self,
        config: &Config,
        mode: ListMode,
        mut list: refresh::List,
    ) -> Result<()> {
        // Project the same active workspace before narrowing the built-in list to
        // a particular session, tab or archive. No raw host panel crosses into Lua.
        // A missing workspace map must never broaden a scoped pane. In All
        // sessions, unreadable metadata should not prevent opening a reader.
        let projects = if self.workspace.is_some() {
            Projects::load(config)?
        } else if self.plug.needs_workspace_names() {
            Projects::load(config).unwrap_or_default()
        } else {
            Projects::default()
        };
        let visible = list
            .visible(&projects, self.workspace.as_deref())
            .map(|(row, online, workspace)| plug::summary(row, online, workspace))
            .collect();
        self.plug.observe(visible);
        if mode != ListMode::Hosts {
            list.sort_by_session(&self.ancestors);
        }
        self.hosts = list.hosts;
        self.sessions.records = list.records;
        let mut rows = list.rows;
        let local = list.local;
        match mode {
            ListMode::Active => rows.retain(|row| {
                !self
                    .sessions
                    .records
                    .get(&session_key(row))
                    .is_some_and(|s| s.archived)
            }),
            ListMode::Sessions => {}
            ListMode::Members => rows.retain(|row| session_key(row) == self.sessions.selected),
            ListMode::Hosts => {}
        }
        if mode != ListMode::Sessions {
            rows.retain(|row| row.archived == self.archived_threads);
        }
        // Keep standalone catalog references visible, but use the owner's record
        // whenever it is in the tree (including its last offline observation).
        self.empty_sessions = self
            .sessions
            .records
            .values()
            .chain(
                local
                    .iter()
                    .filter(|s| !self.sessions.records.contains_key(&s.key())),
            )
            .filter(|s| {
                let visible = match mode {
                    ListMode::Active => !s.archived && !self.ancestors.contains(&s.session_host),
                    ListMode::Members => s.key() == self.sessions.selected,
                    _ => false,
                };
                visible
                    && !self.archived_threads
                    && !rows
                        .iter()
                        .any(|r| r.session_host == s.session_host && r.session_id == s.session_id)
            })
            .cloned()
            .collect();
        if let Some(workspace) = &self.workspace {
            rows.retain(|row| projects.owner(&session_key(row)) == workspace);
            self.empty_sessions
                .retain(|s| projects.owner(&s.key()) == workspace);
            self.sessions.visible = Some(
                self.sessions
                    .records
                    .keys()
                    .filter(|key| projects.owner(key) == workspace)
                    .cloned()
                    .collect(),
            );
        } else {
            self.sessions.visible = None;
        }
        if mode == ListMode::Sessions {
            self.sessions.reconcile();
        }
        self.rows = rows;
        if self.selected_index().is_none()
            && let Some(first) = self.rows.first()
        {
            self.selected = address(first);
        }
        Ok(())
    }

    async fn next_thread(
        &mut self,
        api: &Api<'_>,
        config: &Config,
        status: Status,
    ) -> Result<bool> {
        // A direct reader may never have shown the dashboard. Search a fresh
        // workspace snapshot without replacing the pane's list or selection.
        let mut list = refresh::List::load(api).await?;
        if self.list_mode != ListMode::Hosts {
            list.sort_by_session(&self.ancestors);
        }
        let workspace = self.workspace.clone();
        let projects = if workspace.is_some() {
            Projects::load(config)?
        } else {
            Projects::default()
        };
        let rows: Vec<_> = list.visible(&projects, workspace.as_deref()).collect();
        let current = match &self.screen {
            Screen::Thread(reader) => rows.iter().position(|(row, ..)| address(row) == reader.key),
            _ => None,
        };
        let (before, after) = match current {
            Some(i) => (&rows[..i], &rows[i + 1..]),
            None => (&rows[..0], &rows[..]),
        };
        for &(row, online, _) in after.iter().chain(before) {
            if !online || row.status != status {
                continue;
            }
            let opened = self
                .open_if(api, address(row), |latest| {
                    // The request may have closed while the reader was loading.
                    if latest.status != status
                        || latest.archived
                        || session_key(latest) != session_key(row)
                    {
                        return Ok(false);
                    }
                    if let Some(name) = &workspace {
                        return Ok(Projects::load(config)?.owner(&session_key(latest)) == name);
                    }
                    Ok(true)
                })
                .await?;
            if opened {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn open(&mut self, api: &Api<'_>, key: String) -> Result<()> {
        self.open_if(api, key, |_| Ok(true)).await?;
        Ok(())
    }

    async fn open_if(
        &mut self,
        api: &Api<'_>,
        key: String,
        accept: impl FnOnce(&ThreadSummary) -> Result<bool>,
    ) -> Result<bool> {
        if matches!(&self.screen, Screen::Thread(reader) if reader.key == key) {
            return Ok(false);
        }
        self.pending = None;
        let started = Instant::now();
        let ReaderUpdate::Full(mut data, menu) = Conversation::load(api, &key, true, None).await?
        else {
            anyhow::bail!("missing initial reader snapshot");
        };
        if !accept(&data.summary)? {
            return Ok(false);
        }
        self.remember_reader();
        self.selected.clone_from(&key);
        self.current_thread.clone_from(&key);
        self.last_session = Some(session_key(&data.summary));
        let (mut view, answer_to) = self.reader_views.remove(&key).unwrap_or_default();
        data.focus_question(answer_to.as_ref());
        if data.summary.pending_request.is_some() {
            view.request_arrived();
        }
        view.selecting_command = false;
        view.reply_key = Some(self.settings.reply);
        view.first_prompt = data.needs_first_prompt();
        if self.native_reader == Some(true) && view.first_prompt {
            view.draft.get_or_insert_default();
        }
        self.screen = Screen::Thread(Box::new(Reader {
            key,
            data: *data,
            loaded_at: started,
            view,
            shown: None,
            pilot_panel: PilotPanel::Closed,
            commands: CommandPicker::new(menu, started),
            command_output: None,
            answer_to,
            selected_question: None,
            native: self.native_reader.is_some(),
        }));
        Ok(true)
    }

    fn remember_reader(&mut self) {
        if let Screen::Thread(reader) = &mut self.screen {
            self.reader_views.insert(
                reader.key.clone(),
                (std::mem::take(&mut reader.view), reader.answer_to.take()),
            );
        }
    }

    async fn open_session(&mut self, api: &Api<'_>, config: &Config) -> Result<()> {
        self.refresh_list(api, config, ListMode::Members).await?;
        self.list_mode = ListMode::Members;
        self.last_session = Some(self.sessions.selected.clone());
        self.scroll = 0;
        self.sessions.archived = self
            .sessions
            .records
            .get(&self.sessions.selected)
            .is_some_and(|s| s.archived);
        Ok(())
    }

    async fn open_index(&mut self, api: &Api<'_>, config: &Config, index: usize) -> Result<()> {
        if self.help {
            return Ok(());
        }
        match &self.screen {
            Screen::List if self.list_mode == ListMode::Sessions => {
                if let Some(key) = self.sessions.key_at(index) {
                    self.sessions.selected = key;
                    self.open_session(api, config).await?;
                }
                return Ok(());
            }
            Screen::List => {}
            Screen::Thread(reader) if matches!(reader.pilot_panel, PilotPanel::Closed) => {
                // Use the last displayed numbers until the list is shown again.
                // Direct readers and newly sent threads may never have had a list.
                if self.selected_index().is_none() {
                    let mode = if self.list_mode == ListMode::Sessions {
                        self.sessions.selected = session_key(&reader.data.summary);
                        ListMode::Members
                    } else {
                        self.list_mode
                    };
                    self.refresh_list(api, config, mode).await?;
                }
            }
            _ => return Ok(()),
        }
        if let Some(row) = self.rows.get(index) {
            self.open(api, address(row)).await?;
        }
        Ok(())
    }

    fn list_frame(&mut self, host: &str, w: usize, h: usize, theme: Theme) -> Frame {
        let at = now();
        let offline = |name: &str| {
            let host = self.hosts.iter().find(|h| h.host == name && !h.online)?;
            Some(match host.last_contact {
                Some(t) => format!("offline · last contact {}", layout::age(t, at)),
                None => "offline · never contacted".into(),
            })
        };
        if self.list_mode == ListMode::Sessions {
            return (
                self.sessions
                    .frame(host, &self.rows, &self.settings, (w, h), theme, offline),
                None,
            );
        }
        let focus = dashboard::ThreadFocus {
            selected: self.selected.split_once('/'),
            current: self.current_thread.split_once('/'),
        };
        let mut body = Vec::new();
        if self.archived_threads {
            body.push(clip(
                if self.rows.is_empty() {
                    "No archived threads"
                } else {
                    "Archived threads"
                },
                w,
            ));
        }
        let mut highlight = None;
        let mut numbers = self.settings.base_index..;
        let mut panel = |threads: &[ThreadSummary], scope: Panel| {
            if !body.is_empty() {
                body.push(String::new());
            }
            let rows = scope.threads(threads).zip(&mut numbers);
            let (lines, range) = dashboard::panel_rows(rows, scope, focus, w, at, theme, offline);
            if let Some(range) = range {
                highlight = Some(body.len() + range.start..body.len() + range.end);
            }
            body.extend(lines);
        };
        if self.list_mode == ListMode::Hosts {
            for host in &self.hosts {
                panel(&self.rows, Panel::Host(&host.host));
            }
        } else {
            for group in self.rows.chunk_by(|a, b| {
                session_panel(a, &self.ancestors) == session_panel(b, &self.ancestors)
            }) {
                panel(group, session_panel(&group[0], &self.ancestors));
            }
            for session in &self.empty_sessions {
                if !body.is_empty() {
                    body.push(String::new());
                }
                body.push(layout::muted(&clip(
                    &format!("{} / {}", session.session_host, session.session_name),
                    w,
                )));
                body.push(layout::muted(&clip("  No threads", w)));
            }
        }
        if body.is_empty() {
            let empty = match &self.workspace {
                Some(project) => format!(
                    "{} · No sessions",
                    if project.is_empty() {
                        "Unassigned"
                    } else {
                        project
                    }
                ),
                None => "No active sessions".into(),
            };
            body.push(clip(&empty, w));
        }
        let mut hints = Vec::new();
        if !self.rows.is_empty() {
            hints.push("digit / Enter open".into());
            hints.push(if self.archived_threads {
                "r restore".into()
            } else {
                terminal::archive_hint(&self.settings).unwrap_or_else(|| "a archive".into())
            });
        }
        hints.push(
            if self.archived_threads {
                "A active"
            } else {
                "A archived"
            }
            .into(),
        );
        if self.has_tmux_target {
            hints.push(format!(
                "{} switch view",
                self.settings.sequence(&self.settings.toggle)
            ));
        }
        if self.list_mode == ListMode::Members {
            hints.push("Esc sessions".into());
        } else {
            hints.push("s sessions".into());
        }
        let new_key = if self.has_tmux_target {
            self.settings.sequence(&self.settings.new_window)
        } else {
            "n".into()
        };
        let new_item = if self.current_session().is_some() {
            "thread"
        } else {
            "session"
        };
        hints.push(format!("{new_key} new {new_item}"));
        if self.list_mode != ListMode::Members && w >= 60 {
            hints.push(
                if self.list_mode == ListMode::Hosts {
                    "Tab sessions"
                } else {
                    "Tab host"
                }
                .into(),
            );
        }
        if w >= 80 && self.rows.len() > 1 {
            hints.push("p pairs".into());
        }
        hints.push("? keys".into());
        let mut footer = layout::shortcuts(hints, w);
        footer.truncate(h.saturating_sub(1));
        let room = h.saturating_sub(footer.len());
        if let Some(range) = highlight {
            self.scroll = self
                .scroll
                .max(range.end.saturating_sub(room))
                .min(range.start);
        }
        self.scroll = self.scroll.min(body.len().saturating_sub(room));
        let mut lines: Vec<_> = body.into_iter().skip(self.scroll).take(room).collect();
        lines.resize(room, String::new());
        lines.extend(footer);
        lines.truncate(h);
        (lines, None)
    }

    fn frame(
        &mut self,
        config: &Config,
        (w, h): (usize, usize),
        theme: Theme,
        plugins: &plug::Client,
        origin_x: usize,
        closing: bool,
    ) -> Frame {
        if w == 0 || h == 0 {
            return (vec![], None);
        }
        let hosts = if self.connection_error.is_empty() {
            self.hosts.as_slice()
        } else {
            &[]
        };
        let popup = self.plug.popup(w, h);
        let (width, height) = popup.as_ref().map_or((w, h), plug::popup::Popup::size);
        if let Some(mut frame) = self
            .plug
            .frame(plugins, &self.notice, hosts, width, height, theme)
        {
            self.plug.command_frame(&mut frame, width);
            if let Some(popup) = popup {
                let background = self.screen_frame(config, w, h, theme, plugins, false);
                return popup.compose(background, frame, origin_x, theme);
            }
            return frame;
        }
        let show_mark = !closing && !self.plug.overlay() && self.connection_error.is_empty();
        let mut frame = self.screen_frame(config, w, h, theme, plugins, show_mark);
        self.plug.command_frame(&mut frame, w);
        frame
    }

    fn screen_frame(
        &mut self,
        config: &Config,
        w: usize,
        h: usize,
        theme: Theme,
        plugins: &plug::Client,
        show_mark: bool,
    ) -> Frame {
        let switch = (self.has_tmux_target || self.native_reader.is_some())
            .then(|| self.settings.sequence(&self.settings.toggle));
        let reader = !self.help
            && matches!(&self.screen, Screen::Thread(r) if r.command_output.is_none() && matches!(r.pilot_panel, PilotPanel::Closed));
        let plugin_text = if h >= 7
            && self.connection_error.is_empty()
            && (reader || (!self.help && matches!(self.screen, Screen::List)))
        {
            self.plug.statusline(plugins, w)
        } else {
            None
        };
        let status = if self.own_status_line && h >= 8 {
            Some(self.status_line(
                config.host(),
                w,
                theme,
                plugin_text.as_deref().unwrap_or_default(),
            ))
        } else {
            plugin_text.map(|text| {
                let space = w.saturating_sub(text.width());
                let margin = layout::gutter(w).min(space);
                let label = " ".repeat(margin) + &text + &" ".repeat(space - margin);
                layout::paint(&label, theme.on_surface(theme.active_label).bold())
            })
        };
        let h = h - usize::from(status.is_some());
        let margin = if reader { 0 } else { layout::gutter(w) };
        let w = w - 2 * margin;
        let top = usize::from(!reader && h >= 17);
        let h = h - top;
        let message = if self.connection_error.is_empty() {
            &self.notice
        } else {
            &self.connection_error
        };
        let message = if message.is_empty() && self.plug.newer() {
            "New plugin lock available · :Plug reload"
        } else {
            message
        };
        // Even a one-row pane must leave the active editor a cursor cell.
        let message =
            (!message.is_empty() && (h > 1 || !self.editing_draft())).then(|| clip(message, w));
        let h = h.saturating_sub(usize::from(message.is_some()));
        let parallax = show_mark.then_some(&mut self.parallax);
        let (mut lines, cursor) = if self.help {
            (self.help_lines(w, theme), None)
        } else {
            match &mut self.screen {
                Screen::List => self.list_frame(config.host(), w, h, theme),
                Screen::Workspaces(browser) => browser.frame(w, h, theme, self.settings.base_index),
                Screen::CreateSession(draft) => layout::name_form(
                    "New session",
                    "Session name",
                    &draft.name,
                    "Enter create | Esc cancel",
                    w,
                    h,
                    theme,
                ),
                Screen::RenameThread { name, .. } => layout::name_form(
                    "Rename thread",
                    "Thread name",
                    name,
                    "Enter save | Ctrl+U clear | Esc cancel",
                    w,
                    h,
                    theme,
                ),
                Screen::Delete(dialog) => (dialog.frame(w, h), None),
                Screen::Pairs(picker) => (picker.frame(w, h), None),
                Screen::Provider { form, .. } => form.frame(w, h, theme),
                Screen::New {
                    picker: Some(choice),
                    name,
                    session,
                    provider_settings,
                    ..
                } => {
                    let owner = session
                        .split_once('/')
                        .map_or(config.host(), |(host, _)| host);
                    let hosts: Vec<_> = self
                        .hosts
                        .iter()
                        .filter(|p| p.online || p.host == choice.host)
                        .collect();
                    let selected = hosts
                        .iter()
                        .position(|p| p.host == choice.host)
                        .unwrap_or(0);
                    let labels: Vec<_> = hosts
                        .iter()
                        .map(|p| {
                            let detail = if !p.online {
                                " (unavailable)"
                            } else if p.host == config.host() {
                                " (this machine)"
                            } else {
                                ""
                            };
                            format!("{}{detail}", p.host)
                        })
                        .collect();
                    let lines = layout::chooser(
                        &[
                            "Run this thread on".into(),
                            format!("Session {name} on {owner}"),
                        ],
                        &labels,
                        selected,
                        &[format!(
                            "Provider · {}",
                            super::provider::description(
                                provider_settings,
                                hosts.get(selected).and_then(|host| host.default_provider)
                            )
                        )],
                        &["↑/↓ select", "F2 provider", "Enter confirm", "Esc cancel"],
                        (w, h),
                        theme,
                    );
                    (lines, None)
                }
                Screen::New {
                    name,
                    directory,
                    text,
                    provider_settings,
                    ..
                } => text
                    .frame(|| format!("New thread / {name}"), (w, h), theme)
                    .unwrap_or_else(|| {
                        compose_frame(
                            (name, directory),
                            text,
                            provider_settings,
                            config,
                            (w, h),
                            theme,
                            parallax,
                        )
                    }),
                Screen::Thread(reader) if reader.command_output.is_some() => {
                    reader.command_output.as_mut().unwrap().frame(w, h, theme)
                }
                Screen::Thread(reader) => match &mut reader.pilot_panel {
                    PilotPanel::Details { scroll } => {
                        reader.data.autopilot.frame(scroll, w, h, now(), theme)
                    }
                    PilotPanel::Edit(form) => form.frame(w, h, theme),
                    PilotPanel::Closed => reader.frame(w, h, theme, switch.as_deref(), parallax),
                },
            }
        };
        lines.resize(h, String::new());
        if let Some(message) = message {
            lines.push(message);
        }
        layout::inset(&mut lines, margin);
        if top > 0 {
            lines.insert(0, String::new());
        }
        lines.extend(status);
        (lines, cursor.map(|(row, col)| (row + top, col + margin)))
    }

    fn help_lines(&self, w: usize, theme: Theme) -> Vec<String> {
        let b = &self.settings;
        let mut keys = vec![
            format!("{} switch view", b.sequence(&b.toggle)),
            format!("{} sessions", b.sequence(&b.sessions)),
            format!("{} workspaces", b.sequence(&b.workspace)),
            format!("{} compose a reply", b.reply),
            "F3 edit draft with Vim keys · F3 return".into(),
            "Ctrl+G edit prompt in $EDITOR".into(),
            "↑/↓ select or scroll".into(),
        ];
        if let Some(chord) = terminal::new_thread_hint(b) {
            keys.insert(1, format!("{chord} new thread"));
        }
        let mut lines = vec![
            layout::paint(&clip("Keyboard shortcuts", w), theme.active_label.bold()),
            String::new(),
        ];
        if self.native_reader.is_none() {
            keys.extend([
                b.sequence(r#"% split right · " split below"#),
                b.sequence("arrows focus pane · o cycle"),
                b.sequence("z zoom · x close pane"),
            ]);
            keys.push(format!(
                "{} open numbered row or switch threads",
                b.sequence("digit")
            ));
            if let Some(thread) = self.focused_thread() {
                keys.push(format!("{} rename thread", b.sequence(",")));
                if !thread.archived
                    && let Some(hint) = terminal::archive_hint(b)
                {
                    keys.push(format!("{hint} thread"));
                }
                if matches!(self.screen, Screen::Thread(_)) {
                    keys.push(b.sequence("show threads in this session"));
                }
            } else if matches!(self.screen, Screen::List)
                && self.list_mode == ListMode::Sessions
                && !self.sessions.archived
                && let Some(hint) = terminal::archive_hint(b)
            {
                keys.push(format!("{hint} session"));
            }
        }
        if let Screen::Thread(r) = &self.screen {
            keys.push(
                if r.data.summary.archived {
                    "F6 restore thread"
                } else {
                    "F6 archive thread"
                }
                .into(),
            );
            keys.push("Esc to bottom when scrolled up".into());
            if r.data.active_turn_id.is_some() {
                keys.push("Esc interrupt turn at bottom".into());
            }
            if !r.native {
                keys.push("Backspace dashboard".into());
            }
            if r.data.questions.len() > 1 {
                keys.push("Tab next question".into());
            }
            keys.push("/ commands · /cd <path> change directory".into());
            if r.data.can_configure {
                keys.push("F2 choose provider and model".into());
            }
            keys.push(format!("{} Autopilot", r.pilot_key('a')));
            let (key, action) = r.data.autopilot.control();
            keys.push(format!("{} {action}", r.pilot_key(key)));
            lines.extend(layout::wrap(&format!("Checkout · {}", r.data.location), w));
            if r.data.autopilot.has_goal() {
                lines.extend(layout::wrap(&r.data.autopilot.status(now()), w));
            }
            lines.push(String::new());
        } else {
            keys.extend([
                "Tab hosts / sessions".into(),
                "a archive · r restore".into(),
                "A active / archived threads".into(),
                "p pairs".into(),
                "n new".into(),
            ]);
        }
        if self.can_quit {
            let quit = if self.native_reader.is_some() {
                "q close tab"
            } else {
                "q quit"
            };
            keys.push(quit.into());
        }
        keys.extend(
            self.plug
                .help(self.native_reader.is_none().then_some(&self.settings)),
        );
        keys.push("Esc close help".into());
        lines.extend(fields(keys, w));
        lines
    }

    fn status_line(&self, host: &str, width: usize, theme: Theme, plugin: &str) -> String {
        let selected = self
            .selected_index()
            .map(|i| self.rows[i].session_name.as_str());
        let (scope, view) = match &self.screen {
            Screen::Thread(r) => (
                Some(r.data.summary.session_name.as_str()),
                r.data.summary.thread_name.as_str(),
            ),
            Screen::New { name, .. } => (Some(name.as_str()), "new thread"),
            Screen::List if self.list_mode == ListMode::Sessions => {
                (self.workspace.as_deref(), "sessions")
            }
            Screen::List if self.list_mode == ListMode::Members => (
                self.sessions.current().map(|s| s.session_name.as_str()),
                "orbmux",
            ),
            Screen::Workspaces(_) => (self.workspace.as_deref(), "workspaces"),
            _ => (selected.or(self.workspace.as_deref()), "orbmux"),
        };
        let right = if plugin.is_empty() {
            clip(host, width / 2)
        } else if plugin.width() + host.width() + 2 < width {
            format!("{plugin}  {host}")
        } else {
            plugin.to_owned()
        };
        let available = width.saturating_sub(right.width() + 1);
        let tab = clip(&format!("{view}*"), available);
        let prefix = scope
            .filter(|s| !s.is_empty())
            .map_or_else(String::new, |name| {
                clip(&format!("[{name}]  "), available - tab.width())
            });
        let gap = " ".repeat(width - prefix.width() - tab.width() - right.width());
        if matches!(self.screen, Screen::Thread(_)) {
            let active = theme.on_surface(theme.active_label).bold();
            format!(
                "{}{}{gap}{}",
                layout::muted(&prefix),
                layout::paint(&tab, active),
                layout::muted(&right)
            )
        } else {
            layout::highlight(&format!("{prefix}{tab}{gap}{right}"), width)
        }
    }

    fn external_prompt(&mut self) -> Option<ExternalPrompt<'_>> {
        if self.help {
            return None;
        }
        match &mut self.screen {
            Screen::New {
                picker: None, text, ..
            } => Some(ExternalPrompt {
                draft: text,
                previous: None,
                question: None,
            }),
            Screen::Thread(reader)
                if reader.command_output.is_none()
                    && matches!(reader.pilot_panel, PilotPanel::Closed) =>
            {
                if reader.view.draft.is_none() && !reader.begin_reply() {
                    return None;
                }
                reader.view.reply_parked = false;
                Some(ExternalPrompt {
                    draft: reader.view.draft.as_mut()?,
                    previous: reader.data.last_agent_message(),
                    question: reader.answer_to.as_ref().map(|r| r.text.as_str()),
                })
            }
            _ => None,
        }
    }

    fn editing_draft(&self) -> bool {
        match &self.screen {
            Screen::New { text, .. } => text.active(),
            Screen::Thread(reader) => reader.view.draft.as_ref().is_some_and(Draft::active),
            _ => false,
        }
    }

    fn editor(&mut self) -> Option<Input<'_>> {
        match &mut self.screen {
            Screen::New {
                picker: None, text, ..
            } => Some(Input::Draft(text)),
            Screen::New { .. } => None,
            Screen::Provider { form, .. } => form.input().map(Input::Field),
            Screen::CreateSession(draft) => Some(Input::Field(&mut draft.name)),
            Screen::RenameThread { name, .. } => Some(Input::Field(name)),
            Screen::Thread(reader)
                if reader.command_output.is_some() || reader.view.reply_parked =>
            {
                None
            }
            Screen::Thread(reader) => match &mut reader.pilot_panel {
                PilotPanel::Edit(form) => Some(Input::Field(form.input())),
                PilotPanel::Closed => reader.view.draft.as_mut().map(Input::Draft),
                PilotPanel::Details { .. } => None,
            },
            Screen::List | Screen::Pairs(_) | Screen::Workspaces(_) | Screen::Delete(_) => None,
        }
    }

    async fn park(&mut self, api: &Api<'_>, config: &Config, send: bool) -> Result<()> {
        let Screen::New {
            session,
            name,
            text,
            directory,
            request_id,
            picker,
            provider_settings,
            ..
        } = &self.screen
        else {
            return Ok(());
        };
        check_text(text)?;
        let host = picker.as_ref().map_or(config.host(), |p| p.host.as_str());
        // /cd opens an empty reader just like a new tmux thread. Resolve remote
        // paths and home directories on the selected execution host.
        let cd = text
            .strip_prefix("/cd")
            .filter(|tail| tail.is_empty() || tail.starts_with(char::is_whitespace))
            .map(agent_commands::directory_argument)
            .transpose()?;
        let local = host == config.host();
        let directory = match cd {
            Some(path) if local && !path.starts_with("~") && !path.starts_with("$HOME") => {
                Some(directory.join(path))
            }
            Some(path) => Some(path.to_owned()),
            None => local.then(|| directory.clone()),
        };
        let empty = cd.is_some();
        let title = if empty {
            "New thread".into()
        } else {
            clip(text.trim().lines().next().unwrap_or(""), 60)
        };
        let draft = ParkDraft {
            session: session.clone(),
            session_name: Some(name.clone()),
            name: title,
            directory,
            provider_settings: provider_settings.clone(),
            private_checkout: None,
            text: if empty {
                String::new()
            } else {
                text.to_string()
            },
        };
        let placement = Placement {
            host: Some(host.into()),
            request_id: (!empty).then_some(*request_id),
            empty_thread_id: empty.then_some(*request_id),
        };
        let saved: ThreadSummary =
            api::json(api.post("/threads").query(&placement).json(&draft)).await?;
        self.archived_threads = false;
        self.selected = address(&saved);
        // Once parked, a failed send or refresh must never create a second thread.
        self.screen = Screen::List;
        if send || empty {
            self.open(api, self.selected.clone()).await?;
            if let Screen::Thread(reader) = &mut self.screen {
                if empty {
                    self.notice = format!("Working directory · {}", reader.data.location);
                    reader.begin_reply();
                } else {
                    reader.command(api, Control::Send).await?;
                }
            }
        }
        self.refresh(api, config).await
    }

    fn create_session_form(&mut self, config: &Config) {
        self.screen = Screen::CreateSession(SessionName {
            session: format!("{}/{}", config.host(), Uuid::new_v4()),
            name: String::new(),
        });
    }

    async fn create_session(&mut self, config: &Config, api: &Api<'_>) -> Result<()> {
        let Screen::CreateSession(draft) = &self.screen else {
            return Ok(());
        };
        check_text(&draft.name)?;
        if let Err(err) = api::body(api.post("/sessions").json(draft)).await {
            // Retry under the same ID if the first response or membership write was lost.
            let existing: Result<Session> = api::json(
                api.get("/sessions/lookup")
                    .query(&[("session", &draft.session)]),
            )
            .await;
            if !existing.is_ok_and(|s| s.key() == draft.session && s.session_name == draft.name) {
                return Err(err);
            }
        }
        if let Some(project) = self.workspace.as_deref().filter(|p| !p.is_empty()) {
            Projects::add(config, &draft.session, project)?;
        }
        self.sessions.selected.clone_from(&draft.session);
        self.last_session = Some(draft.session.clone());
        self.sessions.archived = false;
        self.list_mode = ListMode::Members;
        self.screen = Screen::List;
        self.refresh(api, config).await
    }

    async fn new_thread(&mut self, api: &Api<'_>, config: &Config) -> Result<()> {
        let Some((session, name)) = self.current_session() else {
            self.create_session_form(config);
            return Ok(());
        };
        let name = name.to_owned();
        let directory = if session
            .split_once('/')
            .is_some_and(|(owner, _)| owner == config.host())
        {
            let record: Session =
                api::json(api.get("/sessions/lookup").query(&[("session", &session)])).await?;
            record
                .checkouts
                .get(config.host())
                .unwrap_or(&self.starting_directory)
                .clone()
        } else {
            self.starting_directory.clone()
        };
        let return_to = match &self.screen {
            Screen::Thread(reader) => Some(reader.key.clone()),
            Screen::New { return_to, .. } => return_to.clone(),
            _ => None,
        };
        self.remember_reader();
        self.last_session = Some(session.clone());
        self.screen = Screen::New {
            session,
            name,
            return_to,
            text: Draft::default(),
            directory,
            request_id: Uuid::new_v4(),
            provider_settings: ProviderSettings::default(),
            picker: None,
        };
        Ok(())
    }

    fn choose_provider(&mut self, config: &Config) {
        let (settings, default) = match &self.screen {
            Screen::New {
                provider_settings,
                picker,
                ..
            } => {
                let default = match picker {
                    Some(choice) => self
                        .hosts
                        .iter()
                        .find(|h| h.host == choice.host)
                        .and_then(|h| h.default_provider),
                    None => config.children.is_empty().then_some(config.provider),
                };
                (provider_settings, default)
            }
            Screen::Thread(reader)
                if reader.data.can_configure
                    && matches!(reader.pilot_panel, PilotPanel::Closed) =>
            {
                (&reader.data.provider_settings, reader.data.default_provider)
            }
            _ => return,
        };
        let form = super::provider::Form::new(settings, default);
        let previous = Box::new(std::mem::replace(&mut self.screen, Screen::List));
        self.screen = Screen::Provider { form, previous };
    }

    async fn key(
        &mut self,
        api: &Api<'_>,
        config: &Config,
        key: KeyEvent,
        h: usize,
    ) -> Result<bool> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && key.code == Key::Char('c') {
            return Ok(true);
        }
        self.notice.clear();
        if let Screen::Thread(reader) = &mut self.screen
            && let Some(output) = &mut reader.command_output
        {
            if output.key(key.code) {
                reader.command_output = None;
            }
            return Ok(false);
        }
        self.sessions.feedback = None;
        if let Screen::Workspaces(browser) = &mut self.screen {
            let choice = browser.key(config, key, self.settings.base_index)?;
            if !matches!(choice, Choice::Stay) {
                if let Choice::Select(project) = choice {
                    self.plug.reset();
                    self.workspace = project;
                    self.archived_threads = false;
                    self.list_mode = ListMode::Active;
                }
                self.screen = Screen::List;
                self.refresh(api, config).await?;
            }
            return Ok(false);
        }
        if let Screen::Delete(dialog) = &mut self.screen {
            if dialog.key(api, key.code, h).await? {
                self.sessions.feedback = dialog.completion_notice();
                self.screen = Screen::List;
                self.refresh(api, config).await?;
            }
            return Ok(false);
        }
        if self.help {
            self.help = false;
            return Ok(false);
        }
        if let Screen::RenameThread {
            target,
            name,
            previous,
        } = &mut self.screen
        {
            match key.code {
                Key::Enter => {
                    check_text(name)?;
                    api::body(
                        api.control(Control::RenameThread { name: name.clone() })
                            .query(target),
                    )
                    .await?;
                }
                Key::Esc => {}
                _ => {
                    edit_text(name, key);
                    return Ok(false);
                }
            }
            self.screen = std::mem::replace(previous.as_mut(), Screen::List);
            self.refresh(api, config).await?;
            return Ok(false);
        }
        if let Screen::Provider { form, previous } = &mut self.screen {
            match form.key(key)? {
                super::provider::Action::Stay => return Ok(false),
                super::provider::Action::Cancel => {}
                super::provider::Action::Save(settings) => match previous.as_mut() {
                    Screen::New {
                        provider_settings, ..
                    } => *provider_settings = settings,
                    Screen::Thread(reader) => {
                        reader
                            .command(api, Control::ConfigureProvider { settings })
                            .await?
                    }
                    _ => unreachable!("provider settings belong to a draft"),
                },
            }
            self.screen = std::mem::replace(previous.as_mut(), Screen::List);
            self.refresh(api, config).await?;
            return Ok(false);
        }
        if key.code == Key::F(2) {
            self.choose_provider(config);
            return Ok(false);
        }
        if let Screen::Thread(reader) = &mut self.screen {
            if reader.command_key(api, key, &mut self.notice).await? {
                return Ok(false);
            }
            let reply_key = key.code == Key::Char(self.settings.reply)
                && !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
            if reader.view.reply_parked && (reply_key || key.code == Key::Enter) {
                reader.view.reply_parked = false;
                if reply_key {
                    return Ok(false);
                }
            }
            if (reply_key && reader.begin_reply()) || reader.autopilot_key(api, key, h).await? {
                return Ok(false);
            }
        }
        if let Screen::New {
            picker: Some(choice),
            ..
        } = &mut self.screen
        {
            match key.code {
                Key::Up | Key::Down | Key::Char('k' | 'j') => {
                    let hosts: Vec<_> = self
                        .hosts
                        .iter()
                        .filter(|p| p.online || p.host == choice.host)
                        .collect();
                    let i = hosts
                        .iter()
                        .position(|p| p.host == choice.host)
                        .unwrap_or(0);
                    let next = if matches!(key.code, Key::Up | Key::Char('k')) {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(hosts.len().saturating_sub(1))
                    };
                    if let Some(host) = hosts.get(next) {
                        choice.host.clone_from(&host.host);
                    }
                }
                Key::Enter => {
                    let send = choice.send;
                    self.park(api, config, send).await?;
                }
                Key::Esc => {
                    if let Screen::New { picker, .. } = &mut self.screen {
                        *picker = None;
                    }
                }
                _ => {}
            }
            return Ok(false);
        }
        if let Some(text) = self.editor() {
            match key.code {
                Key::Esc => match &mut self.screen {
                    Screen::Thread(r) => {
                        r.view.draft = None;
                        r.answer_to = None;
                    }
                    Screen::New {
                        return_to: Some(key),
                        ..
                    } => {
                        let key = std::mem::take(key);
                        self.screen = Screen::List;
                        self.open(api, key).await?;
                    }
                    _ => {
                        self.screen = Screen::List;
                        self.refresh(api, config).await?;
                    }
                },
                Key::Enter | Key::F(4) | Key::F(5) => {
                    if matches!(self.screen, Screen::CreateSession(_)) {
                        if key.code == Key::Enter {
                            self.create_session(config, api).await?;
                        }
                    } else if let Screen::Thread(r) = &mut self.screen {
                        if r.view.first_prompt {
                            let text = r.view.draft.as_deref().unwrap().to_owned();
                            r.command(
                                api,
                                Control::FirstPrompt {
                                    text,
                                    send: key.code == Key::Enter,
                                },
                            )
                            .await?;
                            r.view.first_prompt = false;
                            r.view.draft = None;
                            self.refresh(api, config).await?;
                        } else if key.code == Key::F(5) {
                            check_text(r.view.draft.as_deref().unwrap())?;
                            r.view.reply_parked = true;
                        } else if key.code == Key::Enter {
                            r.send_text(api).await?;
                            self.refresh(api, config).await?;
                        }
                    } else {
                        let send = key.code == Key::Enter;
                        if !config.children.is_empty()
                            && let Screen::New { picker, text, .. } = &mut self.screen
                        {
                            check_text(text)?;
                            *picker = Some(HostChoice {
                                host: config.host().into(),
                                send,
                            });
                            self.refresh(api, config).await?;
                        } else {
                            self.park(api, config, send).await?;
                        }
                    }
                }
                _ => text.edit(|s| edit_text(s, key)),
            }
            return Ok(false);
        }
        if key.code == Key::Char('q') {
            return Ok(true);
        }
        if key.code == Key::Char('?') {
            self.help = true;
            return Ok(false);
        }
        if matches!(self.screen, Screen::List) {
            if let Some(index) = terminal::list_index(key, self.settings.base_index) {
                self.open_index(api, config, index).await?;
                return Ok(false);
            }
            if let Key::Char(c @ ('a' | 'r')) = key.code {
                return self.change_archive(api, config, c == 'a').await;
            }
        }
        if matches!(self.screen, Screen::List) && self.list_mode == ListMode::Sessions {
            match key.code {
                Key::Char('n') => self.create_session_form(config),
                Key::Up | Key::Char('k') => self.sessions.move_selection(true),
                Key::Down | Key::Char('j') => self.sessions.move_selection(false),
                Key::Tab => {
                    self.sessions.archived = !self.sessions.archived;
                    self.sessions.reconcile();
                }
                Key::Char('d') if self.sessions.current().is_some() => {
                    self.screen = Screen::Delete(
                        Deletion::preview(api, self.sessions.selected.clone()).await?,
                    );
                }
                Key::Enter if self.sessions.current().is_some() => {
                    self.open_session(api, config).await?;
                }
                Key::Esc => {
                    self.list_mode = ListMode::Active;
                    self.refresh(api, config).await?;
                }
                _ => {}
            }
            return Ok(false);
        }
        match &mut self.screen {
            Screen::Workspaces(_)
            | Screen::CreateSession(_)
            | Screen::RenameThread { .. }
            | Screen::Provider { .. } => {
                unreachable!("handled before editor keys")
            }
            Screen::Pairs(picker) => match key.code {
                Key::Esc => self.screen = Screen::List,
                Key::Up | Key::Char('k') => picker.move_selection(true),
                Key::Down | Key::Char('j') => picker.move_selection(false),
                Key::Enter | Key::Char('u') => {
                    picker.change(api, key.code == Key::Enter).await?;
                    self.notice = if key.code == Key::Enter {
                        "Threads paired"
                    } else {
                        "Threads unpaired"
                    }
                    .into();
                    self.screen = Screen::List;
                }
                _ => {}
            },
            Screen::List => match key.code {
                Key::Char('A') => {
                    self.archived_threads = !self.archived_threads;
                    self.scroll = 0;
                    self.refresh(api, config).await?;
                }
                Key::Char('p') if self.selected_index().is_some() => {
                    self.screen = Screen::Pairs(
                        super::pairs::Picker::open(api, self.selected.clone()).await?,
                    );
                }
                Key::Esc if self.list_mode == ListMode::Members => {
                    self.archived_threads = false;
                    self.list_mode = ListMode::Sessions;
                    if let Some(s) = self.sessions.records.get(&self.sessions.selected) {
                        self.sessions.archived = s.archived;
                    }
                    self.refresh(api, config).await?;
                }
                Key::Up | Key::Char('k') | Key::Down | Key::Char('j') => {
                    if let Some(i) = self.selected_index() {
                        let next = if matches!(key.code, Key::Up | Key::Char('k')) {
                            i.saturating_sub(1)
                        } else {
                            (i + 1).min(self.rows.len() - 1)
                        };
                        self.selected = address(&self.rows[next]);
                    }
                }
                Key::Char('s') if self.list_mode != ListMode::Members => {
                    self.show_sessions();
                    self.refresh(api, config).await?;
                }
                Key::Tab if self.list_mode != ListMode::Members => {
                    self.list_mode = if self.list_mode == ListMode::Hosts {
                        ListMode::Active
                    } else {
                        ListMode::Hosts
                    };
                    self.scroll = 0;
                    self.refresh(api, config).await?;
                }
                Key::Enter if self.selected_index().is_some() => {
                    self.open(api, self.selected.clone()).await?
                }
                Key::Char('n') => {
                    self.new_thread(api, config).await?;
                }
                _ => {}
            },
            Screen::Thread(reader) => {
                let s = &reader.data.summary;
                let anchor = reader
                    .shown
                    .as_ref()
                    .map(|f| &f.anchor)
                    .unwrap_or(&Anchor::Latest);
                match key.code {
                    Key::Tab if reader.view.draft.is_none() && reader.data.questions.len() > 1 => {
                        if let Some(i) = reader.data.question_index() {
                            let questions = &reader.data.questions;
                            let next = questions[(i + 1) % questions.len()].clone();
                            reader.selected_question = Some(next.clone());
                            reader.data.summary.pending_request = Some(next);
                            reader.view.focus_attention();
                        }
                    }
                    Key::F(6) if reader.view.draft.is_none() => {
                        let archived = !s.archived;
                        return self.change_archive(api, config, archived).await;
                    }
                    Key::Esc if !reader.shown.as_ref().is_some_and(ThreadFrame::at_bottom) => {
                        reader.view.scroll_to_bottom();
                    }
                    Key::Esc | Key::Backspace => {
                        if key.code == Key::Esc
                            && let Some(turn_id) = reader.data.active_turn_id.clone()
                        {
                            reader.command(api, Control::Stop { turn_id }).await?;
                        } else if self.native_reader.is_none() {
                            self.screen = Screen::List;
                        } else {
                            return Ok(false);
                        }
                        self.refresh(api, config).await?;
                    }
                    Key::Enter | Key::Char('1' | '2')
                        if matches!(anchor, Anchor::Offscreen)
                            && (key.code == Key::Enter
                                || s.pending_request
                                    .as_ref()
                                    .is_some_and(|r| r.kind == RequestKind::Approval)) =>
                    {
                        reader.view.focus_attention();
                    }
                    Key::Enter if matches!(anchor, Anchor::Request(r) if r.kind == RequestKind::Question) =>
                    {
                        reader.begin_reply();
                    }
                    Key::Enter if reader.data.saved_draft => {
                        reader.command(api, Control::Send).await?;
                        self.refresh(api, config).await?;
                    }
                    Key::Enter
                        if matches!(anchor, Anchor::Latest) && s.status == Status::TurnFinished =>
                    {
                        reader.begin_reply();
                    }
                    Key::Enter => {
                        if let Anchor::Review(result_id) = anchor {
                            reader
                                .command(
                                    api,
                                    Control::Accept {
                                        result_id: *result_id,
                                    },
                                )
                                .await?;
                            self.refresh(api, config).await?;
                        }
                    }
                    Key::Char('1' | '2') => {
                        if let Anchor::Request(request) = anchor
                            && request.kind == RequestKind::Approval
                        {
                            let decision = match key.code {
                                Key::Char('1') if request.approval_choices.allow => {
                                    Decision::Approve
                                }
                                Key::Char('2') if request.approval_choices.decline => {
                                    Decision::Decline
                                }
                                _ => return Ok(false),
                            };
                            reader.respond(api, request, decision).await?;
                            self.refresh(api, config).await?;
                        }
                    }
                    Key::Up | Key::Down | Key::PageUp | Key::PageDown => {
                        if let Some(frame) = &reader.shown {
                            let page = frame.page_rows.max(1) as isize;
                            let delta = match key.code {
                                Key::Up => -1,
                                Key::Down => 1,
                                Key::PageUp => -page,
                                _ => page,
                            };
                            reader.view.scroll_by(frame, delta);
                        }
                    }
                    Key::Char('o') => {
                        if let Some(i) = reader
                            .shown
                            .as_ref()
                            .and_then(|f| f.nearest_tools(&reader.data.entries))
                        {
                            reader.view.toggle_tools(i);
                        }
                    }
                    _ => {}
                }
            }
            Screen::New { .. } => unreachable!("the new-thread composer handles its own keys"),
            Screen::Delete(_) => unreachable!("the deletion prompt handles its own keys"),
        }
        Ok(false)
    }

    async fn change_archive(
        &mut self,
        api: &Api<'_>,
        config: &Config,
        archived: bool,
    ) -> Result<bool> {
        if self.help || self.plug.overlay() {
            return Ok(false);
        }
        self.notice.clear();
        self.sessions.feedback = None;
        if matches!(self.screen, Screen::List) && self.list_mode == ListMode::Sessions {
            let Some(session) = self.sessions.current().filter(|s| s.archived != archived) else {
                return Ok(false);
            };
            let updated: Session = api::json(api.set_archived(session.key(), archived)).await?;
            let verb = if archived { "Archived" } else { "Restored" };
            self.sessions.archived = false;
            self.sessions.feedback = Some(format!(
                "{verb} {} / {}.",
                updated.session_host, updated.session_name
            ));
        } else if let Some(thread) = self.focused_thread().filter(|t| t.archived != archived) {
            api::body(
                api.control(Control::ArchiveThread { archived })
                    .query(&thread_target(thread)),
            )
            .await?;
            if self.native_reader.is_some() {
                if archived {
                    return Ok(true);
                }
            } else {
                self.remember_reader();
                self.screen = Screen::List;
                self.archived_threads = false;
            }
        } else {
            return Ok(false);
        }
        self.refresh(api, config).await?;
        Ok(false)
    }
}

fn compose_frame(
    (session, workspace): (&str, &Path),
    text: &str,
    settings: &ProviderSettings,
    config: &Config,
    (w, h): (usize, usize),
    theme: Theme,
    parallax: Option<&mut Parallax>,
) -> Frame {
    if w == 0 || h == 0 {
        return (vec![], None);
    }
    let local = config.children.is_empty();
    let provider = super::provider::description(settings, local.then_some(config.provider));
    let host = if local {
        config.host()
    } else {
        "Choose after Enter or F5"
    };
    let mut lines = vec![
        layout::paint(
            &clip(&format!("New thread / {session}"), w),
            theme.active_label.bold(),
        ),
        clip(&format!("Provider · {provider}"), w),
        clip(&format!("Host · {host}"), w),
        layout::muted(&clip(&workspace.display().to_string(), w)),
    ];
    let mut footer = fields(
        [
            "Enter send".into(),
            "F5 draft".into(),
            "F3 Vim".into(),
            "/cd <path> directory".into(),
            "F2 provider".into(),
            "Ctrl+G editor".into(),
            "Esc cancel".into(),
        ],
        w,
    );
    footer.truncate(h.saturating_sub(4));
    lines.truncate(h.saturating_sub(footer.len() + 1));
    let room = h - lines.len() - footer.len();
    let (prompt, cursor) = layout::prompt_band(text, true, w, room, theme);
    let start = h - footer.len() - prompt.len();
    let heading = lines.len();
    lines.resize(start, String::new());
    if text.is_empty()
        && let Some(mark) = parallax
    {
        mark.paint(&mut lines[heading..], w);
    }
    lines.extend(prompt);
    lines.extend(footer.iter().map(|line| layout::muted(line)));
    (lines, cursor.map(|(row, col)| (start + row, col)))
}

pub(super) fn editor_frame(
    mut lines: Vec<String>,
    text: &str,
    footer: Vec<String>,
    w: usize,
    h: usize,
    theme: Theme,
) -> Frame {
    if w == 0 || h == 0 {
        return (vec![], None);
    }
    let mut prompt = wrap_lines(&format!("› {text}"), w, false);
    let mut col = prompt.last().map_or(0, |s| s.width());
    if col == w {
        prompt.push(String::new());
        col = 0;
    }
    let head_room = h.saturating_sub(footer.len() + 1);
    lines.truncate(head_room);
    let available = h.saturating_sub(lines.len() + footer.len()).max(1);
    let skip = prompt.len().saturating_sub(available);
    let accent = theme.prompt;
    if let Some(first) = prompt.first_mut()
        && first.starts_with('›')
    {
        first.replace_range(.."›".len(), &format!("{accent}›{accent:#}"));
    }
    lines.extend(prompt.into_iter().skip(skip));
    let cursor = Some((lines.len() - 1, col));
    lines.resize(
        lines.len().max(h.saturating_sub(footer.len())),
        String::new(),
    );
    lines.extend(footer);
    lines.truncate(h);
    (lines, cursor)
}

pub async fn run(
    api: &Api<'_>,
    config: &Config,
    thread: Option<String>,
    directory: Option<PathBuf>,
    clean: bool,
) -> Result<()> {
    run_view(api, config, thread, directory, None, None, clean)
        .await
        .map(|_| ())
}

pub enum Exit {
    Close,
    Detached,
}

pub async fn run_view(
    api: &Api<'_>,
    config: &Config,
    thread: Option<String>,
    directory: Option<PathBuf>,
    native_reader: Option<bool>,
    mut handoff: Option<&mut Origin>,
    clean: bool,
) -> Result<Exit> {
    let mut plugins = plug::Client::start(clean);
    let settings = match &handoff {
        Some(origin) => origin.settings.clone(),
        None => std::env::var("TMUX_PANE")
            .ok()
            .and_then(|pane| Settings::read(&pane).ok())
            .unwrap_or_default(),
    };
    let mut app = Dashboard::new(
        config,
        settings,
        directory,
        native_reader,
        handoff.is_some(),
    );
    let dashboard = thread.is_none();
    if let Some(key) = thread {
        app.open(api, key).await?;
        if plugins.configured() {
            if let Err(error) = app.refresh_list(api, config, app.list_mode).await {
                app.notice = error.to_string();
            }
        }
        // A dedicated local reader gives a new tmux split the thread's saved cwd.
        if let Screen::Thread(reader) = &app.screen
            && reader.data.summary.execution_host == config.host()
            && let Some(path) = &reader.data.working_directory
            && let Err(error) = std::env::set_current_dir(path)
        {
            app.notice = format!("Could not enter {} · {error}", path.display());
        }
    } else {
        app.initial_list(api, config).await?;
    }
    let mut theme = terminal::theme(&app.settings);
    let standalone = handoff.is_none() && std::env::var_os("TMUX").is_none();
    let mut panes = Panes::new(app);
    let mut last_tmux = None;
    let mut shortcuts = Shortcuts::default();
    let mut reader_prefix = ReaderPrefix::Idle;
    let mut deferred = None;
    let mut terminal = Terminal::open()?;
    let mut next = Instant::now() + REFRESH;
    let exit = loop {
        // Consume an already queued chord without flashing the list or waiting for more input.
        if matches!(reader_prefix, ReaderPrefix::Pending) && !event::poll(Duration::ZERO)? {
            reader_prefix.show_list(panes.active(), api, config).await;
            next = Instant::now() + REFRESH;
        }
        let due = Instant::now() >= next;
        let mut refreshing = false;
        for pane in &mut panes.items {
            pane.app.poll_refresh(api, config, due).await;
            refreshing |= pane.app.pending.is_some();
        }
        if due {
            next = Instant::now() + REFRESH;
        }
        let window = window_size().ok();
        let (w, h) = match &window {
            Some(size) => (size.columns, size.rows),
            None => size()?,
        };
        for pane in &mut panes.items {
            pane.app.parallax.set_window(window.as_ref());
        }
        let area = Rect::new(w as usize, h as usize);
        plugins.poll(&mut panes, api, config, area).await;
        let plug_poll = plugins.poll_interval(&panes);
        if let Screen::Thread(reader) = &mut panes.active().screen {
            reader.sync_commands(api).await;
        }
        let ((lines, cursor), h) = panes.frame(config, area, theme, &plugins);
        let multiple = panes.items.len() > 1;
        let closing = panes.closing;
        let app = panes.active();
        terminal.draw(lines, cursor)?;
        let mut poll_for = next
            .saturating_duration_since(Instant::now())
            .min(plug_poll);
        if refreshing
            || matches!(&app.screen, Screen::Thread(r) if r.view.selecting_command && r.commands.loading())
        {
            poll_for = poll_for.min(Duration::from_millis(40));
        }
        let input = if let Some(event) = deferred.take() {
            event
        } else if event::poll(poll_for)? {
            event::read()?
        } else {
            continue;
        };
        // Preserve type-ahead across asynchronous Lua calls. Query edits can
        // supersede previous edits, but selection must use the latest results.
        if app.plug.defer_input(&input) {
            deferred = Some(input);
            tokio::time::sleep(Duration::from_millis(2)).await;
            continue;
        }
        match input {
            Event::Resize(..) => terminal.resized(),
            Event::Key(key) if closing && key.kind != KeyEventKind::Release => {
                panes.closing = false;
                if matches!(key.code, Key::Char('y' | 'Y')) {
                    plugins.close(panes.active());
                    panes.close();
                }
            }
            Event::Paste(content) if !closing => {
                if app.plug.overlay() {
                    if let Err(error) = app.plug.paste(&content) {
                        app.notice = error.to_string();
                    }
                } else if let Some(input) = app.editor()
                    && let Err(error) = input.paste(&content)
                {
                    app.notice = error.to_string();
                }
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if !app.plug.modal()
                    && app.native_reader.is_none()
                    && let Some(action) = shortcuts.press(&app.settings, key, multiple)
                {
                    // A reader prefix normally reveals the session list. In
                    // Vim keep the pane focused until a pane or tmux chord.
                    if (app.editing_draft() || app.plug.buffer_open())
                        && !matches!(action, Shortcut::Toggle | Shortcut::Pane(_))
                    {
                        continue;
                    }
                    if matches!(
                        action,
                        Shortcut::Workspaces
                            | Shortcut::Sessions
                            | Shortcut::RenameThread
                            | Shortcut::SelectIndex(_)
                    ) {
                        plugins.leave_panel(app);
                    }
                    if matches!(action, Shortcut::Unbound)
                        && plugins.mapped(app, &mut reader_prefix, key)
                    {
                        continue;
                    }
                    let Some(action) = reader_prefix.resolve(app, api, config, action).await else {
                        if let Err(e) = app.key(api, config, key, h).await {
                            app.notice = e.to_string();
                        }
                        continue;
                    };
                    if matches!(app.screen, Screen::RenameThread { .. })
                        && !matches!(action, Shortcut::Toggle | Shortcut::Pane(_))
                    {
                        continue;
                    }
                    match action {
                        Shortcut::Pane(Key::Char('%')) => {
                            panes.split(Axis::Columns, area, api, config).await;
                        }
                        Shortcut::Pane(Key::Char('"')) => {
                            panes.split(Axis::Rows, area, api, config).await;
                        }
                        Shortcut::Pane(key) => panes.command(key, area),
                        Shortcut::Toggle => {
                            if standalone && last_tmux.is_none() {
                                match Origin::current() {
                                    Ok(origin) => last_tmux = Some(origin),
                                    Err(err) => app.notice = err.to_string(),
                                }
                            }
                            if let Some(origin) = handoff.as_deref_mut().or(last_tmux.as_mut()) {
                                drop(terminal);
                                match origin.visit_tmux() {
                                    Ok(None) => break Exit::Detached,
                                    Ok(Some(next_origin)) => {
                                        *origin = next_origin;
                                        for pane in &mut panes.items {
                                            let app = &mut pane.app;
                                            app.has_tmux_target = true;
                                            app.settings = origin.settings.clone();
                                            app.parallax = Parallax::new(terminal::tmux_style(
                                                &app.settings.window_style,
                                            ));
                                            if let Screen::Thread(reader) = &mut app.screen {
                                                reader.view.reply_key = Some(app.settings.reply);
                                            }
                                        }
                                        theme = terminal::theme(&origin.settings);
                                    }
                                    Err(e) => app.notice = e.to_string(),
                                }
                                terminal = Terminal::open()?;
                                next = Instant::now();
                            }
                        }
                        Shortcut::NewThread => {
                            if let Err(e) = plugins
                                .navigate(app, api, config, Navigation::Compose)
                                .await
                            {
                                app.notice = e.to_string();
                            }
                        }
                        Shortcut::RenameThread => app.rename_thread(),
                        Shortcut::Archive => {
                            if let Err(e) = app.change_archive(api, config, true).await {
                                app.notice = e.to_string();
                            }
                        }
                        Shortcut::Sessions => {
                            app.show_sessions();
                            next = Instant::now();
                        }
                        Shortcut::SelectIndex(index) => {
                            app.notice.clear();
                            if let Err(e) = app.open_index(api, config, index).await {
                                app.notice = e.to_string();
                            }
                        }
                        Shortcut::Workspaces => {
                            let current = app.current_session().map(|(key, _)| key);
                            match WorkspaceBrowser::open(
                                config,
                                app.workspace.as_deref(),
                                current,
                                &app.sessions.records,
                            ) {
                                Ok(browser) => {
                                    app.remember_reader();
                                    app.screen = Screen::Workspaces(browser);
                                }
                                Err(e) => app.notice = e.to_string(),
                            }
                        }
                        Shortcut::Prefix | Shortcut::Unbound => {}
                    }
                    continue;
                }
                if !app.help
                    && !app.plug.overlay()
                    && let Some(Input::Draft(draft)) = app.editor()
                {
                    match draft.key(key) {
                        Ok(true) => {
                            app.notice.clear();
                            continue;
                        }
                        Ok(false) => {}
                        Err(error) => {
                            app.notice = error.to_string();
                            continue;
                        }
                    }
                }
                match plugins.key(&mut panes, api, config, key).await {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(e) => {
                        panes.active().notice = format!("{e:#}");
                        continue;
                    }
                }
                let app = panes.active();
                if prompt_editor::shortcut(key)
                    && let Some(prompt) = app.external_prompt()
                {
                    drop(terminal);
                    let result = prompt.edit(handoff.as_deref());
                    terminal = Terminal::open()?;
                    app.notice = result.err().map_or_else(String::new, |e| format!("{e:#}"));
                    next = Instant::now();
                    continue;
                }
                match app.key(api, config, key, h).await {
                    Ok(true) if app.can_quit => break Exit::Close,
                    Ok(_) => {}
                    Err(e) => app.notice = format!("{e:#}"),
                }
            }
            _ => {}
        }
    };
    // Only a finished dashboard supplies a default for the next client. A live
    // tmux handoff keeps all panes in memory, and direct readers are independent.
    if dashboard {
        let _ = panes.active().save_last_session(config);
    }
    Ok(exit)
}
