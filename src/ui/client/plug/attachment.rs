//! Decide on the foreground view before drawing. Only the two places where
//! the client takes the terminal can request a decision.
use super::*;
use crate::plugins::runtime::attachment::{Context, Decision};

const SNAPSHOT_WAIT: Duration = Duration::from_secs(1);

impl ClientWindow {
    pub(in crate::ui::client) fn at_attachment_home(&self) -> bool {
        matches!(self.screen, Screen::Home)
            && !self.help
            && !self.has_private_input()
            && !self.plug.modal()
            && self.plug.panel.is_none()
            && if !self.plug.uses_rows() {
                self.plug.at_dashboard()
            } else {
                self.list_mode == ListMode::Active
                    && !self.plug.buffer_open()
                    && self
                        .list
                        .as_ref()
                        .is_some_and(|list| !list.archived_threads)
            }
    }
}

impl Client {
    pub(in crate::ui::client) fn has_attachment(&self) -> bool {
        self.registry.attachment.is_some()
    }

    // All windows in a tab share the same effective bindings and factories.
    // The client's registry always describes the user's ordinary home.
    pub(super) fn page_registry(&self, name: Option<&str>) -> Rc<Registry> {
        let Some(name) = name else {
            return self.registry.clone();
        };
        let mut registry = (*self.registry).clone();
        if let Some(error) = registry.attachment_errors.get(name) {
            registry.layout = None;
            registry.dashboard = Some(Err(error.clone()));
            registry.recovering_layout = true;
        } else {
            registry.layout = registry
                .attachment
                .as_ref()
                .and_then(|policy| policy.layouts.get(name))
                .cloned();
            registry.dashboard = None;
            registry.recovering_layout = false;
        }
        Rc::new(registry)
    }

    fn select_layout(&self, app: &mut ClientWindow, name: String) {
        app.plug.set_registry(self.page_registry(Some(&name)));
        app.plug.layout_name = Some(name);
        app.list = None;
    }

    pub(in crate::ui::client) async fn initial_home(
        &self,
        app: &mut ClientWindow,
        api: &Api<'_>,
        config: &Config,
    ) -> Result<()> {
        app.list_mode = ListMode::Sessions;
        let Some(runtime) = self.runtime.as_ref().filter(|_| self.has_attachment()) else {
            let list = refresh::List::load(api).await?;
            app.restore_last_session(config, &list);
            return app.apply_list(config, app.list_mode, list);
        };
        let snapshot = snapshot(api, config, app.workspace.as_deref()).await;
        if let Some((list, _)) = &snapshot {
            app.restore_last_session(config, list);
        }
        let context = Context {
            reason: "initial",
            can_resume: false,
            waiting: snapshot.as_ref().map(|(_, count)| *count),
        };
        let generation = self.registry.generation;
        match runtime.attached(generation, context).await {
            Ok(Decision::Resume) => {}
            // An explicit dashboard request shows threads across the workspace.
            Ok(Decision::Dashboard) => app.list_mode = ListMode::Active,
            Ok(Decision::Layout(name)) => {
                if runtime
                    .prepare_attachment(generation, Some(name.clone()))
                    .await
                    .is_ok_and(|documents| self.buffers.fits(&documents))
                {
                    self.select_layout(app, name);
                } else {
                    app.notice = "OrbAttached · layout unavailable".into();
                }
            }
            Err(_) => app.notice = "OrbAttached · using configured home".into(),
        }
        if let Some((list, _)) = snapshot {
            app.apply_list(config, app.list_mode, list)?;
        } else {
            if !app.plug.dashboard_configured() {
                app.list.get_or_insert_default();
            }
            app.connection_error = "Disconnected · retrying".into();
        }
        Ok(())
    }

    pub(in crate::ui::client) async fn returned(
        &self,
        tabs: &mut Tabs,
        api: &Api<'_>,
        config: &Config,
    ) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        // Any in-flight refresh predates this handoff. Do not let it overwrite
        // the foreground snapshot or a status line affected by the callback.
        for pane in &mut tabs.panes().items {
            pane.app.pending = None;
            pane.app.plug.statusline.reload();
        }
        if self
            .choose_dashboard(runtime, tabs, api, config)
            .await
            .is_err()
        {
            tabs.panes().active().notice = "OrbAttached · resumed previous view".into();
        }
    }

    async fn choose_dashboard(
        &self,
        runtime: &Runtime,
        tabs: &mut Tabs,
        api: &Api<'_>,
        config: &Config,
    ) -> Result<()> {
        let snapshot = snapshot(api, config, tabs.panes().active().workspace.as_deref()).await;
        let context = Context {
            reason: "tmux",
            can_resume: true,
            waiting: snapshot.as_ref().map(|(_, count)| *count),
        };
        let generation = self.registry.generation;
        let decision = runtime.attached(generation, context).await;
        let Some((list, _)) = snapshot else {
            return decision.map(|_| ());
        };
        let layout = match decision {
            Ok(Decision::Dashboard) => None,
            Ok(Decision::Layout(name)) => Some(name),
            other => {
                if matches!(tabs.panes().active().screen, Screen::Home) {
                    Tabs::reconcile(tabs.panes(), config, &list)?;
                }
                return other.map(|_| ());
            }
        };
        if tabs.reuse_dashboard(layout.as_deref(), config, &list)? {
            return Ok(());
        }
        let documents = runtime
            .prepare_attachment(generation, layout.clone())
            .await?;
        ensure!(self.buffers.fits(&documents), "Buffer limit reached");
        let mut home = tabs.panes().active().sibling(config);
        self.bind(&mut home);
        home.list_mode = ListMode::Active;
        if let Some(name) = layout {
            self.select_layout(&mut home, name);
        }
        home.apply_list(config, home.list_mode, list)?;
        let mut panes = Panes::new(home);
        self.arrange(&mut panes, config);
        tabs.open_dashboard(panes);
        Ok(())
    }
}

// Count only eligible rows, before any session filter. Keep the same list
// for the chosen dashboard and never send rows or draft text to the hook.
async fn snapshot(
    api: &Api<'_>,
    config: &Config,
    workspace: Option<&str>,
) -> Option<(refresh::List, usize)> {
    let list = tokio::time::timeout(SNAPSHOT_WAIT, refresh::List::load(api))
        .await
        .ok()?
        .ok()?;
    let projects = if workspace.is_some() {
        Projects::load(config).ok()?
    } else {
        Projects::default()
    };
    let waiting = list
        .visible(&projects, workspace)
        .filter(|(row, online, _)| *online && row.status == Status::WaitingForYou)
        .count();
    Some((list, waiting))
}
