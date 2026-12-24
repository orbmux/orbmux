//! Translate reader and form state into exact local draft identities.
use super::{Target, View};
use crate::ui::client::{
    Api, ClientWindow, Conversation, PendingRequest, Reader, ReaderUpdate, RequestKind, Screen,
    address, refresh, session_key,
};
use anyhow::{Result, ensure};

impl Target {
    // A park request may create an unknown session. Verify the owner before
    // restoring an uncreated prompt and again before transferring its text.
    pub(in crate::ui::client) async fn check_placement(
        api: &Api<'_>,
        session: &str,
        host: Option<&str>,
    ) -> Result<()> {
        let list = refresh::List::load(api).await?;
        let owner = session.split_once('/').map(|(owner, _)| owner);
        let record = match list.hosts.iter().find(|h| Some(h.host.as_str()) == owner) {
            Some(panel) if panel.online => list.records.get(session),
            Some(_) => None,
            // A child can hold a thread owned by a parent outside its tree.
            None => list.local.iter().find(|s| s.key() == session),
        };
        ensure!(
            record.is_some_and(|s| !s.archived && s.deletion_pending.is_none()),
            "Original session unavailable · draft kept"
        );
        if let Some(host) = host {
            ensure!(
                list.hosts.iter().any(|h| h.host == host && h.online),
                "Host {host} unavailable · draft kept"
            );
        }
        Ok(())
    }

    pub(in crate::ui::client) fn thread(
        data: &Conversation,
        answer: Option<&PendingRequest>,
    ) -> Self {
        let session = session_key(&data.summary);
        let thread = address(&data.summary);
        if let Some(request) = answer {
            Self::Answer {
                session,
                thread,
                turn: request.turn_id.clone(),
                request: request.id.clone(),
            }
        } else if data.needs_first_prompt() {
            Self::First { session, thread }
        } else {
            Self::Reply { session, thread }
        }
    }

    pub(in crate::ui::client) fn check(
        &self,
        data: &Conversation,
    ) -> Result<Option<PendingRequest>> {
        ensure!(!data.summary.archived, "Thread archived · draft kept");
        let answer = if let Self::Answer { turn, request, .. } = self {
            let question = data
                .questions
                .iter()
                .chain(data.summary.pending_request.iter())
                .find(|r| {
                    r.kind == RequestKind::Question && r.turn_id == *turn && r.id == *request
                });
            ensure!(
                question.is_some(),
                "This question has closed. Esc keeps the answer in :Drafts."
            );
            question.cloned()
        } else {
            ensure!(
                data.summary.pending_request.is_none(),
                "A request arrived while you were writing. Press Esc to review it."
            );
            ensure!(
                !data.saved_draft,
                "A parked prompt is already present · draft kept"
            );
            None
        };
        ensure!(
            *self == Self::thread(data, answer.as_ref()),
            "Original draft target changed · see :Drafts"
        );
        Ok(answer)
    }
}

impl Reader {
    pub(in crate::ui::client) fn attach_draft(&mut self, view: View) {
        self.composer = Some(view);
        self.closed_draft = None;
        self.view.reply_parked = false;
        self.sync_draft();
    }

    pub(in crate::ui::client) fn detach_draft(&mut self) {
        self.composer = None;
        self.view.draft = None;
        self.view.draft_caret = None;
        self.view.draft_selection = 0..0;
        self.view.selecting_command = false;
        self.view.reply_parked = false;
        self.answer_to = None;
    }

    // ThreadView is also the standalone transcript renderer. Its text is
    // a presentation snapshot only, never the source of a submission.
    pub(in crate::ui::client) fn sync_draft(&mut self) {
        // The navigation shortcut opens a transient command picker. Once
        // it becomes ordinary input, protect it just like a typed reply.
        // A pre-existing reply must never be replaced by the command line.
        if self.composer.is_none()
            && let Some(text) = &self.view.draft
            && !crate::ui::commands::command_text(text, self.has_agent_commands())
        {
            let view = self.drafts.blank(Target::thread(&self.data, None));
            view.replace(text);
            self.composer = Some(view);
        }
        if let Some(view) = &self.composer {
            if !view.live() {
                self.detach_draft();
                return;
            }
            self.view.draft = Some(view.text());
            self.view.draft_caret = Some(view.caret());
            self.view.draft_selection = view.selection();
        }
    }

    pub(in crate::ui::client) async fn validate_draft(&self, api: &Api<'_>) -> Result<()> {
        let Some(view) = &self.composer else {
            return Ok(());
        };
        let ReaderUpdate::Full(data, _) = Conversation::load(api, &self.key, false, None).await?
        else {
            anyhow::bail!("Cannot verify draft target")
        };
        let target = view.target();
        let question = target.check(&data)?;
        ensure!(
            question == self.answer_to,
            "Original question changed · draft kept"
        );
        ensure!(
            target == Target::thread(&self.data, self.answer_to.as_ref()),
            "Original draft target changed · see :Drafts"
        );
        Ok(())
    }
}

impl ClientWindow {
    pub(in crate::ui::client) fn composer(&self) -> Option<&View> {
        match &self.screen {
            Screen::New {
                draft,
                picker: None,
                ..
            } => Some(draft),
            Screen::Thread(r)
                if !r.unavailable
                    && !r.view.reply_parked
                    && r.command_output.is_none()
                    && matches!(r.pilot_panel, crate::ui::autopilot::Panel::Closed) =>
            {
                r.composer.as_ref()
            }
            _ => None,
        }
    }

    pub(in crate::ui::client) fn sync_draft(&mut self) {
        match &mut self.screen {
            Screen::Thread(reader) => reader.sync_draft(),
            Screen::New { draft, .. } if !draft.live() => {
                self.screen = Screen::Home;
                if !self.plug.dashboard_configured() {
                    self.list.get_or_insert_default();
                }
            }
            _ => {}
        }
    }
}
