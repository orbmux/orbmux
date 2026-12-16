//! Fetch periodic data off the terminal loop. Only the pane owns the editor,
//! selection and scroll state, including edits made while a fetch is pending.
use super::{Api, Config, Conversation, Dashboard, HostPanel, ReaderUpdate, Screen, Session, api};
use crate::ui::pairs::Picker;
use anyhow::Result;
use std::time::Instant;
use tokio::task::JoinHandle;
use uuid::Uuid;

pub(super) struct List {
    pub panels: Vec<HostPanel>,
    pub local: Vec<Session>,
}

impl List {
    pub async fn load(api: &Api<'_>) -> Result<Self> {
        Ok(Self {
            panels: api::json(api.get("/hosts").query(&[("summary_only", true)])).await?,
            local: api::json(api.get("/sessions")).await?,
        })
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
