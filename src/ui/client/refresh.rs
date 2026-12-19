//! Fetch periodic data off the terminal loop. Only the pane owns the editor,
//! selection and scroll state, including edits made while a fetch is pending.
use super::{
    Api, Config, Conversation, Dashboard, HostInfo, HostPanel, Panel, Projects, ReaderUpdate,
    Screen, Session, ThreadSummary, address, api, session_key, session_panel,
};
use crate::ui::pairs::Picker;
use anyhow::Result;
use std::{
    collections::{BTreeMap, HashSet},
    time::Instant,
};
use tokio::task::JoinHandle;
use uuid::Uuid;

pub(super) struct List {
    pub hosts: Vec<HostInfo>,
    pub records: BTreeMap<String, Session>,
    pub rows: Vec<ThreadSummary>,
    pub local: Vec<Session>,
}

impl List {
    pub async fn load(api: &Api<'_>) -> Result<Self> {
        let panels: Vec<HostPanel> =
            api::json(api.get("/hosts").query(&[("summary_only", true)])).await?;
        let local = api::json(api.get("/sessions")).await?;
        let mut hosts = Vec::new();
        let mut records = BTreeMap::new();
        let mut rows = Vec::new();
        for mut panel in panels {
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
        Ok(Self {
            hosts,
            records,
            rows,
            local,
        })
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

impl Dashboard {
    fn refresh_target(&self) -> Option<Target> {
        match &self.screen {
            Screen::List
            | Screen::New {
                picker: Some(_), ..
            } => Some(Target::List),
            Screen::Thread(reader) => Some(Target::Thread {
                key: reader.key.clone(),
                with_list: self.plug.needs_list(),
                revision: reader.data.revision,
            }),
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
                    Err(error) => format!("Disconnected · {error}"),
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
