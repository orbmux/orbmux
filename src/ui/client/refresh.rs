//! Fetch periodic data off the terminal loop. Only the pane owns the editor,
//! selection and scroll state, including edits made while a fetch is pending.
use super::{
    Api, ClientWindow, Config, Conversation, HostInfo, HostPanel, Panel, Projects, ReaderUpdate,
    Screen, Session, ThreadSummary, address, api, session_key, session_panel,
};
use crate::{plugins::runtime::Summary, ui::pairs::Picker};
use anyhow::Result;
use std::{
    collections::{BTreeMap, HashSet},
    time::Instant,
};
use tokio::task::JoinHandle;
use uuid::Uuid;

mod dashboard;

#[derive(Clone)]
pub(super) struct List {
    pub hosts: Vec<HostInfo>,
    pub records: BTreeMap<String, Session>,
    pub rows: Vec<ThreadSummary>,
    pub local: Vec<Session>,
    public_thread_names: BTreeMap<String, String>,
}

impl List {
    pub async fn load(api: &Api<'_>) -> Result<Self> {
        let panels: Vec<HostPanel> = api::json(
            api.get("/hosts")
                .query(&[("summary_only", true), ("plugin_names", true)]),
        )
        .await?;
        let local = api::json(api.get("/sessions")).await?;
        Ok(Self::from_panels(panels, local))
    }

    fn from_panels(panels: Vec<HostPanel>, local: Vec<Session>) -> Self {
        let mut hosts = Vec::new();
        let mut records = BTreeMap::new();
        let mut rows = Vec::new();
        let mut public_thread_names = BTreeMap::new();
        for mut panel in panels {
            public_thread_names.extend(panel.public_thread_names.into_iter().filter(|(key, _)| {
                key.split_once('/')
                    .is_some_and(|(host, _)| host == panel.info.host)
            }));
            hosts.push(panel.info);
            records.extend(panel.sessions.into_iter().map(|s| (s.key(), s)));
            panel.threads.sort_by(|a, b| {
                (&a.thread_name, &a.thread_id).cmp(&(&b.thread_name, &b.thread_id))
            });
            rows.extend(panel.threads);
        }
        for row in &mut rows {
            if let Some(session) = records.get(&session_key(row)) {
                row.session_name.clone_from(&session.session_name);
            }
        }
        Self {
            hosts,
            records,
            rows,
            local,
            public_thread_names,
        }
    }

    pub fn plugin_summaries(&self, projects: &Projects, workspace: Option<&str>) -> Vec<Summary> {
        let mut rows: Vec<_> = self
            .visible(projects, workspace)
            .map(|(row, online, workspace)| {
                let name = self.public_thread_names.get(&address(row));
                super::plug::summary(row, online, workspace, name)
            })
            .collect();
        Self::public_order(&mut rows);
        rows
    }

    // The operator's order can reveal private text even after replacing the titles.
    fn public_order(rows: &mut [Summary]) {
        for host in rows.chunk_by_mut(|a, b| a.execution_host == b.execution_host) {
            host.sort_unstable_by(|a, b| {
                (&a.thread_name, &a.thread_id).cmp(&(&b.thread_name, &b.thread_id))
            });
        }
    }

    /// Active threads across the pane's workspace, before narrowing to one session.
    pub fn visible<'a>(
        &'a self,
        projects: &'a Projects,
        workspace: Option<&'a str>,
    ) -> impl Iterator<Item = (&'a ThreadSummary, bool, &'a str)> {
        let mut seen = HashSet::new();
        self.rows.iter().filter_map(move |row| {
            let session = session_key(row);
            let owner = projects.owner(&session);
            if row.archived
                || self.records.get(&session).is_some_and(|s| s.archived)
                || workspace.is_some_and(|name| name != owner)
                || !seen.insert(address(row))
            {
                return None;
            }
            let online = self
                .hosts
                .iter()
                .any(|h| h.host == row.execution_host && h.online);
            Some((row, online, owner))
        })
    }

    pub fn sort_by_session(&mut self, ancestors: &[String]) {
        fn key<'a>(
            row: &'a ThreadSummary,
            ancestors: &[String],
        ) -> (Panel<'a>, &'a str, &'a str, &'a str) {
            (
                session_panel(row, ancestors),
                &row.thread_name,
                &row.execution_host,
                &row.thread_id,
            )
        }
        self.rows
            .sort_by(|a, b| key(a, ancestors).cmp(&key(b, ancestors)));
    }
}

#[derive(Clone, PartialEq)]
enum Target {
    List,
    Thread {
        key: String,
        with_list: bool,
        revision: Option<Uuid>,
    },
    Pairs(String),
}

enum Snapshot {
    List(List),
    Thread(ReaderUpdate, Option<Result<List>>),
    Pairs(Picker),
}

impl Target {
    async fn fetch(self, api: Api<'static>) -> Result<Snapshot> {
        Ok(match self {
            Self::List => Snapshot::List(List::load(&api).await?),
            Self::Pairs(source) => Snapshot::Pairs(Picker::open(&api, source).await?),
            Self::Thread {
                key,
                with_list,
                revision,
            } => {
                let data = Conversation::load(&api, &key, false, revision).await?;
                let list = if with_list {
                    Some(List::load(&api).await)
                } else {
                    None
                };
                Snapshot::Thread(data, list)
            }
        })
    }
}

pub(super) struct Pending {
    target: Target,
    started: Instant,
    job: JoinHandle<Result<Snapshot>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.job.abort();
    }
}

impl ClientWindow {
    fn refresh_target(&self) -> Option<Target> {
        // A disconnected reader underneath a live view must not prevent
        // the pane from learning which threads are still online.
        if self.plug.live_regions() {
            return Some(Target::List);
        }
        match &self.screen {
            Screen::Home
            | Screen::New {
                picker: Some(_), ..
            } => Some(Target::List),
            Screen::New { .. } if self.plug.composer_counts() => Some(Target::List),
            Screen::Thread(reader) => Some(Target::Thread {
                key: reader.key.clone(),
                with_list: self.plug.needs_list(),
                revision: reader.data.revision,
            }),
            // A reviewed picker must never silently select a replacement peer.
            Screen::Pairs(_) if self.dashboard_review.is_some() => None,
            Screen::Pairs(picker) => Some(Target::Pairs(picker.source.clone())),
            _ => None,
        }
    }

    fn apply_snapshot(
        &mut self,
        config: &Config,
        started: Instant,
        snapshot: Snapshot,
    ) -> Result<()> {
        match (&mut self.screen, snapshot) {
            (Screen::Thread(reader), Snapshot::Thread(next, list)) => {
                reader.apply_snapshot(started, next, false);
                if let Some(list) = list {
                    self.apply_list(config, self.list_mode, list?)?;
                }
            }
            (Screen::Pairs(picker), Snapshot::Pairs(updated)) => picker.replace_choices(updated),
            (_, Snapshot::List(list)) => self.apply_list(config, self.list_mode, list)?,
            _ => unreachable!("checked refresh target"),
        }
        Ok(())
    }

    pub(super) async fn poll_refresh(&mut self, api: &Api<'_>, config: &Config, due: bool) {
        if self.pending.is_none() && !due {
            return;
        }
        if let Some(mut pending) = self.pending.take() {
            // Foreground actions can load newer data even in the same reader.
            let newer = matches!(&self.screen, Screen::Thread(r) if r.loaded_at > pending.started);
            if !newer && self.refresh_target().as_ref() == Some(&pending.target) {
                if !pending.job.is_finished() {
                    self.pending = Some(pending);
                    return;
                }
                let result = (&mut pending.job)
                    .await
                    .map_err(anyhow::Error::from)
                    .and_then(|result| self.apply_snapshot(config, pending.started, result?));
                self.connection_error = match result {
                    Ok(()) => String::new(),
                    Err(error) => {
                        self.clear_dashboard_data();
                        format!("Disconnected · {error}")
                    }
                };
            }
        }
        if due && let Some(target) = self.refresh_target() {
            self.pending = Some(Pending {
                started: Instant::now(),
                job: tokio::spawn(target.clone().fetch(api.background())),
                target,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lua_home_refreshes_its_workspace_without_a_native_list() {
        let config: Config = serde_json::from_value(json!({
            "thread":"local/main","listen":"127.0.0.1:1234","control_token":"fixture"
        }))
        .unwrap();
        let mut app = ClientWindow::new(&config, Default::default(), None, None, false);
        app.plug
            .set_registry(std::rc::Rc::new(crate::plugins::runtime::Registry {
                generation: 1,
                dashboard: Some(Ok(crate::plugins::config::Dashboard {
                    plugin: "board.lua".into(),
                    view: "home".into(),
                })),
                ..Default::default()
            }));
        assert!(app.list.is_none());
        for id in ["first", "second"] {
            let panels = serde_json::from_value(json!([
                {"host":"local","online":true,"threads":[{
                    "execution_host":"local","thread_id":id,"thread_name":"private",
                    "session_host":"local","session_id":"s","session_name":"S","status":"parked"
                }]}
            ]))
            .unwrap();
            app.apply_list(&config, app.list_mode, List::from_panels(panels, vec![]))
                .unwrap();
            assert!(
                app.list.is_none(),
                "a hidden native list received a snapshot"
            );
            assert!(app.focused_thread().is_none());
            assert!(app.sibling(&config).list.is_none());
        }
    }

    #[test]
    fn plugin_titles_match_only_the_current_name_on_the_publishing_host() {
        let row = |host: &str, id: &str, name: &str| {
            json!({
                "execution_host": host, "thread_id": id, "thread_name": name,
                "session_host": "local", "session_id": "s", "session_name": "S",
                "status": "parked"
            })
        };
        let panels = serde_json::from_value(json!([
            {"host": "local", "online": true, "threads": [
                row("local", "same", "Public"),
                row("local", "stale", "A private title")
            ], "public_thread_names": {
                "local/same": "Public", "local/stale": "Previous", "remote/same": "Private"
            }},
            {"host": "remote", "online": false, "threads": [
                row("remote", "same", "Private"),
                row("remote", "aaa", "ZZZ")
            ]}
        ]))
        .unwrap();
        let list = List::from_panels(panels, vec![]);
        assert_eq!(list.rows[0].thread_name, "A private title");
        let rows = list.plugin_summaries(&Projects::default(), None);
        assert_eq!(
            rows.iter()
                .map(|r| (r.address(), r.thread_name.as_str()))
                .collect::<Vec<_>>(),
            [
                ("local/same".into(), "Public"),
                ("local/stale".into(), "Thread stale"),
                ("remote/aaa".into(), "Thread aaa"),
                ("remote/same".into(), "Thread same"),
            ]
        );
        assert!(!rows[3].online);
    }
}
