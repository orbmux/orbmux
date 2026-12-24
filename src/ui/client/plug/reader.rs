//! A live view owns its pending activation and its path back from the reader.
//! Neither conversation data nor a parked editor crosses the Lua boundary.
use super::{
    Api, ClientWindow, Config, Conversation, Instant, ListMode, Panes, ReaderUpdate, Result, Root,
    Screen, address, data::Snapshot, refresh,
};
use anyhow::{Context, ensure};
use tokio::task::JoinHandle;

pub(super) struct Opening {
    pub target: String,
    pub started: Instant,
    pub job: JoinHandle<Result<(ReaderUpdate, refresh::List)>>,
}

impl Drop for Opening {
    fn drop(&mut self) {
        self.job.abort();
    }
}

pub(super) struct Origin {
    pub target: String,
    // The tree may change while this reader is open. A pane number is not stable.
    source: u64,
    // None means the user picked the reader already behind the view.
    previous: Option<Screen>,
    position: Option<(String, usize)>,
    current: String,
    last_session: Option<String>,
    list_mode: ListMode,
    session: String,
    archived: bool,
}

impl ClientWindow {
    pub(in crate::ui::client) fn left_region_reader(&self) -> bool {
        let Some(origin) = self.plug.buffer.as_ref().and_then(|b| b.reader.as_ref()) else {
            return false;
        };
        match &self.screen {
            Screen::Home => true,
            Screen::Thread(reader) => reader.key != origin.target,
            // Temporary forms can return to the same reader.
            _ => false,
        }
    }

    pub(super) fn open_region(&mut self, api: &Api<'_>) -> Result<()> {
        let state = &mut self.plug;
        let Some(view) = state.buffer.as_mut().and_then(|b| b.regions.as_mut()) else {
            return Ok(());
        };
        // Never queue Enter behind movement or a pending layout.
        if view.opening.is_some() {
            return Ok(());
        }
        self.notice.clear();
        let Some(target) = view.target(&state.visible)? else {
            return Ok(());
        };
        let api = api.background();
        let key = target.clone();
        view.opening = Some(Opening {
            target,
            started: Instant::now(),
            job: tokio::spawn(async move {
                let reader = Conversation::load(&api, &key, true, None).await?;
                let list = refresh::List::load(&api).await?;
                Ok((reader, list))
            }),
        });
        Ok(())
    }
}

impl Panes {
    pub(in crate::ui::client) async fn finish_region_open(&mut self, config: &Config) -> bool {
        let Some(view) = self
            .active()
            .plug
            .buffer
            .as_mut()
            .and_then(|b| b.regions.as_mut())
        else {
            return false;
        };
        if !view.opening.as_ref().is_some_and(|o| o.job.is_finished()) {
            return false;
        }
        let mut opening = view.opening.take().unwrap();
        let result = (&mut opening.job)
            .await
            .map_err(anyhow::Error::from)
            .and_then(|result| result)
            .and_then(|(reader, list)| {
                self.enter_region(config, &opening.target, opening.started, reader, list, None)
            });
        if let Err(error) = result {
            self.active().notice = format!("{error:#}");
        }
        true
    }

    fn following_reader(&self) -> Option<usize> {
        let source = &self.items[self.focus];
        let links = source.app.plug.registry.connections.as_ref()?;
        let reader = links.reader.as_deref()?;
        self.items.iter().position(|pane| {
            let app = &pane.app;
            pane.name.as_deref() == Some(reader)
                && app.plug.id != source.app.plug.id
                && !app.plug.pinned
                && app.plug.invoking.is_none()
                && !app.plug.modal()
                && app.navigation()
                && matches!(app.plug.root, Root::Mounted)
                && app.plug.buffer.is_some()
        })
    }

    pub(in crate::ui::client) fn enter_dashboard_thread(
        &mut self,
        config: &Config,
        key: &str,
        started: Instant,
        update: ReaderUpdate,
        list: refresh::List,
    ) -> Result<()> {
        let source = self.active();
        ensure!(source.dashboard_foreground(), "Dashboard no longer active");
        let snapshot = source
            .plug
            .catalog
            .clone()
            .context("Dashboard unavailable")?;
        self.enter_region(config, key, started, update, list, Some(&snapshot))
    }

    fn enter_region(
        &mut self,
        config: &Config,
        key: &str,
        started: Instant,
        update: ReaderUpdate,
        list: refresh::List,
        dashboard: Option<&Snapshot>,
    ) -> Result<()> {
        let ReaderUpdate::Full(data, menu) = update else {
            anyhow::bail!("Missing reader snapshot");
        };
        ensure!(address(&data.summary) == key, "Thread address changed");
        let archived = data.summary.archived;
        // A linked reader follows the active workspace. An explicit open
        // of an archived row stays in the archive's originating window.
        let following = self
            .following_reader()
            .filter(|_| !archived)
            .map(|index| (index, list.clone()));
        let source = self.active();
        source.pending = None;
        source.apply_list(config, source.list_mode, list)?;
        let matches = |row: &super::Summary| {
            row.address() == key
                && row.online
                && row.session_host == data.summary.session_host
                && row.session_id == data.summary.session_id
        };
        let bound = if let Some(snapshot) = dashboard {
            // A mapping can choose a row other than the highlighted one.
            // Verify that exact row in both the original and fresh scopes.
            let rows = if archived {
                &snapshot.archived_threads
            } else {
                &snapshot.threads
            };
            Some(
                rows.iter()
                    .find(|row| matches(row))
                    .context("Dashboard target changed")?,
            )
        } else {
            // Normal Enter must still select the same highlighted region
            // after installing the latest list, even on a same-count reorder.
            let Some(view) = source.plug.buffer.as_ref().and_then(|b| b.regions.as_ref()) else {
                return Ok(());
            };
            ensure!(
                view.target(&source.plug.visible)?.as_deref() == Some(key),
                "Thread list changed · select again"
            );
            None
        };
        let available = |app: &ClientWindow| match bound {
            Some(row) => app.plug.catalog.as_ref().is_some_and(|data| {
                if archived {
                    data.archived_threads.contains(row)
                } else {
                    data.threads.contains(row)
                }
            }),
            None => !archived && app.plug.visible.iter().any(matches),
        };
        ensure!(available(source), "Thread no longer available");
        let source_id = source.plug.id;
        if let Some((index, snapshot)) = following {
            // A linked reader can have a narrower workspace. Never install a
            // conversation there using the explorer's visibility alone.
            let reader = &mut self.items[index].app;
            reader.pending = None;
            if reader
                .apply_list(config, reader.list_mode, snapshot)
                .is_ok()
                && available(reader)
            {
                self.focus = index;
            }
        }
        let app = self.active();
        if app.plug.buffer.is_none() {
            // A panel command has no buffer to suspend. An ordinary region
            // view covering that same home still needs its own return path.
            ensure!(
                dashboard.is_some() && app.dashboard_foreground(),
                "Dashboard no longer active"
            );
            app.install_reader(key.to_owned(), *data, menu, started);
            app.notice.clear();
            return Ok(());
        }
        let mut origin = app.region_origin(source_id, key);
        if let Screen::Thread(reader) = &mut app.screen
            && reader.key == key
        {
            reader.apply_snapshot(started, ReaderUpdate::Full(data, menu), true);
        } else {
            let previous = app.install_reader(key.to_owned(), *data, menu, started);
            origin.previous.get_or_insert(previous);
        }
        app.plug.buffer.as_mut().unwrap().reader = Some(origin);
        app.notice.clear();
        Ok(())
    }
}

impl ClientWindow {
    fn region_origin(&mut self, source: u64, target: &str) -> Box<Origin> {
        // A second open replaces the reader and its return address. Keep the
        // original view underneath it and let install_reader park the reply.
        if let Some(mut origin) = self.plug.buffer.as_mut().and_then(|b| b.reader.take()) {
            origin.source = source;
            target.clone_into(&mut origin.target);
            return origin;
        }
        Box::new(Origin {
            target: target.to_owned(),
            source,
            previous: None,
            position: self.list_position(),
            current: self.current_thread.clone(),
            last_session: self.last_session.clone(),
            list_mode: self.list_mode,
            session: self.sessions.selected.clone(),
            archived: self.sessions.archived,
        })
    }

    pub(super) async fn return_to_regions(
        &mut self,
        api: &Api<'_>,
        config: &Config,
    ) -> Option<u64> {
        let Screen::Thread(reader) = &self.screen else {
            return None;
        };
        let window = self.plug.buffer.as_mut()?;
        let origin = window.reader.take_if(|o| o.target == reader.key)?;
        self.pending = None;
        if let Some(mut previous) = origin.previous {
            self.remember_reader();
            // install_reader parked the original editor in the normal cache.
            // It remains recoverable if the user leaves via a different command.
            if let Screen::Thread(reader) = &mut previous
                && let Some(saved) = self.reader_views.remove(&reader.key)
            {
                reader.view = saved.view;
                reader.view.reply_key = Some(self.settings.reply);
                reader.answer_to = saved.answer;
                reader.composer = saved.composer;
                reader.sync_draft();
            }
            self.screen = previous;
        }
        self.restore_position(origin.position);
        self.current_thread = origin.current;
        self.last_session = origin.last_session;
        // A slow prefix chord can preview another session's members. Don't
        // expose those numbered rows under the restored tab, even for a frame.
        if self.list_mode != origin.list_mode
            || self.sessions.selected != origin.session
            || self.sessions.archived != origin.archived
        {
            self.list_mode = origin.list_mode;
            self.sessions.selected = origin.session;
            self.sessions.archived = origin.archived;
            if let Some(list) = &mut self.list {
                list.rows.clear();
                list.empty_sessions.clear();
            }
            self.poll_refresh(api, config, true).await;
        }
        self.notice.clear();
        Some(origin.source)
    }
}
