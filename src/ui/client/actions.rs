//! Translate an authenticated foreground input into host UI. A Lua callback
//! can identify a row, but can neither supply form values nor confirm them.
use super::*;
use crate::plugins::runtime::{
    Summary,
    dashboard::{Request, Snapshot},
};

const STALE: &str = "Dashboard target changed · try again";

pub(super) struct Review {
    request: Request,
    workspace: Option<String>,
    generation: u64,
    peers: Vec<Summary>,
    archived: bool,
}

pub(super) enum Form {
    Rename {
        title: &'static str,
        field: &'static str,
        name: String,
    },
    Confirm {
        prompt: String,
        ready: bool,
    },
}

impl Form {
    fn confirm(prompt: String) -> Screen {
        Screen::DashboardForm(Self::Confirm {
            prompt,
            ready: false,
        })
    }

    pub(super) fn input(&mut self) -> Option<&mut String> {
        match self {
            Self::Rename { name, .. } => Some(name),
            _ => None,
        }
    }

    pub(super) fn frame(&mut self, w: usize, h: usize, theme: Theme) -> Frame {
        match self {
            Self::Rename { title, field, name } => layout::name_form(
                title,
                field,
                name,
                "Enter save | Ctrl+U clear | Esc cancel",
                w,
                h,
                theme,
            ),
            Self::Confirm { prompt, ready } => {
                let mut lines = layout::wrap(prompt, w);
                *ready = h > lines.len() && w >= 12;
                lines.truncate(h.saturating_sub(1));
                lines.push(clip(
                    if *ready {
                        "y confirm | Esc cancel"
                    } else {
                        "Resize or Esc cancel"
                    },
                    w,
                ));
                (lines, None)
            }
        }
    }
}

impl Review {
    // Always use a new host snapshot. The user can leave a name form or
    // deletion review open while another client edits workspace membership.
    async fn validate(
        &self,
        app: &ClientWindow,
        api: &Api<'_>,
        config: &Config,
    ) -> Result<(refresh::List, Snapshot)> {
        use Request::*;
        ensure!(
            self.workspace == app.workspace && self.generation == app.plug.generation(),
            STALE
        );
        let list = refresh::List::load(api).await?;
        // The host chooser is also the route out of a workspace that was
        // deleted or renamed in another client. It never gives Lua its rows.
        if matches!(self.request, WorkspaceBrowse) {
            return Ok((list, Snapshot::default()));
        }
        let data = list.dashboard(&Projects::load(config)?, self.workspace.as_deref(), None)?;
        match &self.request {
            WorkspaceBrowse | WorkspaceCreate | SessionCreate => {}
            WorkspaceSelect(w) | WorkspaceRename(w) => {
                ensure!(data.workspaces.contains(w), STALE);
                ensure!(
                    !w.name.is_empty() || matches!(self.request, WorkspaceSelect(_)),
                    "Unassigned cannot be renamed"
                );
            }
            SessionSelect(s)
            | SessionRename(s)
            | SessionMembership(s)
            | SessionArchive(s)
            | SessionRestore(s)
            | SessionDelete(s)
            | ThreadCreate(s, _) => {
                let rows = if s.archived {
                    &data.archived_sessions
                } else {
                    &data.sessions
                };
                let mut current = rows
                    .iter()
                    .find(|row| row.address() == s.address())
                    .context(STALE)?
                    .clone();
                if matches!(self.request, SessionDelete(_)) {
                    // A partial delete changes this flag. Only the deletion
                    // dialog can request another preview and a fresh decision.
                    current.deletion_pending = s.deletion_pending;
                } else {
                    ensure!(!current.deletion_pending, "Session deletion pending");
                }
                ensure!(&current == s, STALE);
                ensure!(
                    s.online || matches!(self.request, SessionSelect(_)),
                    "Session owner offline"
                );
                if let ThreadCreate(_, Some(host)) = &self.request {
                    ensure!(host.online && data.hosts.contains(host), "Host unavailable");
                }
            }
            ThreadOpen(t) | ThreadRename(t) | ThreadPair(t) | ThreadArchive(t)
            | ThreadRestore(t) => {
                let rows = if self.archived {
                    &data.archived_threads
                } else {
                    &data.threads
                };
                ensure!(t.online && rows.contains(t), STALE);
                ensure!(
                    !data
                        .sessions
                        .iter()
                        .chain(&data.archived_sessions)
                        .any(|s| s.session_host == t.session_host
                            && s.session_id == t.session_id
                            && s.deletion_pending),
                    "Session deletion pending"
                );
                if let Screen::RenameThread { original, .. } = &app.screen {
                    ensure!(
                        list.rows
                            .iter()
                            .any(|r| address(r) == t.address() && &r.thread_name == original),
                        STALE
                    );
                }
                if let Screen::Pairs(picker) = &app.screen {
                    let peer = self
                        .peers
                        .iter()
                        .find(|row| row.address() == picker.selected())
                        .context(STALE)?;
                    ensure!(peer.online && data.threads.contains(peer), STALE);
                }
            }
        }
        Ok((list, data))
    }
}

impl ClientWindow {
    pub(super) fn clear_dashboard_data(&mut self) {
        if self.plug.dashboard_configured() {
            self.plug.staged = None;
            self.list = None;
            self.plug.observe(Vec::new());
            self.plug.observe_catalog(
                Snapshot {
                    workspace: self.workspace.clone(),
                    ..Default::default()
                },
                Default::default(),
            );
            self.sessions.records.clear();
            self.hosts.clear();
        }
    }

    pub(super) fn switch_workspace(&mut self, plugins: &plug::Client, workspace: Option<String>) {
        plugins.close(self);
        self.plug.reset();
        self.list = None;
        self.workspace = workspace;
        self.list_mode = ListMode::Active;
    }

    async fn finish_form(
        &mut self,
        plugins: &plug::Client,
        api: &Api<'_>,
        config: &Config,
        request: &Request,
        name: Option<String>,
    ) -> Result<()> {
        use Request::*;
        match request {
            WorkspaceSelect(w) => self.switch_workspace(plugins, Some(w.name.clone())),
            WorkspaceRename(w) => {
                let name = name.context("Missing name")?;
                Projects::rename(config, &w.name, &name)?;
                if self.workspace.as_deref() == Some(&w.name) {
                    self.switch_workspace(plugins, Some(name));
                }
            }
            SessionRename(s) => {
                let name = name.context("Missing name")?;
                check_text(&name)?;
                api::body(api.post("/sessions/rename").json(&SessionName {
                    session: s.address(),
                    name,
                }))
                .await?;
            }
            SessionArchive(s) | SessionRestore(s) => {
                api::body(api.set_archived(s.address(), matches!(request, SessionArchive(_))))
                    .await?;
            }
            ThreadArchive(t) | ThreadRestore(t) => {
                api::body(
                    api.control(Control::ArchiveThread {
                        archived: matches!(request, ThreadArchive(_)),
                    })
                    .query(&[
                        ("thread", t.address()),
                        ("session", format!("{}/{}", t.session_host, t.session_id)),
                    ]),
                )
                .await?;
            }
            _ => anyhow::bail!(STALE),
        }
        Ok(())
    }

    // Existing host forms retain their own input and confirmation semantics.
    // Revalidate just before forwarding the deciding key to such a form.
    pub(super) async fn dashboard_key(
        &mut self,
        plugins: &plug::Client,
        api: &Api<'_>,
        config: &Config,
        key: KeyEvent,
    ) -> Result<bool> {
        let custom = matches!(self.screen, Screen::DashboardForm(_));
        let confirm = match &mut self.screen {
            Screen::DashboardForm(Form::Confirm { ready, .. }) => {
                *ready && key.code == Key::Char('y') && key.modifiers.is_empty()
            }
            Screen::DashboardForm(Form::Rename { name, .. }) => {
                if !matches!(key.code, Key::Esc | Key::Enter) {
                    edit_text(name, key);
                    return Ok(true);
                }
                key.code == Key::Enter
            }
            Screen::Delete(_) => matches!(key.code, Key::Enter | Key::Char('r')),
            Screen::Workspaces(_) => matches!(key.code, Key::Enter | Key::Char('m' | '0'..='9')),
            Screen::Pairs(_) => matches!(key.code, Key::Enter | Key::Char('u')),
            Screen::RenameThread { .. } | Screen::CreateSession(_) => key.code == Key::Enter,
            _ => {
                self.dashboard_review = None;
                return Ok(false);
            }
        };
        if confirm {
            if key.kind != KeyEventKind::Press {
                return Ok(true);
            }
            let review = self.dashboard_review.as_ref().unwrap();
            if let Err(e) = review.validate(self, api, config).await {
                self.screen = Screen::Home;
                self.dashboard_review = None;
                self.refresh(api, config).await?;
                return Err(e);
            }
            if custom {
                let request = review.request.clone();
                let name = self.editor().map(|s| s.trim().to_owned());
                self.finish_form(plugins, api, config, &request, name)
                    .await?;
            }
        }
        if custom && (confirm || matches!(key.code, Key::Esc | Key::Char('n' | 'q'))) {
            self.dashboard_review = None;
            self.screen = Screen::Home;
            self.refresh(api, config).await?;
        }
        Ok(custom)
    }
}

impl Panes {
    pub(super) async fn dashboard_action(
        &mut self,
        plugins: &plug::Client,
        api: &Api<'_>,
        config: &Config,
        request: Request,
    ) -> Result<()> {
        use Request::*;
        let app = self.active();
        ensure!(app.dashboard_foreground(), STALE);
        app.pending = None;
        app.notice.clear();
        let archived = matches!(&request, ThreadRestore(_))
            || matches!(&request,ThreadOpen(t) if app.plug.archived_row(t));
        let mut review = Review {
            request,
            archived,
            workspace: app.workspace.clone(),
            generation: app.plug.generation(),
            peers: vec![],
        };
        let (list, data) = review.validate(app, api, config).await?;
        let mut needs_review = true;
        match &review.request {
            SessionSelect(s) => {
                app.last_session = Some(s.address());
                app.sessions.selected = s.address();
                app.sessions.archived = false;
                return app.apply_list(config, app.list_mode, list);
            }
            SessionCreate => app.create_session_form(config),
            WorkspaceBrowse | WorkspaceCreate | SessionMembership(_) => {
                let current = match &review.request {
                    SessionMembership(s) => Some(s.address()),
                    _ => None,
                };
                let mut picker = WorkspaceBrowser::open(
                    config,
                    app.workspace.as_deref(),
                    current,
                    &list.records,
                )?;
                if matches!(review.request, WorkspaceCreate) {
                    picker.start_create();
                }
                app.screen = Screen::Workspaces(picker);
            }
            WorkspaceSelect(w) => {
                let name = if w.name.is_empty() {
                    "Unassigned"
                } else {
                    &w.name
                };
                app.screen = Form::confirm(format!("Switch workspace to {name}?"));
            }
            WorkspaceRename(w) => {
                app.screen = Screen::DashboardForm(Form::Rename {
                    title: "Rename workspace",
                    field: "Workspace name",
                    name: w.name.clone(),
                })
            }
            SessionRename(s) => {
                app.screen = Screen::DashboardForm(Form::Rename {
                    title: "Rename session",
                    field: "Session name",
                    name: s.session_name.clone(),
                })
            }
            SessionDelete(s) => {
                let dialog = Deletion::preview(api, s.address()).await?;
                review.validate(app, api, config).await?;
                app.screen = Screen::Delete(dialog);
            }
            SessionArchive(s) | SessionRestore(s) => {
                let verb = if s.archived { "Restore" } else { "Archive" };
                app.screen = Form::confirm(format!(
                    "{verb} session {}?\n{}",
                    s.session_name,
                    s.address()
                ));
            }
            ThreadArchive(t) | ThreadRestore(t) => {
                let verb = if matches!(review.request, ThreadArchive(_)) {
                    "Archive"
                } else {
                    "Restore"
                };
                app.screen =
                    Form::confirm(format!("{verb} thread {}?\n{}", t.thread_name, t.address()));
            }
            ThreadCreate(s, host) => {
                app.compose_in(
                    api,
                    config,
                    s.address(),
                    s.session_name.clone(),
                    host.as_ref().map(|h| h.host.clone()),
                    Some(s.workspace_name.clone()),
                )
                .await?;
                needs_review = false;
            }
            ThreadOpen(t) => {
                let started = Instant::now();
                let update = Conversation::load(api, &t.address(), true, None).await?;
                // As with Enter, the reader checks the resolved identity
                // against both the original and the post-load scope.
                let list = refresh::List::load(api).await?;
                return self.enter_dashboard_thread(config, &t.address(), started, update, list);
            }
            ThreadRename(t) => {
                let row = list
                    .rows
                    .iter()
                    .find(|r| address(r) == t.address())
                    .context(STALE)?;
                app.screen = Screen::RenameThread {
                    target: thread_target(row),
                    original: row.thread_name.clone(),
                    name: row.thread_name.clone(),
                    previous: Box::new(Screen::Home),
                };
            }
            ThreadPair(t) => {
                let mut picker = super::super::pairs::Picker::open(api, t.address()).await?;
                let (_, fresh) = review.validate(app, api, config).await?;
                review.peers = data
                    .threads
                    .into_iter()
                    .filter(|row| row.online && fresh.threads.contains(row))
                    .collect();
                picker.restrict(&review.peers);
                app.screen = Screen::Pairs(picker);
            }
        }
        plugins.leave_panel(app);
        app.dashboard_review = needs_review.then(|| Box::new(review));
        Ok(())
    }
}
