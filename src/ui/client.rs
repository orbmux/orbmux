mod actions;
mod command_line;
mod decisions;
mod drafts;
mod files;
mod first_commands;
mod native;
mod panels;
mod panes;
mod plug;
pub(crate) use plug::playground;
mod refresh;
mod tabs;
mod windows;
use super::{
    answers::Answers,
    autopilot::{Details as PilotDetails, Panel as PilotPanel},
    commands::{self, Picker as CommandPicker},
    dashboard::{self, Panel},
    layout::{self, Theme, clip, fields, wrap_lines},
    live,
    parallax::Parallax,
    prompt_editor,
    sessions::{Deletion, Sessions},
    terminal::{self, Shortcut, Shortcuts, Terminal},
    thread::{Anchor, ComposerLayout, Entry, ThreadFrame, ThreadView},
};
use crate::{
    api::{self, Api},
    catalog::{ParkDraft, Session, SessionName},
    config::Config,
    hosts::{HostInfo, HostPanel, Placement},
    model::{
        Control, Provider, ProviderSettings, State, ThreadSummary, check_text,
        lifecycle::{PendingRequest, RequestId, RequestKind, Status},
        now,
    },
    plugins::runtime::Navigation,
    provider::{Decision, RequestReply, commands as agent_commands},
    questions::Question,
    sessions::directory as session_directory,
    tmux::handoff::{Origin, Settings},
    workspaces::{Browser as WorkspaceBrowser, Choice, Projects},
    worktrees::git::Checkout,
};
use anyhow::{Context, Result, ensure};
use crossterm::{
    event::{self, Event, KeyCode as Key, KeyEvent, KeyEventKind, KeyModifiers},
    terminal::{size, window_size},
};
use panes::{Axis, Panes, Rect};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tabs::Tabs;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

const REFRESH: Duration = Duration::from_millis(500);
const LAST_SESSION: &str = "last-session.json";
pub(super) type Frame = (Vec<String>, Option<(usize, usize)>);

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
    handles: Vec<live::Handle>,
    version: Uuid,
    questions: Vec<PendingRequest>,
    pending_answers: Vec<Answers>,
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
    fn sync_answers(&mut self, view: &mut ThreadView) {
        // A blocking request or Tab can temporarily hide an async question.
        // Keep progress per request until the execution orb closes it.
        view.answers
            .retain(|a| self.pending_answers.iter().any(|b| b.request == a.request));
        for incoming in self.pending_answers.drain(..) {
            if !view.answers.iter().any(|a| a.request == incoming.request) {
                view.answers.push(incoming);
            }
        }
    }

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
            #[serde(default)]
            pending_questions: Vec<(RequestId, Vec<Question>)>,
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
            pending_questions,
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
            pending_answers: pending_questions
                .into_iter()
                .filter_map(|(id, questions)| {
                    let turn = state.turns.last()?;
                    let request = turn
                        .requests()
                        .find(|r| r.id == id && r.kind == RequestKind::Question)?;
                    Answers::new(request.clone(), questions)
                })
                .collect(),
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
            handles: Vec::new(),
            entries: Vec::new(),
            version: reader_revision.unwrap_or_else(Uuid::new_v4),
        };
        data.command_context
            .apply_codex_settings(&mut data.summary.readings);
        (data.entries, data.handles) = live::reader(state);
        data.set_location(checkout, checkout_error);
        Ok(ReaderUpdate::Full(Box::new(data), command_menu))
    }
}

struct Reader {
    instance: Uuid,
    drafts: drafts::Book,
    composer: Option<drafts::View>,
    closed_draft: Option<Uuid>,
    pilot_panel: PilotPanel,
    commands: CommandPicker,
    command_output: Option<commands::Output>,
    key: String,
    data: Conversation,
    loaded_at: Instant,
    view: ThreadView,
    shown: Option<ThreadFrame>,
    // A failed layout covers the host composer without closing its draft.
    // This differs from invalidating the cached frame on a normal refresh.
    unavailable: bool,
    // Capture the request when composing begins, even if a new snapshot arrives.
    answer_to: Option<PendingRequest>,
    selection: Option<decisions::Selection>,
    native: bool,
    // A reader opened to write the first prompt resumes it after a setting.
    // An existing reader opened for navigation keeps its normal key bindings.
    compose_first: bool,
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
            && self
                .view
                .draft
                .as_deref()
                .is_some_and(|text| commands::command_text(text, self.has_agent_commands()));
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
            self.view.draft = Some("/".into());
            return Ok(true);
        }
        if !self.view.selecting_command {
            return Ok(false);
        }
        let Some(text) = &mut self.view.draft else {
            return Ok(false);
        };
        if key.code == Key::Esc
            && self.view.first_prompt
            && let Some(view) = &self.composer
        {
            if !view.vim_escape() {
                view.replace("");
            }
            return Ok(true);
        }
        match self.commands.key(text, key).await? {
            commands::Choice::Ignore => return Ok(false),
            commands::Choice::Handled => {}
            commands::Choice::Refresh => self.load_commands(api, true),
            commands::Choice::Edit(next) => {
                if let Some(view) = &self.composer {
                    view.replace(&next);
                }
                *text = next;
            }
            commands::Choice::Run(command) => self.run_command(api, command, notice).await?,
        }
        Ok(true)
    }

    async fn run_command(
        &mut self,
        api: &Api<'_>,
        command: agent_commands::Invocation,
        notice: &mut String,
    ) -> Result<()> {
        self.validate_draft(api).await?;
        let submission = self
            .composer
            .as_ref()
            .map(drafts::View::begin)
            .transpose()?;
        let output: Result<String> = api::json(
            api.post(agent_commands::PATH)
                .query(&self.target())
                .json(&command)
                .timeout(agent_commands::TIMEOUT + Duration::from_secs(5)),
        )
        .await;
        let output = if let Some(ticket) = submission {
            ticket.finish(output)?
        } else {
            output?
        };
        // The footer already confirms Codex effort. A notice would move it up a row.
        if output.contains('\n') {
            self.command_output = Some(commands::Output::new(&command.name, output));
        } else if command.provider != Provider::Codex || command.name != "effort" {
            *notice = output;
        }
        self.detach_draft();
        self.refresh(api, true).await?;
        if self.compose_first
            && self.view.first_prompt
            && self.data.can_configure
            && (command.provider == Provider::Codex
                || agent_commands::directory_command(&command.name))
        {
            self.begin_reply();
        }
        Ok(())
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
                let selected = self
                    .selection
                    .as_ref()
                    .and_then(decisions::Selection::question);
                next.focus_question(self.answer_to.as_ref().or(selected));
                if next.summary.pending_request.is_some()
                    && next.summary.pending_request != self.data.summary.pending_request
                {
                    self.view.request_arrived();
                }
                let changed = self.data.command_context != next.command_context;
                let indices: HashMap<_, _> = next
                    .handles
                    .iter()
                    .enumerate()
                    .map(|(i, h)| (&h.id, i))
                    .collect();
                self.view
                    .remap(|i| indices.get(&self.data.handles.get(i)?.id).copied());
                self.shown = None;
                self.data = *next;
                self.data.sync_answers(&mut self.view);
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
        regions: Option<&super::thread::ReaderLayout>,
    ) -> Frame {
        self.view.can_configure = self.data.can_configure;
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
            let size = (w, h - suggestions.len());
            let keys = self.navigation(w, switch, at_bottom);
            match regions {
                Some(_) => self.view.render_layout(
                    &self.data.summary,
                    &self.data.entries,
                    size,
                    theme,
                    &keys,
                    (previous, regions),
                ),
                None => self.view.render_cached(
                    &self.data.summary,
                    &self.data.entries,
                    size,
                    theme,
                    &keys,
                    previous,
                ),
            }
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
        let target = drafts::Target::thread(&self.data, self.answer_to.as_ref());
        self.attach_draft(self.drafts.open(target));
        true
    }

    async fn answer_key(&mut self, api: &Api<'_>, key: KeyEvent) -> Result<bool> {
        if self.view.draft.is_some()
            || !matches!(self.pilot_panel, PilotPanel::Closed)
            || !key.modifiers.is_empty()
            || !matches!(
                key.code,
                Key::Char('j' | 'k') | Key::Up | Key::Down | Key::Enter
            )
        {
            return Ok(false);
        }
        let Some(Anchor::Request(request)) = self.shown.as_ref().map(|f| &f.anchor) else {
            return Ok(false);
        };
        let Some(answers) = self.view.answers.iter_mut().find(|a| a.request == *request) else {
            return Ok(false);
        };
        ensure!(
            self.data.summary.pending_request.as_ref() == Some(request),
            "Request changed · review the current request"
        );
        self.selection = Some(decisions::Selection::Request(request.clone()));
        match key.code {
            Key::Char('j') | Key::Down => answers.move_by(1),
            Key::Char('k') | Key::Up => answers.move_by(-1),
            Key::Enter => {
                if let Some(label) = answers.choice() {
                    ensure!(!self.data.summary.archived, "Thread archived");
                    if let Some(text) = answers.answer(label.to_owned())? {
                        self.respond(api, request, Decision::Answer { text })
                            .await?;
                        self.selection = None;
                        self.refresh(api, false).await?;
                    } else if answers.current().options.is_empty() {
                        self.begin_reply();
                    }
                } else {
                    self.begin_reply();
                }
            }
            _ => unreachable!(),
        }
        self.view.focus_attention();
        Ok(true)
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

    async fn submit_prompt(&mut self, api: &Api<'_>, send: bool) -> Result<()> {
        self.validate_draft(api).await?;
        self.submit_checked(api, send).await
    }

    async fn submit_checked(&mut self, api: &Api<'_>, send: bool) -> Result<()> {
        let composer = self.composer.as_ref().context("Open a prompt to submit")?;
        let text = composer.text();
        check_text(&text)?;
        let submission = composer.begin()?;
        let result = if self.view.first_prompt {
            self.command(api, Control::FirstPrompt { text, send }).await
        } else if let Some(request) = &self.answer_to {
            let text = if let Some(answers) =
                self.view.answers.iter_mut().find(|a| a.request == *request)
            {
                let Some(reply) = answers.answer(text)? else {
                    let write = answers.current().options.is_empty();
                    submission.finish(Ok(()))?;
                    self.selection = Some(decisions::Selection::Request(request.clone()));
                    self.detach_draft();
                    self.view.focus_attention();
                    if write {
                        self.begin_reply();
                    }
                    return Ok(());
                };
                reply
            } else {
                text
            };
            self.respond(api, request, Decision::Answer { text }).await
        } else {
            self.command(api, Control::FollowUp { text }).await
        };
        submission.finish(result)?;
        self.selection = None;
        self.view.first_prompt = false;
        self.detach_draft();
        Ok(())
    }
}

enum Screen {
    Home,
    DashboardForm(actions::Form),
    Workspaces(WorkspaceBrowser),
    CreateSession(SessionName),
    SessionDirectory(session_directory::Change),
    RenameThread {
        target: [(&'static str, String); 2],
        original: String,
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
        bound_workspace: Option<String>,
        return_to: Option<String>,
        draft: drafts::View,
        directory: PathBuf,
        picker: Option<HostChoice>,
        confirmed_host: Option<String>,
        commands: Option<Box<first_commands::NewCommands>>,
    },
    Thread(Box<Reader>),
}

struct HostChoice {
    host: String,
    action: HostAction,
}

enum HostAction {
    Park { send: bool },
    Commands,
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
    async fn show_list(&mut self, app: &mut ClientWindow, api: &Api<'_>, config: &Config) {
        let Screen::Thread(reader) = std::mem::replace(&mut app.screen, Screen::Home) else {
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
        app: &mut ClientWindow,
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
                app.screen = Screen::Home;
            }
            if matches!(action, Shortcut::Unbound) {
                return None;
            }
        }
        if matches!(action, Shortcut::Prefix)
            && !app.plug.has_grants()
            && app.plug.uses_rows()
            && !app.help
            && matches!(app.screen, Screen::Thread(_))
            && app.focused_thread().is_some()
        {
            *self = Self::Pending;
        }
        Some(action)
    }
}

// Host-rendered row slots are shared by declarative panel views and the
// clean client. Canvas and text dashboards never allocate this selection.
#[derive(Default)]
struct PanelRows {
    rows: Vec<ThreadSummary>,
    empty_sessions: Vec<Session>,
    selected: String,
    awaiting_selection: bool,
    scroll: usize,
    archived_threads: bool,
}

impl PanelRows {
    fn index(&self) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| address(row) == self.selected)
    }

    fn selection(&self) -> Option<&ThreadSummary> {
        self.rows.get(self.index()?)
    }
}

#[derive(Default)]
struct SavedReader {
    view: ThreadView,
    answer: Option<PendingRequest>,
    composer: Option<drafts::View>,
}

struct ClientWindow {
    plug: plug::Pane,
    parallax: Parallax,
    pending: Option<refresh::Pending>,
    screen: Screen,
    dashboard_review: Option<Box<actions::Review>>,
    drafts: drafts::Book,
    recovery: Option<drafts::Recovery>,
    files: Option<files::Picker>,
    reader_views: HashMap<String, SavedReader>,
    starting_directory: PathBuf,
    list: Option<PanelRows>,
    hosts: Vec<HostInfo>,
    current_thread: String,
    // The last session entered in this pane, independent of picker highlights.
    last_session: Option<String>,
    list_mode: ListMode,
    sessions: Sessions,
    ancestors: Vec<String>,
    notice: String,
    connection_error: String,
    native_reader: Option<bool>,
    settings: Settings,
    has_tmux_target: bool,
    can_quit: bool,
    own_status_line: bool,
    workspace: Option<String>,
    help: bool,
}

impl ClientWindow {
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
            help: false,
            screen: Screen::Home,
            dashboard_review: None,
            drafts: drafts::Book::new(config),
            recovery: None,
            files: None,
            reader_views: HashMap::new(),
            starting_directory: directory
                .map(|path| config.workspace.join(path))
                .unwrap_or_else(|| config.workspace.clone()),
            list: None,
            hosts: vec![],
            current_thread: String::new(),
            last_session: None,
            list_mode: ListMode::Active,
            sessions: Sessions::default(),
            ancestors: config
                .parent
                .as_ref()
                .map(|p| p.path.clone())
                .unwrap_or_default(),
            notice: String::new(),
            connection_error: String::new(),
        }
    }

    fn sibling(&self, config: &Config) -> Self {
        let mut app = Self::new(config, self.settings.clone(), None, None, !self.can_quit);
        app.drafts = self.drafts.clone();
        app.has_tmux_target = self.has_tmux_target;
        app.starting_directory = self.starting_directory.clone();
        app.workspace = self.workspace.clone();
        app.plug.inherit_registry(&self.plug);
        if let Some(list) = &self.list {
            app.list = Some(PanelRows {
                selected: list.selected.clone(),
                ..Default::default()
            });
        }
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

    fn list_position(&self) -> Option<(String, usize)> {
        self.list
            .as_ref()
            .map(|list| (list.selected.clone(), list.scroll))
    }

    fn restore_position(&mut self, position: Option<(String, usize)>) {
        if let (Some(list), Some((selected, scroll))) = (&mut self.list, position) {
            list.selected = selected;
            list.scroll = scroll;
        }
    }

    fn focused_thread(&self) -> Option<&ThreadSummary> {
        match &self.screen {
            Screen::Thread(reader)
                if reader.command_output.is_none()
                    && matches!(reader.pilot_panel, PilotPanel::Closed) =>
            {
                Some(&reader.data.summary)
            }
            Screen::Home if self.list_mode != ListMode::Sessions => {
                self.list.as_ref().and_then(PanelRows::selection)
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
                original: thread.thread_name.clone(),
                name: thread.thread_name.clone(),
                previous: Box::new(std::mem::replace(&mut self.screen, Screen::Home)),
            };
            self.notice.clear();
        }
    }

    fn current_session(&self) -> Option<(String, &str)> {
        let row = match &self.screen {
            Screen::Thread(reader) => Some(&reader.data.summary),
            Screen::New { session, name, .. } => return Some((session.clone(), name)),
            Screen::Home if !self.plug.uses_rows() => {
                return self.plug.dashboard_session().or_else(|| {
                    let s = self.sessions.records.get(&self.sessions.selected)?;
                    (!s.archived
                        && s.deletion_pending.is_none()
                        && self.sessions.includes(&s.key()))
                    .then(|| (s.key(), s.session_name.as_str()))
                });
            }
            _ if matches!(self.list_mode, ListMode::Sessions | ListMode::Members) => {
                return self
                    .sessions
                    .current()
                    .map(|s| (s.key(), s.session_name.as_str()));
            }
            _ => self.list.as_ref().and_then(PanelRows::selection),
        };
        row.map(|r| (session_key(r), r.session_name.as_str()))
            .or_else(|| {
                self.list
                    .as_ref()?
                    .empty_sessions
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
        self.screen = Screen::Home;
        if let Some(list) = &mut self.list {
            list.archived_threads = false;
        }
        self.list_mode = ListMode::Sessions;
    }

    async fn refresh(&mut self, api: &Api<'_>, config: &Config) -> Result<()> {
        self.pending = None;
        match &mut self.screen {
            Screen::Home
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
            | Screen::DashboardForm(_)
            | Screen::RenameThread { .. }
            | Screen::Provider { .. }
            | Screen::Workspaces(_)
            | Screen::CreateSession(_)
            | Screen::SessionDirectory(_)
            | Screen::Delete(_) => {}
        }
        Ok(())
    }

    fn restore_last_session(&mut self, config: &Config, list: &refresh::List) {
        // Highlight the saved session without opening its threads.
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
        }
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
        // The dashboard enumerates workspace names even in All sessions.
        // Never keep a stale projection on a failed authorization check.
        let projects = if self.workspace.is_some() || self.plug.dashboard_configured() {
            Projects::load(config).inspect_err(|_| self.clear_dashboard_data())?
        } else if self.plug.needs_workspace_names() {
            Projects::load(config).unwrap_or_default()
        } else {
            Projects::default()
        };
        if self.plug.dashboard_configured() {
            let selected = self
                .last_session
                .as_deref()
                .unwrap_or(&self.sessions.selected);
            let data = list
                .dashboard(&projects, self.workspace.as_deref(), Some(selected))
                .inspect_err(|_| self.clear_dashboard_data())?;
            let titles = list.dashboard_titles(&data);
            self.plug.observe_catalog(data, titles);
        }
        self.plug
            .observe(list.plugin_summaries(&projects, self.workspace.as_deref()));
        if self.plug.awaiting_home() {
            self.plug.staged = Some(list.clone());
        }
        self.hosts = std::mem::take(&mut list.hosts);
        self.sessions.records = std::mem::take(&mut list.records);
        self.sessions.visible = self.workspace.as_ref().map(|workspace| {
            self.sessions
                .records
                .keys()
                .filter(|key| projects.owner(key) == workspace)
                .cloned()
                .collect()
        });
        if !self.plug.uses_rows() {
            return Ok(());
        }
        let native = self.list.get_or_insert_default();
        if mode != ListMode::Hosts {
            list.sort_by_session(&self.ancestors);
        }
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
            rows.retain(|row| row.archived == native.archived_threads);
        }
        // Keep standalone catalog references visible, but use the owner's record
        // whenever it is in the tree (including its last offline observation).
        native.empty_sessions = self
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
                    && !native.archived_threads
                    && !rows
                        .iter()
                        .any(|r| r.session_host == s.session_host && r.session_id == s.session_id)
            })
            .cloned()
            .collect();
        if let Some(workspace) = &self.workspace {
            rows.retain(|row| projects.owner(&session_key(row)) == workspace);
            native
                .empty_sessions
                .retain(|s| projects.owner(&s.key()) == workspace);
        }
        if mode == ListMode::Sessions {
            self.sessions.reconcile();
        }
        native.rows = rows;
        if native.index().is_none()
            && !native.awaiting_selection
            && let Some(first) = native.rows.first()
        {
            native.selected = address(first);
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
        let ReaderUpdate::Full(data, menu) = Conversation::load(api, &key, true, None).await?
        else {
            anyhow::bail!("missing initial reader snapshot");
        };
        if !accept(&data.summary)? {
            return Ok(false);
        }
        self.install_reader(key, *data, menu, started);
        Ok(true)
    }

    fn install_reader(
        &mut self,
        key: String,
        mut data: Conversation,
        menu: Option<agent_commands::Menu>,
        started: Instant,
    ) -> Screen {
        self.remember_reader();
        if let Some(list) = &mut self.list {
            list.selected.clone_from(&key);
        }
        self.current_thread.clone_from(&key);
        self.last_session = Some(session_key(&data.summary));
        let SavedReader {
            mut view,
            answer: answer_to,
            composer,
        } = self.reader_views.remove(&key).unwrap_or_default();
        let valid = composer
            .as_ref()
            .is_none_or(|v| v.live() && v.target().check(&data).is_ok());
        if valid {
            data.focus_question(answer_to.as_ref());
        }
        data.sync_answers(&mut view);
        if data.summary.pending_request.is_some() {
            view.request_arrived();
        }
        view.selecting_command = false;
        view.reply_key = Some(self.settings.reply);
        view.first_prompt = data.needs_first_prompt();
        let mut reader = Reader {
            instance: Uuid::new_v4(),
            drafts: self.drafts.clone(),
            composer,
            closed_draft: None,
            key,
            data,
            loaded_at: started,
            view,
            shown: None,
            unavailable: false,
            pilot_panel: PilotPanel::Closed,
            commands: CommandPicker::new(menu, started),
            command_output: None,
            answer_to,
            selection: None,
            native: self.native_reader.is_some(),
            compose_first: self.native_reader.is_some(),
        };
        if valid {
            reader.sync_draft();
        } else {
            reader.detach_draft();
        }
        if self.native_reader == Some(true) && reader.view.first_prompt {
            reader.begin_reply();
        }
        std::mem::replace(&mut self.screen, Screen::Thread(Box::new(reader)))
    }

    fn remember_reader(&mut self) {
        if let Screen::Thread(reader) = &mut self.screen {
            // The shared document owns the text. Do not retain another
            // private copy in the hidden reader's presentation snapshot.
            if reader.composer.is_some() {
                reader.view.draft = None;
                reader.view.draft_caret = None;
            }
            self.reader_views.insert(
                reader.key.clone(),
                SavedReader {
                    view: std::mem::take(&mut reader.view),
                    answer: reader.answer_to.take(),
                    composer: reader.composer.take(),
                },
            );
        }
    }

    async fn open_session(&mut self, api: &Api<'_>, config: &Config) -> Result<()> {
        self.refresh_list(api, config, ListMode::Members).await?;
        self.list_mode = ListMode::Members;
        self.last_session = Some(self.sessions.selected.clone());
        if let Some(list) = &mut self.list {
            list.scroll = 0;
        }
        self.sessions.archived = self
            .sessions
            .records
            .get(&self.sessions.selected)
            .is_some_and(|s| s.archived);
        Ok(())
    }

    async fn open_index(&mut self, api: &Api<'_>, config: &Config, index: usize) -> Result<()> {
        if self.help || !self.plug.uses_rows() {
            return Ok(());
        }
        match &self.screen {
            Screen::Home if self.list_mode == ListMode::Sessions => {
                if let Some(key) = self.sessions.key_at(index) {
                    self.sessions.selected = key;
                    self.open_session(api, config).await?;
                }
                return Ok(());
            }
            Screen::Home => {}
            Screen::Thread(reader) if matches!(reader.pilot_panel, PilotPanel::Closed) => {
                // Use the last displayed numbers until the list is shown again.
                // Direct readers and newly sent threads may never have had a list.
                if self.list.as_ref().and_then(PanelRows::index).is_none() {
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
        if let Some(row) = self.list.as_ref().and_then(|list| list.rows.get(index)) {
            self.open(api, address(row)).await?;
        }
        Ok(())
    }

    fn home_exit_hint(&self) -> String {
        if self.can_quit {
            "q quit".into()
        } else {
            format!(
                "{} return to tmux",
                self.settings.sequence(&self.settings.toggle)
            )
        }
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
        self.sync_files(config);
        if let Some(recovery) = &self.recovery {
            return recovery.frame(w, h, theme);
        }
        let hosts = if self.connection_error.is_empty() {
            self.hosts.as_slice()
        } else {
            &[]
        };
        let popup = self.plug.popup(w, h);
        let (width, height) = popup.as_ref().map_or((w, h), plug::popup::Popup::size);
        let home_hint = if self.plug.at_dashboard() || popup.is_some() {
            self.home_exit_hint()
        } else {
            String::new()
        };
        if let Some(mut frame) = self.plug.frame(
            plugins,
            &self.notice,
            hosts,
            (width, height),
            theme,
            &home_hint,
        ) {
            self.plug.command_frame(&mut frame, width, theme);
            if let Some(popup) = popup {
                let background = if matches!(self.screen, Screen::Home)
                    && let Some(home) =
                        self.plug
                            .window_frame(plugins, "", (w, h), theme, &home_hint, true)
                {
                    home
                } else {
                    self.screen_frame(config, w, h, theme, plugins, false)
                };
                return popup.compose(background, frame, origin_x, theme);
            }
            return frame;
        }
        let show_mark = !closing && !self.plug.overlay() && self.connection_error.is_empty();
        let mut frame = self.screen_frame(config, w, h, theme, plugins, show_mark);
        self.plug.command_frame(&mut frame, w, theme);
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
        let styles = self.plug.styles();
        let fallback = Default::default();
        let style = self
            .plug
            .screen_style(&styles, &self.screen)
            .filter(|_| !self.help)
            .unwrap_or(&fallback);
        let status_style = style.status_style(theme);
        let theme = style.theme(theme);
        let plugin_text = if h >= 7 && self.connection_error.is_empty() {
            self.plug.statusline(
                plugins,
                w,
                style,
                reader || (!self.help && matches!(self.screen, Screen::Home)),
            )
        } else {
            None
        };
        let status = if self.own_status_line && h >= 8 && style.statusline.is_none() {
            Some(self.status_line(
                config.host(),
                w,
                theme,
                plugin_text.as_deref().unwrap_or_default(),
                status_style,
            ))
        } else {
            plugin_text.map(|text| {
                let space = w.saturating_sub(text.width());
                let margin = layout::gutter(w).min(space);
                let label = " ".repeat(margin) + &text + &" ".repeat(space - margin);
                layout::paint(
                    &label,
                    status_style.unwrap_or_else(|| theme.on_surface(theme.active_label).bold()),
                )
            })
        };
        let h = h - usize::from(status.is_some());
        if matches!(self.screen, Screen::Home) && self.plug.panels().is_some() {
            self.plug.panel_size = (w, h - usize::from(h > 1));
        }
        let margin = if reader { 0 } else { layout::gutter(w) };
        let w = w - 2 * margin;
        let top = usize::from(!reader && h >= 17);
        let h = h - top;
        let kind = match &self.screen {
            Screen::New {
                picker: None,
                draft,
                ..
            } if !self.help => Some(draft.kind()),
            Screen::Thread(r) if reader => r.composer.as_ref().map(drafts::View::kind),
            _ => None,
        };
        let editor = self.plug.composer_layout(plugins, kind, (w, h));
        let message = if self.connection_error.is_empty() {
            &self.notice
        } else {
            &self.connection_error
        };
        let message = if !message.is_empty() {
            message.as_str()
        } else if self.drafts.dirty() {
            "Draft not saved · :Drafts to retry"
        } else {
            self.composer()
                .and_then(drafts::View::warning)
                .unwrap_or_default()
        };
        let message = if message.is_empty() && self.plug.newer() {
            "New plugin lock available · :Plug reload"
        } else {
            message
        };
        // Leave the composer a cursor cell even in a one-row pane.
        let composing = matches!(self.screen, Screen::New { picker: None, .. })
            || matches!(&self.screen, Screen::Thread(r) if r.view.draft.is_some() && !r.view.reply_parked);
        let message = (!message.is_empty() && (h > 1 || !composing)).then(|| clip(message, w));
        let h = h.saturating_sub(usize::from(message.is_some()));
        let size = (w, h);
        let mut files = if let Some(picker) = &mut self.files {
            let inset = if reader { layout::gutter(w) } else { 0 };
            let mut rows = picker.rows(w - 2 * inset, h, theme);
            layout::inset(&mut rows, inset);
            rows
        } else {
            Vec::new()
        };
        let h = h - files.len();
        let unavailable = |error: &str| {
            let mut lines = layout::wrap(error, w);
            lines.push(clip(
                "Ctrl+O commands · Esc keep · :Plug reload · --clean",
                w,
            ));
            (lines, None)
        };
        let parallax = show_mark.then_some(&mut self.parallax);
        let (mut lines, cursor) = if self.help {
            (self.help_lines(w, theme), None)
        } else {
            match &mut self.screen {
                Screen::Home if !self.plug.uses_rows() || self.list.is_none() => {
                    self.plug.recovery_frame(w, h, &self.home_exit_hint())
                }
                Screen::Home => self.list_frame(config.host(), w, h, theme),
                Screen::DashboardForm(form) => form.frame(w, h, theme),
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
                Screen::SessionDirectory(change) => layout::name_form(
                    "Session directory",
                    &format!(
                        "New threads on {}",
                        change.session.split('/').next().unwrap_or_default()
                    ),
                    &change.directory,
                    "Enter save | Ctrl+U then Enter reset | Esc cancel",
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
                    draft,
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
                        .unwrap_or(hosts.len());
                    let mut labels: Vec<_> = hosts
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
                    if selected == hosts.len() {
                        labels.push(format!("{} (unavailable)", choice.host));
                    }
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
                                &draft.placement().1,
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
                    draft,
                    commands,
                    ..
                } => match editor {
                    Ok(layout) => {
                        draft.set_vim(layout.vim);
                        compose_frame(
                            (name, directory),
                            (draft, commands.as_deref()),
                            self.files.is_none().then_some(&layout),
                            config,
                            (w, h),
                            theme,
                            parallax,
                        )
                    }
                    Err(error) => unavailable(&error),
                },
                Screen::Thread(reader) if reader.command_output.is_some() => {
                    reader.command_output.as_mut().unwrap().frame(w, h, theme)
                }
                Screen::Thread(reader) => match &mut reader.pilot_panel {
                    PilotPanel::Details { scroll } => {
                        reader.data.autopilot.frame(scroll, w, h, now(), theme)
                    }
                    PilotPanel::Edit(form) => form.frame(w, h, theme),
                    PilotPanel::Closed => match self.plug.reader_layout(plugins, reader, size) {
                        Ok(layout) => {
                            reader.unavailable = false;
                            match editor {
                                Ok(composer) => {
                                    if let Some(draft) = &reader.composer
                                        && draft.vim_mode().is_some() != composer.vim
                                    {
                                        draft.set_vim(composer.vim);
                                        reader.sync_draft();
                                    }
                                    reader.view.mode =
                                        reader.composer.as_ref().and_then(drafts::View::vim_mode);
                                    reader.view.composer = composer;
                                    reader.view.selecting_file = self.files.is_some();
                                    reader.frame(w, h, theme, switch.as_deref(), parallax, layout)
                                }
                                Err(error) => {
                                    reader.shown = None;
                                    unavailable(&error)
                                }
                            }
                        }
                        Err(error) => {
                            reader.unavailable = true;
                            reader.shown = None;
                            let mut lines = layout::wrap(&error, w);
                            lines.push(clip(":Plug reload · --clean · Backspace to return", w));
                            (lines, None)
                        }
                    },
                },
            }
        };
        lines.resize(h, String::new());
        if cursor.is_some() {
            lines.append(&mut files);
        } else {
            lines.resize(size.1, String::new());
        }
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
            "Ctrl+G edit prompt in $EDITOR".into(),
            "@ search files in a prompt".into(),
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
            } else if matches!(self.screen, Screen::Home)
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
            keys.push("o toggle all activity · O toggle nearest group".into());
            if r.data.active_turn_id.is_some() {
                keys.push("Esc interrupt turn at bottom".into());
            }
            if !r.native {
                keys.push("Backspace dashboard".into());
            }
            if r.view.answers_for(&r.data.summary).is_some() {
                keys.push("j/k or ↑/↓ choose an answer · Enter confirm".into());
            }
            if r.data.questions.len() > 1 {
                keys.push("Tab next question".into());
            }
            keys.push("/ commands · /cd <path> change directory".into());
            keys.push("/session-dir [path | --reset] directory for new threads".into());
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
        } else if matches!(self.screen, Screen::Home) {
            keys.extend(self.panel_help());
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

    fn status_line(
        &self,
        host: &str,
        width: usize,
        theme: Theme,
        plugin: &str,
        style: Option<clap::builder::styling::Style>,
    ) -> String {
        let selected = self
            .list
            .as_ref()
            .and_then(PanelRows::selection)
            .map(|row| row.session_name.as_str());
        let (scope, view) = match &self.screen {
            Screen::Thread(r) => (
                Some(r.data.summary.session_name.as_str()),
                r.data.summary.thread_name.as_str(),
            ),
            Screen::New { name, .. } => (Some(name.as_str()), "new thread"),
            Screen::Home if self.list_mode == ListMode::Sessions => {
                (self.workspace.as_deref(), "sessions")
            }
            Screen::Home if self.list_mode == ListMode::Members => (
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
        if let Some(style) = style {
            layout::paint(&format!("{prefix}{tab}{gap}{right}"), style)
        } else if matches!(self.screen, Screen::Thread(_)) {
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

    fn external_prompt<'a>(
        &'a mut self,
        text: &'a mut String,
    ) -> Option<prompt_editor::Prompt<'a>> {
        if self.help || self.plug.composer_blocked() || self.plug.composer_disabled() {
            return None;
        }
        match &mut self.screen {
            Screen::New {
                picker: None,
                draft,
                ..
            } => {
                *text = draft.text();
                Some(prompt_editor::Prompt {
                    draft: text,
                    previous: None,
                    question: None,
                })
            }
            Screen::Thread(reader)
                if !reader.unavailable
                    && reader.command_output.is_none()
                    && matches!(reader.pilot_panel, PilotPanel::Closed) =>
            {
                if reader.view.draft.is_none() && !reader.begin_reply() {
                    return None;
                }
                reader.view.reply_parked = false;
                text.clone_from(reader.view.draft.as_ref()?);
                Some(prompt_editor::Prompt {
                    draft: text,
                    previous: reader.data.last_agent_message(),
                    question: reader.answer_to.as_ref().map(|r| r.text.as_str()),
                })
            }
            _ => None,
        }
    }

    fn replace_prompt(&mut self, text: String) {
        if let Some(view) = self.composer() {
            view.replace(&text);
        } else if let Some(command) = self.editor() {
            *command = text;
        }
    }

    fn editor(&mut self) -> Option<&mut String> {
        match &mut self.screen {
            Screen::New { .. } => None,
            Screen::Provider { form, .. } => form.input(),
            Screen::DashboardForm(form) => form.input(),
            Screen::CreateSession(draft) => Some(&mut draft.name),
            Screen::SessionDirectory(change) => Some(&mut change.directory),
            Screen::RenameThread { name, .. } => Some(name),
            Screen::Thread(reader)
                if reader.unavailable
                    || reader.command_output.is_some()
                    || reader.view.reply_parked =>
            {
                None
            }
            Screen::Thread(reader) => match &mut reader.pilot_panel {
                PilotPanel::Edit(form) => Some(form.input()),
                PilotPanel::Closed => reader.view.draft.as_mut(),
                PilotPanel::Details { .. } => None,
            },
            Screen::Home | Screen::Pairs(_) | Screen::Workspaces(_) | Screen::Delete(_) => None,
        }
    }

    async fn park(
        &mut self,
        api: &Api<'_>,
        config: &Config,
        send: bool,
        command: Option<agent_commands::Invocation>,
    ) -> Result<()> {
        let Screen::New {
            session,
            name,
            bound_workspace,
            draft: composer,
            directory,
            picker,
            ..
        } = &self.screen
        else {
            return Ok(());
        };
        let text = composer.text();
        check_text(&text)?;
        let (_, provider_settings, saved_host) = composer.placement();
        let host = picker
            .as_ref()
            .map(|p| p.host.as_str())
            .or(saved_host.as_deref())
            .unwrap_or(config.host());
        composer.set_placement(&provider_settings, Some(host));
        drafts::Target::check_placement(api, session, Some(host)).await?;
        if let Some(workspace) = bound_workspace.as_deref().or(self.workspace.as_deref()) {
            let projects = Projects::load(config)?;
            projects.dashboard_names(Some(workspace))?;
            ensure!(
                projects.owner(session) == workspace,
                "Dashboard target changed · draft kept"
            );
        }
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
        let command = command.filter(|_| cd.is_none());
        let empty = cd.is_some() || command.is_some();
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
            provider_settings,
            private_checkout: None,
            text: if empty { String::new() } else { text.clone() },
        };
        let submission = composer.begin()?;
        let request_id = composer.placement().0;
        let placement = Placement {
            host: Some(host.into()),
            request_id: (!empty).then_some(request_id),
            empty_thread_id: empty.then_some(request_id),
            for_command: command.is_some(),
            public_name: empty, // Only the fixed "New thread" title is independent of the draft.
        };
        let result =
            api::json::<ThreadSummary>(api.post("/threads").query(&placement).json(&draft))
                .await
                .and_then(|saved| {
                    ensure!(
                        saved.execution_host == host
                            && session_key(&saved) == *session
                            && (!empty || saved.thread_id == request_id.to_string()),
                        "Unconfirmed placement · check :Drafts"
                    );
                    Ok(saved)
                });
        let saved = submission.finish(result)?;
        if let Some(list) = &mut self.list {
            list.archived_threads = false;
            list.selected = address(&saved);
        }
        // Once parked, a failed send or refresh must never create a second thread.
        self.screen = Screen::Home;
        if send || empty {
            self.open(api, address(&saved)).await?;
            if let Screen::Thread(reader) = &mut self.screen {
                reader.compose_first |= empty;
                if let Some(command) = command {
                    ensure!(
                        reader.view.first_prompt
                            && reader.data.can_configure
                            && reader.begin_reply(),
                        "Thread already has a prompt"
                    );
                    let view = reader.composer.as_ref().context("No active composer")?;
                    ensure!(
                        !view.has_text(),
                        "Review the existing draft before running a command"
                    );
                    view.replace(&command.text());
                    reader.sync_draft();
                    reader.run_command(api, command, &mut self.notice).await?;
                } else if empty {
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
        self.screen = Screen::Home;
        self.refresh(api, config).await
    }

    async fn new_thread(&mut self, api: &Api<'_>, config: &Config) -> Result<()> {
        let Some((session, name)) = self.current_session() else {
            self.create_session_form(config);
            return Ok(());
        };
        let name = name.to_owned();
        self.compose_in(api, config, session, name, None, None)
            .await
    }

    async fn compose_in(
        &mut self,
        api: &Api<'_>,
        config: &Config,
        session: String,
        name: String,
        host: Option<String>,
        bound_workspace: Option<String>,
    ) -> Result<()> {
        let record = if session
            .split_once('/')
            .is_some_and(|(owner, _)| owner == config.host())
        {
            Some(api::json(api.get("/sessions/lookup").query(&[("session", &session)])).await?)
        } else {
            // A session owned elsewhere can already have a local execution directory.
            api::json::<Vec<Session>>(api.get("/sessions"))
                .await?
                .into_iter()
                .find(|s| s.key() == session)
        };
        let directory = record
            .as_ref()
            .and_then(|s| s.starting_directory(config.host()))
            .unwrap_or(&self.starting_directory)
            .clone();
        let return_to = match &self.screen {
            Screen::Thread(reader) => Some(reader.key.clone()),
            Screen::New { return_to, .. } => return_to.clone(),
            _ => None,
        };
        self.remember_reader();
        self.last_session = Some(session.clone());
        let draft = self.drafts.open(drafts::Target::New {
            id: Uuid::new_v4(),
            session: session.clone(),
            name: name.clone(),
            directory: directory.clone(),
            provider: ProviderSettings::default(),
            host: host.or_else(|| config.children.is_empty().then(|| config.host().into())),
        });
        self.screen = Screen::New {
            session,
            name,
            bound_workspace,
            return_to,
            draft,
            directory,
            picker: None,
            confirmed_host: None,
            commands: None,
        };
        Ok(())
    }

    fn choose_provider(&mut self, config: &Config) {
        let (settings, default) = match &self.screen {
            Screen::New {
                draft,
                picker,
                confirmed_host,
                ..
            } => {
                let host = picker
                    .as_ref()
                    .map(|p| p.host.as_str())
                    .or(confirmed_host.as_deref());
                let default = first_commands::host_default(config, &self.hosts, host);
                (draft.placement().1, default)
            }
            Screen::Thread(reader)
                if reader.data.can_configure
                    && matches!(reader.pilot_panel, PilotPanel::Closed) =>
            {
                (
                    reader.data.provider_settings.clone(),
                    reader.data.default_provider,
                )
            }
            _ => return,
        };
        let form = super::provider::Form::new(&settings, default);
        let previous = Box::new(std::mem::replace(&mut self.screen, Screen::Home));
        self.screen = Screen::Provider { form, previous };
    }

    async fn key(
        &mut self,
        api: &Api<'_>,
        config: &Config,
        plugins: &plug::Client,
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
        if self.dashboard_review.is_some() && self.dashboard_key(plugins, api, config, key).await? {
            return Ok(false);
        }
        if let Screen::Workspaces(browser) = &mut self.screen {
            let choice = browser.key(config, key, self.settings.base_index)?;
            if !matches!(choice, Choice::Stay) {
                if let Choice::Select(project) = choice {
                    Projects::load(config)?.dashboard_names(project.as_deref())?;
                    self.switch_workspace(plugins, project);
                }
                self.screen = Screen::Home;
                self.refresh(api, config).await?;
            }
            return Ok(false);
        }
        if let Screen::Delete(dialog) = &mut self.screen {
            if dialog.key(api, key.code, h).await? {
                self.sessions.feedback = dialog.completion_notice();
                self.screen = Screen::Home;
                self.refresh(api, config).await?;
            }
            return Ok(false);
        }
        if self.help {
            self.help = false;
            return Ok(false);
        }
        if let Screen::SessionDirectory(change) = &mut self.screen {
            match key.code {
                Key::Enter => {
                    let updated: Session =
                        api::json(api.post(session_directory::PATH).json(change)).await?;
                    self.sessions.feedback =
                        Some(match updated.starting_directory(&updated.session_host) {
                            Some(path) => format!("Session directory · {}", path.display()),
                            None => "Session directory reset".into(),
                        });
                }
                Key::Esc => {}
                _ => {
                    edit_text(&mut change.directory, key);
                    return Ok(false);
                }
            }
            self.screen = Screen::Home;
            self.refresh(api, config).await?;
            return Ok(false);
        }
        if let Screen::RenameThread {
            target,
            original,
            name,
            previous,
        } = &mut self.screen
        {
            match key.code {
                // Another client may have renamed the thread while the form was open.
                // Never send an unchanged, possibly private, prefilled title back.
                Key::Enter if name != original => {
                    check_text(name)?;
                    api::body(
                        api.control(Control::RenameThread { name: name.clone() })
                            .query(target),
                    )
                    .await?;
                }
                Key::Enter | Key::Esc => {}
                _ => {
                    edit_text(name, key);
                    return Ok(false);
                }
            }
            self.screen = std::mem::replace(previous.as_mut(), Screen::Home);
            self.refresh(api, config).await?;
            return Ok(false);
        }
        if let Screen::Provider { form, previous } = &mut self.screen {
            match form.key(key)? {
                super::provider::Action::Stay => return Ok(false),
                super::provider::Action::Cancel => {}
                super::provider::Action::Save(settings) => match previous.as_mut() {
                    Screen::New {
                        draft, commands, ..
                    } => {
                        if let Some(menu) = commands
                            && menu.host.is_some()
                            && menu.picker.stale_filter(
                                &draft.text(),
                                settings.provider.or(menu.default_provider),
                            )
                        {
                            draft.replace("/");
                        }
                        draft.set_placement(&settings, None);
                    }
                    Screen::Thread(reader) => {
                        let provider = settings.provider.or(reader.data.default_provider);
                        reader
                            .command(api, Control::ConfigureProvider { settings })
                            .await?;
                        if reader.view.selecting_command
                            && let Some(text) = &mut reader.view.draft
                            && reader.commands.stale_filter(text, provider)
                        {
                            *text = "/".into();
                            if let Some(view) = &reader.composer {
                                view.replace(text);
                            }
                        }
                    }
                    _ => unreachable!("provider settings belong to a draft"),
                },
            }
            self.screen = std::mem::replace(previous.as_mut(), Screen::Home);
            self.refresh(api, config).await?;
            return Ok(false);
        }
        if matches!(&self.screen, Screen::Thread(reader) if reader.unavailable) {
            if !matches!(key.code, Key::Backspace | Key::Char('q' | '?')) {
                return Ok(false);
            }
        } else if self.plug.composer_blocked() {
            if key.code != Key::Esc {
                return Ok(false);
            }
            if let Screen::Thread(r) = &mut self.screen {
                r.closed_draft = r.composer.as_ref().map(drafts::View::id);
                r.detach_draft();
                return Ok(false);
            }
        }
        if key.code == Key::F(2) {
            if matches!(self.screen, Screen::Home)
                && self.plug.uses_rows()
                && self.list_mode == ListMode::Sessions
                && let Some(s) = self.sessions.current()
                && s.deletion_pending.is_none()
            {
                let previous = s.starting_directory(&s.session_host).cloned();
                self.screen = Screen::SessionDirectory(session_directory::Change {
                    session: s.key(),
                    directory: previous
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                    previous,
                });
            } else {
                self.choose_provider(config);
            }
            return Ok(false);
        }
        if self.file_key(key).await? {
            return Ok(false);
        }
        // Enter on a local draft is a reader action even when the editor
        // was in Insert or Visual mode before F5.
        let parked = matches!(&self.screen, Screen::Thread(r) if r.view.reply_parked);
        if let Screen::Thread(reader) = &mut self.screen
            && !reader.unavailable
        {
            if reader.command_key(api, key, &mut self.notice).await? {
                return Ok(false);
            }
            let reply_key = key.code == Key::Char(self.settings.reply)
                && !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
            if reader.view.draft.is_none()
                && matches!(reader.pilot_panel, PilotPanel::Closed)
                && (reply_key || matches!(key.code, Key::Enter | Key::Char('1' | '2')))
            {
                reader.check_decision()?;
            }
            if reader.view.reply_parked && (reply_key || key.code == Key::Enter) {
                reader.view.reply_parked = false;
                if reply_key {
                    return Ok(false);
                }
            }
            if (reply_key && reader.begin_reply())
                || reader.autopilot_key(api, key, h).await?
                || reader.answer_key(api, key).await?
            {
                return Ok(false);
            }
        }
        if let Screen::New {
            picker: Some(choice),
            draft,
            confirmed_host,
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
                        .unwrap_or(hosts.len());
                    let next = if matches!(key.code, Key::Up | Key::Char('k')) {
                        i.saturating_sub(1)
                    } else {
                        (i + 1).min(hosts.len().saturating_sub(1))
                    };
                    if let Some(host) = hosts.get(next) {
                        choice.host.clone_from(&host.host);
                    }
                }
                Key::Enter => match choice.action {
                    HostAction::Park { send } => self.park(api, config, send, None).await?,
                    HostAction::Commands => {
                        draft.set_placement(&draft.placement().1, Some(&choice.host));
                        *confirmed_host = Some(choice.host.clone());
                        if draft.text() == "/commands" {
                            draft.replace("/");
                        }
                        if let Screen::New { picker, .. } = &mut self.screen {
                            *picker = None;
                        }
                    }
                },
                Key::Esc => {
                    if let Screen::New { picker, .. } = &mut self.screen {
                        *picker = None;
                    }
                }
                _ => {}
            }
            return Ok(false);
        }
        if self.new_command_key(api, config, key).await? {
            return Ok(false);
        }
        if self.composer().is_some() || self.editor().is_some() {
            match key.code {
                Key::Esc if self.composer().is_some_and(|v| v.vim_escape()) => {}
                Key::Enter
                    if self.composer().is_some_and(|v| {
                        key.modifiers.contains(KeyModifiers::ALT)
                            || (!parked && v.vim_mode().is_some() && !v.vim_idle())
                    }) =>
                {
                    self.composer().unwrap().key(key)
                }
                Key::Esc => match &mut self.screen {
                    Screen::Thread(r) => {
                        r.closed_draft = r.composer.as_ref().map(drafts::View::id);
                        r.detach_draft();
                    }
                    Screen::New {
                        return_to: Some(key),
                        ..
                    } => {
                        let key = std::mem::take(key);
                        self.screen = Screen::Home;
                        self.open(api, key).await?;
                    }
                    _ => {
                        self.screen = Screen::Home;
                        self.refresh(api, config).await?;
                    }
                },
                Key::Enter | Key::F(4) | Key::F(5) => {
                    if matches!(self.screen, Screen::CreateSession(_)) {
                        if key.code == Key::Enter {
                            self.create_session(config, api).await?;
                        }
                    } else if let Screen::Thread(r) = &mut self.screen {
                        if r.view.first_prompt || key.code == Key::Enter {
                            r.submit_prompt(api, key.code == Key::Enter).await?;
                            self.refresh(api, config).await?;
                        } else if key.code == Key::F(5) {
                            check_text(r.view.draft.as_deref().unwrap())?;
                            r.view.reply_parked = true;
                        }
                    } else {
                        let send = key.code == Key::Enter;
                        if !config.children.is_empty()
                            && let Screen::New { picker, draft, .. } = &mut self.screen
                        {
                            check_text(&draft.text())?;
                            *picker = Some(HostChoice {
                                host: draft.placement().2.unwrap_or_else(|| config.host().into()),
                                action: HostAction::Park { send },
                            });
                            self.refresh(api, config).await?;
                        } else {
                            self.park(api, config, send, None).await?;
                        }
                    }
                }
                _ => {
                    if self.composer().is_some() {
                        self.edit_composer(config, key)?;
                    } else if let Some(text) = self.editor() {
                        edit_text(text, key);
                    }
                }
            }
            return Ok(false);
        }
        if key.code == Key::Char('q') {
            return Ok(true);
        }
        if matches!(self.screen, Screen::Home) && (!self.plug.uses_rows() || self.list.is_none()) {
            return Ok(false);
        }
        if key.code == Key::Char('?') {
            self.help = true;
            return Ok(false);
        }
        if matches!(self.screen, Screen::Home) {
            if let Some(index) = terminal::list_index(key, self.settings.base_index) {
                self.open_index(api, config, index).await?;
                return Ok(false);
            }
            if let Key::Char(c @ ('a' | 'r')) = key.code {
                return self.change_archive(api, config, c == 'a').await;
            }
        }
        match &mut self.screen {
            Screen::Workspaces(_)
            | Screen::DashboardForm(_)
            | Screen::CreateSession(_)
            | Screen::SessionDirectory(_)
            | Screen::RenameThread { .. }
            | Screen::Provider { .. } => {
                unreachable!("handled before editor keys")
            }
            Screen::Pairs(picker) => match key.code {
                Key::Esc => self.screen = Screen::Home,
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
                    self.screen = Screen::Home;
                }
                _ => {}
            },
            Screen::Home => self.panel_keypress(api, config, key).await?,
            Screen::Thread(reader) => {
                let s = &reader.data.summary;
                let anchor = reader
                    .shown
                    .as_ref()
                    .map(|f| &f.anchor)
                    .unwrap_or(&Anchor::Offscreen);
                match key.code {
                    Key::Tab if reader.view.draft.is_none() && reader.data.questions.len() > 1 => {
                        reader.closed_draft = None;
                        if let Some(i) = reader.data.question_index() {
                            let questions = &reader.data.questions;
                            let next = questions[(i + 1) % questions.len()].clone();
                            reader.selection = Some(decisions::Selection::Request(next.clone()));
                            reader.data.summary.pending_request = Some(next);
                            reader.view.focus_attention();
                        }
                    }
                    Key::F(6) if reader.view.draft.is_none() => {
                        let archived = !s.archived;
                        return self.change_archive(api, config, archived).await;
                    }
                    Key::Esc if !reader.shown.as_ref().is_some_and(ThreadFrame::at_bottom) => {
                        reader.selection = Some(decisions::Selection::Tail(
                            reader.data.active_turn_id.clone(),
                        ));
                        reader.view.scroll_to_bottom();
                    }
                    Key::Esc | Key::Backspace => {
                        if key.code == Key::Esc
                            && let Some(turn_id) = reader.interrupt_target()?
                        {
                            reader.command(api, Control::Stop { turn_id }).await?;
                            reader.selection = None;
                        } else if self.native_reader.is_none() {
                            // Reloading a live dashboard can detach its return
                            // path while this reader still has a parked reply.
                            if reader.view.draft.is_some() {
                                self.remember_reader();
                            }
                            self.screen = Screen::Home;
                        } else {
                            // A dedicated tmux reader has no dashboard. Return
                            // to its previous window if this view cannot load.
                            return Ok(reader.unavailable);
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
                        reader.selection = decisions::Selection::pending(s);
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
                            reader.selection = None;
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
                            reader.selection = None;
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
                        if let Some(frame) = &reader.shown {
                            reader.view.toggle_all_tools(frame);
                        }
                    }
                    Key::Char('O') => {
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
        if matches!(self.screen, Screen::Home) && self.list_mode == ListMode::Sessions {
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
                self.screen = Screen::Home;
                if let Some(list) = &mut self.list {
                    list.archived_threads = false;
                }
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
    (draft, menu): (&drafts::View, Option<&first_commands::NewCommands>),
    composer: Option<&ComposerLayout>,
    config: &Config,
    (w, h): (usize, usize),
    theme: Theme,
    parallax: Option<&mut Parallax>,
) -> Frame {
    if w == 0 || h == 0 {
        return (vec![], None);
    }
    let text = draft.text();
    let (_, settings, chosen) = draft.placement();
    let local = config.children.is_empty();
    let provider = super::provider::description(
        &settings,
        menu.and_then(|m| m.default_provider)
            .or(local.then_some(config.provider)),
    );
    let host = chosen.as_deref().unwrap_or(if local {
        config.host()
    } else {
        "Choose after Enter or F5"
    });
    let mut lines = vec![
        layout::paint(
            &clip(&format!("New thread / {session}"), w),
            theme.active_label.bold(),
        ),
        clip(&format!("Provider · {provider}"), w),
        clip(&format!("Host · {host}"), w),
    ];
    if chosen.as_deref().is_none_or(|name| name == config.host()) {
        lines.push(layout::muted(&clip(&workspace.display().to_string(), w)));
    }
    if h < 4 {
        let (session, gap, host) = layout::edges(session, host, w);
        lines[0] = layout::paint(&format!("{session}{gap}{host}"), theme.active_label.bold());
    }
    let mode = draft.vim_mode();
    let hints: &[&str] = match menu {
        Some(menu) if menu.host.is_none() => &[
            "Enter choose host for commands",
            "F2 provider",
            "Esc cancel",
        ],
        Some(_) => &[super::thread::COMMAND_HINT, "F2 provider"],
        None => &[
            "Enter send",
            "F5 draft",
            "/ commands",
            "/cd <path> directory",
            "F2 provider",
            "Ctrl+G editor",
            "Esc keep",
            "Ctrl+O commands",
        ],
    };
    let hints = hints
        .iter()
        .copied()
        .filter(|hint| {
            !matches!(mode, Some("INSERT" | "VISUAL"))
                || !matches!(*hint, "Enter send" | "Esc keep")
        })
        .map(String::from);
    let footer: Vec<_> = fields(hints, w)
        .iter()
        .map(|line| layout::muted(line))
        .collect();
    let (above, below) = composer
        .map(|c| c.surround(&footer, mode, w, h.saturating_sub(5), true))
        .unwrap_or_default();
    let suggestions = menu
        .filter(|m| m.host.is_some())
        .map(|m| {
            let room = h.saturating_sub(above.len() + below.len() + 1).min(5);
            m.picker.rows(&text, w, room, theme)
        })
        .unwrap_or_default();
    let h = h - suggestions.len();
    lines.truncate(h.saturating_sub(above.len() + below.len() + 1));
    let room = h - lines.len() - above.len() - below.len();
    let (prompt, cursor) =
        layout::prompt_band_selected(&text, draft.caret(), draft.selection(), w, room, theme);
    let start = h - below.len() - prompt.len();
    let heading = lines.len();
    lines.resize(start - above.len(), String::new());
    if text.is_empty()
        && let Some(mark) = parallax
    {
        mark.paint(&mut lines[heading..], w);
    }
    lines.extend(above);
    lines.extend(prompt);
    lines.extend(suggestions);
    lines.extend(below);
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
    let mut plugins =
        plug::Client::start(clean, thread.is_some() || native_reader.is_some()).await?;
    let settings = match &handoff {
        Some(origin) => origin.settings.clone(),
        None => std::env::var("TMUX_PANE")
            .ok()
            .and_then(|pane| Settings::read(&pane).ok())
            .unwrap_or_default(),
    };
    let mut app = ClientWindow::new(
        config,
        settings,
        directory,
        native_reader,
        handoff.is_some(),
    );
    let dashboard = thread.is_none();
    plugins.bind(&mut app);
    if let Some(key) = thread {
        app.open(api, key).await?;
        if plugins.configured()
            && let Err(error) = app.refresh_list(api, config, app.list_mode).await
        {
            app.notice = error.to_string();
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
        plugins.initial_home(&mut app, api, config).await?;
    }
    let mut theme = terminal::theme(&app.settings);
    let standalone = handoff.is_none() && std::env::var_os("TMUX").is_none();
    let mut panes = Panes::new(app);
    plugins.arrange(&mut panes, config);
    let mut tabs = Tabs::new(panes, plugins.initial_tab_name());
    let mut last_tmux = None;
    let mut shortcuts = Shortcuts::default();
    let mut reader_prefix = ReaderPrefix::Idle;
    let mut deferred = None;
    let mut queued = std::collections::VecDeque::new();
    let mut terminal = Terminal::open()?;
    let mut first_frame = true;
    let mut last_focus = None;
    let mut focused = true;
    let mut next = Instant::now() + REFRESH;
    let exit = loop {
        let panes = tabs.panes();
        // Consume an already queued chord without flashing the list or waiting for more input.
        if matches!(reader_prefix, ReaderPrefix::Pending) && !event::poll(Duration::ZERO)? {
            reader_prefix.show_list(panes.active(), api, config).await;
            next = Instant::now() + REFRESH;
        }
        if matches!(reader_prefix, ReaderPrefix::Idle) && panes.active().left_region_reader() {
            plugins.leave_panel(panes.active());
        }
        let due = Instant::now() >= next;
        if due {
            let discarded = panes.active().drafts.poll_discards();
            if !discarded.is_empty() {
                for pane in tabs.all().flat_map(|panes| &mut panes.items) {
                    let app = &mut pane.app;
                    if app
                        .recovery
                        .as_ref()
                        .is_some_and(|r| r.contains_discarded(&discarded))
                    {
                        app.recovery = None;
                        app.notice = "Draft discarded · reopen :Drafts".into();
                    }
                }
            }
        }
        let panes = tabs.panes();
        let mut refreshing = false;
        for pane in &mut panes.items {
            if matches!(pane.app.screen, Screen::Home) {
                pane.app.dashboard_review = None;
            }
            pane.app.sync_draft();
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
        let area = tabs.area(w as usize, h as usize);
        plugins.poll(&mut tabs, api, config, area).await;
        let panes = tabs.panes();
        if let Some((path, line)) = panes.active().plug.take_source_jump() {
            drop(terminal);
            let result = prompt_editor::open_source(&path, line, handoff.as_deref());
            terminal = Terminal::open()?;
            panes.active().plug.finish_source_jump(result.is_ok());
            next = Instant::now();
            continue;
        }
        let active = panes.active().plug.id;
        if last_focus.replace(active) != Some(active)
            && let Some(view) = panes.active().composer()
        {
            view.focus();
        }

        let loading_commands = panes.active().sync_commands(api, config).await;
        for pane in &mut panes.items {
            pane.app.parallax.begin_frame(
                window.as_ref(),
                (focused && pane.app.plug.id == active).then(Instant::now),
            );
        }
        let ((lines, cursor), h) = tabs.frame(config, w as usize, h as usize, theme, &plugins);
        let closing_tab = tabs.closing;
        let panes = tabs.panes();
        let plug_poll = plugins.poll_interval(panes);
        let multiple = panes.items.len() > 1;
        let closing = panes.closing;
        // Keep the previous frame until the selected home is mounted. A
        // reload notice on a blank frame would announce readiness while
        // the next command still has to wait for the factory reply.
        if panes.active().plug.mounting()
            || panes.active().plug.loading_reader()
            || panes.active().plug.loading_composer()
            || (first_frame && panes.waiting_for_dashboard(area))
        {
            tokio::time::sleep(Duration::from_millis(2)).await;
            continue;
        }
        first_frame = false;
        // The frame checks the actual view dimensions before a pending
        // activation can replace it with a reader.
        if panes.finish_region_open(config).await {
            continue;
        }
        let app = panes.active();
        terminal.draw(lines, cursor)?;
        let mut poll_for = next
            .saturating_duration_since(Instant::now())
            .min(plug_poll);
        if let Some(frame) = app.parallax.deadline() {
            poll_for = poll_for.min(frame.saturating_duration_since(Instant::now()));
        }
        if app.files.as_ref().is_some_and(files::Picker::loading) {
            poll_for = poll_for.min(Duration::from_millis(12));
        }
        if refreshing || loading_commands {
            poll_for = poll_for.min(Duration::from_millis(40));
        }
        let input = if let Some((event, original)) = deferred.take() {
            if let Some(target) = app.reader_decision(&event)
                && original != Some(target)
            {
                app.notice = "Reader changed · review before acting".into();
                continue;
            }
            event
        } else if let Some(event) = queued.pop_front() {
            event
        } else if event::poll(poll_for)? {
            let event = event::read()?;
            if app.files.is_some()
                && event
                    .as_key_press_event()
                    .is_some_and(|k| k.code == Key::Esc)
            {
                queued = terminal::after_escape()?;
            }
            event
        } else {
            continue;
        };
        match &input {
            Event::FocusLost => {
                focused = false;
                app.plug.cancel_dashboard_input();
                app.end_reader_access();
                plugins.end_draft_access(app);
            }
            Event::FocusGained => focused = true,
            // tmux can deliver keys after reporting a focus loss.
            Event::Key(_) | Event::Paste(_)
                if !focused
                    && (app.plug.live_regions()
                        || matches!(app.screen, Screen::Thread(_))
                        || app.has_draft_view()
                        || app.plug.at_dashboard()
                        || (app.plug.panels().is_some() && matches!(app.screen, Screen::Home))
                        || app.dashboard_review.is_some()) =>
            {
                continue;
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => app.parallax.reset(),
            Event::Paste(_) => app.parallax.reset(),
            _ => {}
        }
        // Preserve type-ahead across asynchronous Lua calls. Query edits can
        // supersede previous edits, but selection must use the latest results.
        if app.recovery.is_some() && matches!(input, Event::Key(_) | Event::Paste(_)) {
            if let Event::Key(key) = input
                && key.kind == KeyEventKind::Press
            {
                app.recovery_key(key.code, api, &plugins).await;
            }
            continue;
        }
        if plugins.defer_input(&app.plug, &input)
            || (app.plug.panels().is_some()
                && app.list.is_none()
                && matches!(app.screen, Screen::Home)
                && app.pending.is_some()
                && !app.plug.overlay()
                && app.connection_error.is_empty()
                && matches!(input, Event::Key(_) | Event::Paste(_)))
        {
            let original = app.reader_decision(&input);
            deferred = Some((input, original));
            tokio::time::sleep(Duration::from_millis(2)).await;
            continue;
        }
        if matches!(input, Event::Paste(_) | Event::FocusLost)
            || matches!(&input, Event::Key(key) if key.kind != KeyEventKind::Release)
        {
            app.plug.cancel_private_call();
        }
        match input {
            Event::Resize(..) => terminal.resized(),
            Event::Key(key) if closing_tab && key.kind != KeyEventKind::Release => {
                tabs.closing = false;
                if matches!(key.code, Key::Char('y' | 'Y'))
                    && let Err(error) = tabs.confirm_close(&plugins, api, config).await
                {
                    tabs.panes().active().notice = error.to_string();
                }
            }
            Event::Key(key) if closing && key.kind != KeyEventKind::Release => {
                panes.closing = false;
                if matches!(key.code, Key::Char('y' | 'Y')) {
                    plugins.close(panes.active());
                    panes.close();
                }
            }
            Event::Paste(content) if !closing && !closing_tab => {
                if app.plug.overlay() {
                    if let Err(error) = app.plug.paste(&content) {
                        app.notice = error.to_string();
                    }
                } else if app.plug.composer_blocked() {
                    continue;
                } else if let Some(view) = app.composer() {
                    view.insert(&content.replace("\r\n", "\n").replace('\r', "\n"));
                } else if let Some(text) = app.editor() {
                    text.push_str(&content.replace("\r\n", "\n").replace('\r', "\n"));
                }
            }
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if !app.plug.modal()
                    && app.dashboard_review.is_none()
                    && app.native_reader.is_none()
                    && let Some(action) = shortcuts.press(&app.settings, key, multiple)
                {
                    if matches!(action, Shortcut::Unbound)
                        && let Some(tab) = app.plug.tab_mapping(&app.settings, key)
                    {
                        // A slow prefix may have temporarily put the session
                        // list over this tab's reader. Keep it with its owner.
                        if let ReaderPrefix::Browsing(reader) = std::mem::take(&mut reader_prefix) {
                            app.screen = Screen::Thread(reader);
                        }
                        if let Err(error) = tabs.action(tab, &plugins, api, config).await {
                            tabs.panes().active().notice = error.to_string();
                        }
                        continue;
                    }
                    if matches!(action, Shortcut::Unbound)
                        && let Some(window) = app.plug.window_mapping(&app.settings, key)
                    {
                        if let Err(error) = panes.window_action(window, area, api, config).await {
                            panes.active().notice = error.to_string();
                        }
                        continue;
                    }
                    // Keep plugin buffers focused until a pane or tmux chord.
                    if app.plug.buffer_open()
                        && !app.plug.at_dashboard()
                        && !matches!(action, Shortcut::Toggle | Shortcut::Pane(_))
                    {
                        if matches!(action, Shortcut::Prefix) {
                            app.plug.cancel_movement();
                        }
                        continue;
                    }
                    // A Lua dashboard has its own bindings and selection.
                    // Never route a digit, archive or rename to a hidden row.
                    if !app.plug.uses_rows()
                        && matches!(action, Shortcut::Sessions | Shortcut::SelectIndex(_))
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
                        && plugins
                            .mapped(app, api, config, &mut reader_prefix, key)
                            .await
                    {
                        continue;
                    }
                    if matches!(action, Shortcut::Prefix) {
                        app.plug.cancel_movement();
                    }
                    let Some(action) = reader_prefix.resolve(app, api, config, action).await else {
                        if let Err(e) = app.key(api, config, &plugins, key, h).await {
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
                            app.plug.cancel_movement();
                            if standalone && last_tmux.is_none() {
                                match Origin::current() {
                                    Ok(origin) => last_tmux = Some(origin),
                                    Err(err) => app.notice = err.to_string(),
                                }
                            }
                            if let Some(origin) = handoff.as_deref_mut().or(last_tmux.as_mut()) {
                                app.end_reader_access();
                                plugins.end_draft_access(app);
                                app.drafts.retry();
                                if app.drafts.dirty() {
                                    app.notice = "Draft not saved · :Drafts to retry".into();
                                    continue;
                                }
                                drop(terminal);
                                let returned = match origin.visit_tmux() {
                                    Ok(None) => break Exit::Detached,
                                    Ok(Some(next_origin)) => {
                                        *origin = next_origin;
                                        for pane in tabs.all().flat_map(|panes| &mut panes.items) {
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
                                        true
                                    }
                                    Err(e) => {
                                        app.notice = e.to_string();
                                        false
                                    }
                                };
                                terminal = Terminal::open()?;
                                if returned && plugins.has_attachment() {
                                    plugins.returned(&mut tabs, api, config).await;
                                    first_frame = true;
                                }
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
                match plugins.key(&mut tabs, api, config, area, key).await {
                    Ok(true) => continue,
                    Ok(false) => {}
                    Err(e) => {
                        tabs.panes().active().notice = format!("{e:#}");
                        continue;
                    }
                }
                let app = tabs.panes().active();
                let mut edited = String::new();
                if prompt_editor::shortcut(key) {
                    app.files = None;
                    plugins.end_draft_access(app);
                    if let Screen::Thread(reader) = &mut app.screen
                        && reader.view.draft.is_none()
                        && matches!(reader.pilot_panel, PilotPanel::Closed)
                        && reader.command_output.is_none()
                        && !app.help
                        && let Err(error) = reader.check_decision()
                    {
                        app.notice = error.to_string();
                        continue;
                    }
                }
                if prompt_editor::shortcut(key)
                    && let Some(prompt) = app.external_prompt(&mut edited)
                {
                    drop(terminal);
                    let result = prompt.edit(handoff.as_deref());
                    terminal = Terminal::open()?;
                    if result.is_ok() {
                        app.replace_prompt(edited);
                    }
                    app.notice = result.err().map_or_else(String::new, |e| format!("{e:#}"));
                    next = Instant::now();
                    continue;
                }
                match app.key(api, config, &plugins, key, h).await {
                    Ok(true) if app.can_quit => {
                        app.drafts.retry();
                        if !app.drafts.dirty() {
                            break Exit::Close;
                        }
                        app.notice = "Draft not saved · :Drafts to retry".into();
                    }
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
        let _ = tabs.panes().active().save_last_session(config);
    }
    Ok(exit)
}
