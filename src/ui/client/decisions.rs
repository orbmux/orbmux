//! A jump to an offscreen decision and the following confirmation can be
//! separated by any number of redraws, including changes by another reader.
use super::{
    Anchor, ClientWindow, Event, Key, PendingRequest, PilotPanel, Reader, RequestKind, Screen,
    Status, ThreadSummary, Uuid, prompt_editor, session_key,
};
use anyhow::{Context, Result, bail, ensure};

#[derive(PartialEq)]
pub(super) enum Selection {
    Request(PendingRequest),
    Review(Uuid),
    Tail(Option<String>),
}

// A Lua command can open a different thread while the client is holding the
// next key. Preserve type-ahead, but never replay a decision on its destination.
#[derive(PartialEq)]
pub(super) struct Deferred {
    reader: Uuid,
    session: String,
    turn: Option<String>,
    decision: Option<Selection>,
    draft: Option<Uuid>,
    saved_draft: bool,
    archived: bool,
}

impl ClientWindow {
    pub(super) fn reader_decision(&self, event: &Event) -> Option<Deferred> {
        let (Screen::Thread(reader), Event::Key(key)) = (&self.screen, event) else {
            return None;
        };
        if self.help
            || self.plug.overlay()
            || reader.command_output.is_some()
            || !matches!(reader.pilot_panel, PilotPanel::Closed)
        {
            return None;
        }
        let frame = reader.shown.as_ref()?;
        let summary = &reader.data.summary;
        let actionable = match key.code {
            Key::Enter => !matches!(frame.anchor, Anchor::Offscreen) || reader.composer.is_some(),
            Key::F(6) => reader.view.draft.is_none(),
            Key::Esc => frame.at_bottom() && reader.data.active_turn_id.is_some(),
            Key::Char('1' | '2') => {
                matches!(&frame.anchor, Anchor::Request(r) if r.kind == RequestKind::Approval)
            }
            _ => {
                summary.pending_request.is_some()
                    && (key.code == Key::Char(self.settings.reply) || prompt_editor::shortcut(*key))
            }
        };
        actionable.then(|| Deferred {
            reader: reader.instance,
            session: session_key(summary),
            turn: reader.data.active_turn_id.clone(),
            decision: Selection::pending(summary),
            draft: reader.composer.as_ref().map(|view| view.id()),
            saved_draft: reader.data.saved_draft,
            archived: summary.archived,
        })
    }
}

impl Selection {
    pub fn pending(summary: &ThreadSummary) -> Option<Self> {
        if let Some(request) = &summary.pending_request {
            Some(Self::Request(request.clone()))
        } else if summary.status == Status::ReadyForReview {
            summary.result_id.map(Self::Review)
        } else {
            None
        }
    }

    pub fn question(&self) -> Option<&PendingRequest> {
        match self {
            Self::Request(request) if request.kind == RequestKind::Question => Some(request),
            _ => None,
        }
    }
}

impl Reader {
    pub(super) fn interrupt_target(&mut self) -> Result<Option<String>> {
        if let Some(Selection::Tail(turn)) = &self.selection
            && turn != &self.data.active_turn_id
        {
            self.selection = None;
            bail!("Turn changed · review the current turn");
        }
        Ok(self.data.active_turn_id.clone())
    }

    pub(super) fn check_decision(&mut self) -> Result<()> {
        let frame = self
            .shown
            .as_ref()
            .context("Wait for the reader to refresh")?;
        let summary = &self.data.summary;
        let current_request = |request| summary.pending_request.as_ref() == Some(request);
        let current_result = |id| {
            summary.pending_request.is_none()
                && summary.status == Status::ReadyForReview
                && summary.result_id == Some(id)
        };
        match &self.selection {
            Some(Selection::Request(request)) if !current_request(request) => {
                self.selection = None;
                bail!("Request changed · review the current request");
            }
            Some(Selection::Review(id)) if !current_result(*id) => {
                self.selection = None;
                bail!("Result changed · review the current result");
            }
            _ => {}
        }
        // Never reinterpret a stale frame as a different action, even if the
        // same key can answer, send a parked draft or accept a submission.
        ensure!(
            match &frame.anchor {
                Anchor::Request(request) => current_request(request),
                Anchor::Review(id) => current_result(*id),
                Anchor::Latest => Selection::pending(summary).is_none(),
                Anchor::Offscreen => true,
            },
            "Conversation changed · review the current item"
        );
        Ok(())
    }
}
