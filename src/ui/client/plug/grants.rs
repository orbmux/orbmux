//! Draft approval and the private callback lifecycle belong to the host.
//! No target names, handles or data are added to the ordinary plugin registry.
use super::*;
use crate::plugins::runtime::drafts::{self as bridge, Grant, Permissions, Review};
use std::sync::{Arc, atomic::AtomicBool};

#[derive(Default)]
pub(super) struct State {
    scope: Option<(Option<String>, drafts::Version)>,
    grants: HashMap<String, Arc<Grant>>,
    pub review: Option<Dialog>,
    pending: Option<Pending>,
}

struct Pending {
    valid: Arc<AtomicBool>,
    grant: Arc<Grant>,
    version: drafts::Version,
    output: Option<bridge::Output>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.valid.store(false, Ordering::Release);
    }
}

impl Drop for State {
    fn drop(&mut self) {
        for grant in self.grants.values() {
            grant.revoke();
        }
    }
}

impl State {
    pub(super) fn retire(&mut self, owner: &str) {
        if let Some(grant) = self.grants.remove(owner) {
            grant.revoke();
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.grant.review.name == owner)
        {
            self.pending = None;
        }
        if self
            .review
            .as_ref()
            .and_then(|d| d.identity.as_ref())
            .is_some_and(|r| r.name == owner)
        {
            self.review = None;
        }
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.review.as_ref().is_some_and(|d| d.identity.is_none())
    }

    pub fn granted(&self, name: &str) -> bool {
        self.grants.get(name).is_some_and(|g| g.active())
    }

    pub(super) fn permissions(&self) -> impl Iterator<Item = (&str, Permissions)> {
        self.grants
            .iter()
            .filter(|(_, g)| g.active())
            .map(|(name, g)| (name.as_str(), g.permissions))
    }

    fn set(&mut self, review: Review, permissions: Permissions) {
        self.pending = None;
        let name = review.name.clone();
        if let Some(old) = self.grants.remove(&name) {
            old.revoke();
        }
        if permissions != Permissions::default() {
            self.grants.insert(name, Grant::new(review, permissions));
        }
    }
}

fn permissions(words: &str) -> Result<(&str, Permissions)> {
    let mut args = words.split_whitespace();
    let name = args.next().context("Expected a loaded plugin name")?;
    let mut rights = Permissions::default();
    for arg in args {
        let flag = match arg {
            "read" => &mut rights.read,
            "edit" => &mut rights.edit,
            "submit" => &mut rights.submit,
            _ => anyhow::bail!("Expected read, edit or submit"),
        };
        ensure!(!*flag, "Duplicate draft permission");
        *flag = true;
    }
    Ok((name, rights))
}

pub(super) struct Dialog {
    identity: Option<Review>,
    permissions: Permissions,
    version: drafts::Version,
    offset: usize,
    ready: bool,
}

impl Dialog {
    pub(super) fn frame(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        let Some(identity) = &self.identity else {
            return (vec![clip("Checking draft plugin source…", w)], None);
        };
        let target = match &self.version.target {
            drafts::Target::First { session, thread } => {
                format!("First prompt · {thread} · session {session}")
            }
            drafts::Target::Reply { session, thread } => {
                format!("Reply · {thread} · session {session}")
            }
            drafts::Target::Answer {
                session,
                thread,
                turn,
                request,
            } => {
                format!("Answer · {thread} · session {session} · turn {turn} · request {request:?}")
            }
            drafts::Target::New {
                session, id, host, ..
            } => format!(
                "New prompt {id} · {session} · {}",
                host.as_deref().unwrap_or("host undecided")
            ),
        };
        let mut lines = vec!["Allow private draft access?".to_owned(), target];
        if self.permissions.read {
            lines.push("read · see text and selection".into());
        }
        if self.permissions.edit {
            lines.push("edit · change text or selection".into());
        }
        if self.permissions.submit {
            lines
                .push("submit · send this prompt or reply when you invoke a command or key".into());
        }
        lines.push("This view and client only. Replaces previous permissions.".into());
        lines.push("The plugin and its dependencies can remember data until unloaded.".into());
        lines.extend(identity.sources.iter().cloned());
        let body = layout::wrap(&lines.join("\n"), w);
        let room = h.saturating_sub(1);
        let end = body.len().saturating_sub(room);
        self.offset = self.offset.min(end);
        self.ready = self.offset == end && room > 0 && w >= 12;
        let mut rows: Vec<_> = body.into_iter().skip(self.offset).take(room).collect();
        if h > 0 {
            rows.resize(room, String::new());
            let hint = if self.ready {
                "y allow   Esc deny"
            } else {
                "j/k scroll   Esc deny"
            };
            rows.push(layout::paint(&clip(hint, w), theme.active_label.bold()));
        }
        (rows, None)
    }
}

impl Pane {
    pub(in crate::ui::client) fn cancel_private_call(&mut self) {
        self.private.pending = None;
    }

    pub(in crate::ui::client) fn clear_grants(&mut self) {
        self.private = State::default();
    }

    pub(in crate::ui::client) fn has_grants(&self) -> bool {
        !self.private.grants.is_empty()
    }
}

impl ClientWindow {
    pub(in crate::ui::client) fn has_draft_view(&self) -> bool {
        self.draft_view().is_some()
    }

    fn draft_view(&self) -> Option<&drafts::View> {
        if self.help
            || self.plug.composer_blocked()
            || self.recovery.is_some()
            || self.plug.buffer_open()
            || self.plug.panel().is_some()
        {
            return None;
        }
        match &self.screen {
            Screen::Thread(reader)
                if !reader.unavailable
                    && reader.command_output.is_none()
                    && matches!(reader.pilot_panel, PilotPanel::Closed) =>
            {
                reader.composer.as_ref()
            }
            Screen::New {
                draft,
                picker: None,
                ..
            } => Some(draft),
            _ => None,
        }
        .filter(|view| view.live())
    }

    fn still_in_scope(&self) -> bool {
        let Some((workspace, version)) = &self.plug.private.scope else {
            return false;
        };
        if workspace != &self.workspace || !self.draft_view().is_some_and(|v| v.still_open(version))
        {
            return false;
        }
        match &self.screen {
            Screen::Thread(reader) => version.target.check(&reader.data).is_ok(),
            Screen::New { .. } => true,
            _ => false,
        }
    }

    fn check_workspace(&self, config: &Config, target: &drafts::Target) -> Result<()> {
        if let Some(workspace) = &self.workspace {
            let session = match target {
                drafts::Target::First { session, .. }
                | drafts::Target::Reply { session, .. }
                | drafts::Target::Answer { session, .. }
                | drafts::Target::New { session, .. } => session,
            };
            let projects = Projects::load(config)?;
            ensure!(
                projects.owner(session) == workspace,
                "Draft workspace changed"
            );
            projects.granted_sessions(workspace)?;
        }
        Ok(())
    }

    async fn validate_scope(&self, api: &Api<'_>, config: &Config) -> Result<()> {
        let view = self.draft_view().context("Open a draft and use Ctrl+O")?;
        match &self.screen {
            Screen::Thread(reader) => reader.validate_draft(api).await?,
            Screen::New { .. } => {
                let drafts::Target::New { session, host, .. } = view.target() else {
                    unreachable!()
                };
                drafts::Target::check_placement(api, &session, host.as_deref()).await?;
            }
            _ => anyhow::bail!("No draft in this view"),
        }
        self.check_workspace(config, &view.target())
    }

    async fn checked_draft(
        &mut self,
        plugins: &Client,
        api: &Api<'_>,
        config: &Config,
    ) -> Result<&drafts::View> {
        if let Err(error) = self.validate_scope(api, config).await {
            plugins.end_draft_access(self);
            return Err(error);
        }
        self.draft_view().context("Draft unavailable")
    }

    pub(super) async fn finish_draft_job(
        &mut self,
        plugins: &Client,
        api: &Api<'_>,
        config: &Config,
        result: bridge::Response,
    ) -> Result<()> {
        ensure!(self.still_in_scope(), "Draft scope changed");
        match result {
            bridge::Response::Review(result) => {
                let Some(dialog) = &mut self.plug.private.review else {
                    return Ok(());
                };
                match result {
                    Ok(identity) => dialog.identity = Some(identity),
                    Err(message) => {
                        self.plug.private.review = None;
                        anyhow::bail!(message)
                    }
                }
            }
            bridge::Response::Finished(valid, result) => {
                let Some(mut pending) = self
                    .plug
                    .private
                    .pending
                    .take_if(|p| Arc::ptr_eq(&p.valid, &valid))
                else {
                    return Ok(());
                };
                pending.output = Some(result.map_err(anyhow::Error::msg)?);
                self.checked_draft(plugins, api, config)
                    .await?
                    .check_version(&pending.version)?;
                plugins.send(Job::Draft(
                    self.plug.route(),
                    Box::new(bridge::Job::Verify(pending.grant.clone(), valid)),
                ))?;
                self.plug.private.pending = Some(pending);
            }
            bridge::Response::Verified(valid) => {
                let Some(mut pending) = self
                    .plug
                    .private
                    .pending
                    .take_if(|p| Arc::ptr_eq(&p.valid, &valid))
                else {
                    return Ok(());
                };
                let output = pending.output.take().context("Missing private operation")?;
                if let Err(error) = self.check_workspace(config, &pending.version.target) {
                    plugins.end_draft_access(self);
                    return Err(error);
                }
                let view = self.draft_view().context("Draft unavailable")?;
                view.check_version(&pending.version)?;
                let rights = pending.grant.permissions;
                ensure!(
                    pending.grant.active() && valid.load(Ordering::Acquire),
                    "Draft access expired"
                );
                if output.submit {
                    ensure!(
                        rights.submit
                            && output.edits.is_empty()
                            && output.selection.is_none()
                            && matches!(
                                pending.version.target,
                                drafts::Target::Reply { .. } | drafts::Target::First { .. }
                            ),
                        "Host action required"
                    );
                    let Screen::Thread(reader) = &mut self.screen else {
                        anyhow::bail!("Host action required")
                    };
                    ensure!(
                        reader.answer_to.is_none() && !reader.view.selecting_command,
                        "Host action required"
                    );
                    reader.submit_checked(api, true).await?;
                    plugins.end_draft_access(self);
                    self.refresh(api, config).await?;
                } else {
                    if !output.edits.is_empty() || output.selection.is_some() {
                        ensure!(rights.edit, "Draft edit denied");
                        view.apply_plugin(&pending.version, &output.edits, output.selection)
                            .map_err(|_| anyhow::anyhow!("Draft edit rejected"))?;
                        self.sync_draft();
                    }
                    self.notice = "Draft command complete".into();
                }
            }
        }
        Ok(())
    }
}

impl Client {
    pub(in crate::ui::client) fn end_draft_access(&self, app: &mut ClientWindow) {
        if app.plug.private.scope.is_some() {
            app.plug.clear_grants();
            let _ = self.send(Job::Reap);
        }
    }

    pub(super) fn check_scopes(&self, tabs: &mut Tabs) {
        let active = tabs.panes().active().plug.id;
        let mut reap = false;
        for pane in tabs.all().flat_map(|panes| &mut panes.items) {
            let app = &mut pane.app;
            if app.plug.private.scope.is_some()
                && (active != app.plug.id || self.reloading.is_some() || !app.still_in_scope())
            {
                app.plug.clear_grants();
                reap = true;
            }
        }
        if reap {
            let _ = self.send(Job::Reap);
        }
    }

    pub(super) async fn review_draft(
        &self,
        app: &mut ClientWindow,
        api: &Api<'_>,
        config: &Config,
        args: &str,
    ) -> Result<()> {
        let (name, rights) = permissions(args)?;
        ensure!(
            rights != Permissions::default(),
            "Use :Plug draft <plugin> read edit submit · choose permissions"
        );
        ensure!(
            self.reloading.is_none() && self.registry.loaded.contains_key(name),
            "Load the plugin first"
        );
        let version = app.checked_draft(self, api, config).await?.version()?;
        ensure!(
            !rights.submit
                || matches!(
                    version.target,
                    drafts::Target::First { .. } | drafts::Target::Reply { .. }
                ),
            "Host action required · only ordinary prompts and replies can be submitted"
        );
        app.plug.revision += 1;
        self.send(Job::Draft(
            app.plug.route(),
            Box::new(bridge::Job::Review(name.into())),
        ))?;
        app.plug.private.scope = Some((app.workspace.clone(), version.clone()));
        app.plug.private.review = Some(Dialog {
            identity: None,
            permissions: rights,
            version,
            offset: 0,
            ready: false,
        });
        Ok(())
    }

    pub(super) fn revoke_draft(&self, app: &mut ClientWindow, args: &str) -> Result<()> {
        let (name, remove) = permissions(args)?;
        let state = &mut app.plug.private;
        let grant = state
            .grants
            .get(name)
            .filter(|grant| grant.active())
            .context("No draft grant for this plugin")?;
        let mut keep = grant.permissions;
        if remove == Permissions::default() {
            keep = Permissions::default();
        } else {
            keep.read &= !remove.read;
            keep.edit &= !remove.edit;
            keep.submit &= !remove.submit;
        }
        state.set(grant.review.clone(), keep);
        app.notice = format!("Draft access revoked · {name}");
        let _ = self.send(Job::Reap);
        Ok(())
    }

    pub(super) async fn review_key(
        &self,
        app: &mut ClientWindow,
        api: &Api<'_>,
        config: &Config,
        key: KeyEvent,
    ) -> Result<()> {
        let state = &mut app.plug.private;
        let dialog = state.review.as_mut().unwrap();
        match key.code {
            Key::Esc | Key::Char('n' | 'q') => state.review = None,
            Key::Down | Key::Char('j') => dialog.offset = dialog.offset.saturating_add(1),
            Key::Up | Key::Char('k') => dialog.offset = dialog.offset.saturating_sub(1),
            Key::Home => dialog.offset = 0,
            Key::End => dialog.offset = usize::MAX,
            Key::Char('y')
                if dialog.ready && key.modifiers.is_empty() && key.kind == KeyEventKind::Press =>
            {
                let dialog = state.review.take().unwrap();
                ensure!(
                    self.reloading.is_none() && app.still_in_scope(),
                    "Draft scope changed"
                );
                app.checked_draft(self, api, config)
                    .await?
                    .check_version(&dialog.version)?;
                let identity = dialog.identity.context("Review unavailable")?;
                app.notice = format!("Draft access granted · {}", identity.name);
                app.plug.private.set(identity, dialog.permissions);
                let _ = self.send(Job::Reap);
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) async fn invoke_draft(
        &self,
        app: &mut ClientWindow,
        api: &Api<'_>,
        config: &Config,
        owner: &str,
        action: bridge::Invocation,
    ) -> Result<()> {
        let grant = app
            .plug
            .private
            .grants
            .get(owner)
            .cloned()
            .context("No draft grant · use :Plug draft")?;
        ensure!(
            self.reloading.is_none() && grant.active() && app.still_in_scope(),
            "Draft access expired"
        );
        let view = app.checked_draft(self, api, config).await?;
        let version = view.version()?;
        let rights = grant.permissions;
        let valid = Arc::new(AtomicBool::new(true));
        let input = bridge::Input {
            valid: valid.clone(),
            text: rights.read.then(|| view.text()),
            selection: rights.read.then(|| view.selection()),
            edit: rights.edit,
            submit: rights.submit,
        };
        app.plug.revision += 1;
        app.notice.clear();
        self.send(Job::Draft(
            app.plug.route(),
            Box::new(bridge::Job::Invoke(grant.clone(), action, input)),
        ))?;
        app.plug.private.pending = Some(Pending {
            valid,
            grant,
            version,
            output: None,
        });
        Ok(())
    }
}
