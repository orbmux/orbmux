mod journal;

use crate::{
    a2a::tasks::Task,
    catalog::Catalog,
    config::Config,
    events::Events,
    model::{ProviderEvent, State, TeammateReport},
};
use anyhow::{Context, Result, ensure};
use journal::{Change, Journal};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{BufWriter, ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

pub struct Store {
    pub data: Catalog,
    pub(crate) events: Arc<Events>,
    path: PathBuf,
    directory: File,
    journal: Journal,
    lock: File,
    reader_revisions: HashMap<String, Uuid>,
    task_updates: tokio::sync::broadcast::Sender<Task>,
}

impl Store {
    pub fn open(config: &Config) -> Result<Self> {
        let directory = File::open(&config.directory)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(config.directory.join("orb.lock"))?;
        lock.try_lock()
            .context("another orb may already own this state directory")?;
        let path = config.directory.join("state.json");
        let journal = Journal::new(&path);
        let (data, changed) = match fs::read(&path) {
            Ok(bytes) => Catalog::load_with(&bytes, config, |data| journal.replay(data))
                .context("reading saved threads")?,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                ensure!(
                    !path.with_extension("wal").try_exists()?,
                    "state.wal exists without state.json, restore the matching snapshot"
                );
                (Catalog::new(config)?, true)
            }
            Err(e) => return Err(e.into()),
        };
        let mut store = Self {
            events: Arc::new(Events::new(config.host(), &data)),
            data,
            path,
            directory,
            journal,
            lock,
            reader_revisions: HashMap::new(),
            task_updates: tokio::sync::broadcast::channel(128).0,
        };
        if changed {
            store
                .journal
                .checkpoint(&store.path, &store.directory, &mut store.data)?;
        } else {
            // A previous process could have died between rename and directory fsync.
            // Make the visible snapshot durable before returning any saved receipt.
            store.directory.sync_all()?;
        }
        Ok(store)
    }

    // Scoped to one thread and one daemon lifetime. Only readers that have
    // requested a snapshot need a token, and a restart always forces a reload.
    pub fn reader_revision(&mut self, key: &str) -> Result<Uuid> {
        let thread = self.data.thread(key)?;
        Ok(*self
            .reader_revisions
            .entry(thread.thread.clone())
            .or_insert_with(Uuid::new_v4))
    }

    // Commit each change before acknowledging it or exposing it to another task.
    pub fn edit<T>(&mut self, change: impl FnOnce(&mut Catalog) -> Result<T>) -> Result<T> {
        let mut next = self.data.clone();
        let result = change(&mut next)?;
        self.journal
            .checkpoint(&self.path, &self.directory, &mut next)?;
        self.data = next;
        self.reader_revisions.clear();
        self.events.catalog(&self.data);
        Ok(result)
    }

    pub fn edit_thread<T>(
        &mut self,
        key: &str,
        change: impl FnOnce(&mut State) -> Result<T>,
    ) -> Result<T> {
        let before = self.watched_task(key);
        let mut next = self.data.thread(key)?.clone();
        let result = change(&mut next)?;
        next.journal_teammate_activity();
        // A control checkpoint still covers all threads, but its undo point
        // only needs the thread being changed.
        let previous = std::mem::replace(self.data.thread_mut(key)?, next);
        if let Err(error) = self
            .journal
            .checkpoint(&self.path, &self.directory, &mut self.data)
        {
            *self.data.thread_mut(key)? = previous;
            return Err(error);
        }
        self.events.thread(&self.data, key);
        self.thread_changed(key, before);
        Ok(result)
    }

    /// Binding changes do not modify any thread, reader or event cursor.
    pub(crate) fn save_binding(&mut self, project: String, pin: Option<String>) -> Result<()> {
        let previous = self.data.bindings.clone();
        self.data.bindings.update(project, pin);
        if let Err(error) = self.data.bindings.validate().and_then(|_| {
            self.journal
                .checkpoint(&self.path, &self.directory, &mut self.data)
        }) {
            self.data.bindings = previous;
            return Err(error);
        }
        Ok(())
    }

    /// Checkpoint queue metadata independently of thread events and readers.
    pub(crate) fn save_queue_entry(
        &mut self,
        id: Uuid,
        entry: crate::offline::Entry,
    ) -> Result<()> {
        self.save_queue_entries(vec![(id, entry)])
    }

    /// Expiring a batch of prompts requires only one catalog checkpoint.
    pub(crate) fn save_queue_entries(
        &mut self,
        updates: Vec<(Uuid, crate::offline::Entry)>,
    ) -> Result<()> {
        if updates.is_empty() {
            return Ok(());
        }
        for (id, entry) in &updates {
            entry.validate(*id)?;
        }
        let previous: Vec<_> = updates
            .into_iter()
            .map(|(id, entry)| (id, self.data.offline_queue.insert(id, entry)))
            .collect();
        if let Err(error) = self
            .journal
            .checkpoint(&self.path, &self.directory, &mut self.data)
        {
            for (id, old) in previous.into_iter().rev() {
                if let Some(entry) = old {
                    self.data.offline_queue.insert(id, entry);
                } else {
                    self.data.offline_queue.remove(&id);
                }
            }
            return Err(error);
        }
        Ok(())
    }

    /// Reserve an operation at a relay before attempting delivery. There is
    /// no local thread mutation or reader invalidation for a remote request.
    pub(crate) fn bind_prompt(&mut self, id: Uuid, fingerprint: [u8; 32]) -> Result<()> {
        self.with_prompt_binding(id, fingerprint, |store| {
            store
                .journal
                .checkpoint(&store.path, &store.directory, &mut store.data)
        })
    }

    /// At execution, the receipt and thread mutation share a single checkpoint.
    pub(crate) fn edit_prompt<T>(
        &mut self,
        key: &str,
        id: Uuid,
        fingerprint: [u8; 32],
        change: impl FnOnce(&mut State) -> Result<T>,
    ) -> Result<T> {
        self.with_prompt_binding(id, fingerprint, |store| store.edit_thread(key, change))
    }

    fn with_prompt_binding<T>(
        &mut self,
        id: Uuid,
        fingerprint: [u8; 32],
        commit: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        ensure!(!id.is_nil(), "missing prompt operation ID");
        ensure!(
            !self.data.prompt_operations.contains_key(&id),
            "prompt ID already bound"
        );
        self.data.prompt_operations.insert(id, fingerprint);
        let result = commit(self);
        if result.is_err() {
            self.data.prompt_operations.remove(&id);
        }
        result
    }

    // The core only changes the last turn, readings and appended history for
    // these three events. Keep an undo point while the thread lock is held.
    pub fn progress(
        &mut self,
        key: &str,
        turn: &str,
        event: ProviderEvent,
        detail: Option<&str>,
    ) -> Result<()> {
        let readings = matches!(event, ProviderEvent::Readings(_));
        ensure!(
            readings
                || matches!(
                    event,
                    ProviderEvent::TextDelta { .. } | ProviderEvent::Activity { .. }
                ),
            "expected stream progress"
        );
        self.journal
            .prepare(&self.path, &self.directory, &mut self.data)?;
        let before = self.watched_task(key);
        let state = self.data.thread_mut(key)?;
        let last = state
            .turns
            .last()
            .filter(|t| t.id == turn)
            .context("unexpected turn for stream progress")?
            .clone();
        let previous = state.readings.clone();
        let start = state.history.len();
        let saved = state.apply(turn, event).and_then(|_| {
            if let Some(command) = detail {
                state.event("command_detail", command);
            }
            if readings {
                if state.readings == previous {
                    return Ok(());
                }
                self.journal.append(&Change::Readings {
                    thread: key.into(),
                    readings: state.readings.clone(),
                })
            } else {
                let current = state.turns.last().expect("current turn");
                self.journal.append(&Change::Progress {
                    thread: key.into(),
                    turn: turn.into(),
                    activity_at: current.activity_at,
                    revision: current.activity_revision,
                    events: state.history[start..].to_vec(),
                })
            }
        });
        if let Err(error) = saved {
            *state.turns.last_mut().expect("current turn") = last;
            state.readings = previous;
            state.history.truncate(start);
            return Err(error);
        }
        state.journal_teammate_activity();
        self.thread_changed(key, before);
        Ok(())
    }

    pub fn record_teammates(
        &mut self,
        recipients: &[String],
        report: &TeammateReport,
    ) -> Result<()> {
        for key in recipients {
            self.data.thread(key)?;
        }
        self.journal
            .prepare(&self.path, &self.directory, &mut self.data)?;
        self.journal.append(&Change::Teammates {
            recipients: recipients.to_vec(),
            report: report.clone(),
        })?;
        for key in recipients {
            self.data
                .thread_mut(key)?
                .teammate_status
                .insert(report.sender.clone(), report.clone());
        }
        Ok(())
    }

    fn thread_changed(&mut self, key: &str, before: Option<Task>) {
        self.reader_revisions.remove(key);
        if let Some(task) = self.watched_task(key)
            && before.as_ref() != Some(&task)
        {
            let _ = self.task_updates.send(task);
        }
    }

    fn watched_task(&self, key: &str) -> Option<Task> {
        if self.task_updates.receiver_count() == 0 {
            return None;
        }
        let thread = self.data.threads.get(key)?;
        Some(Task::from_turn(thread, thread.turns.last()?))
    }

    pub fn subscribe_tasks(&self) -> tokio::sync::broadcast::Receiver<Task> {
        self.task_updates.subscribe()
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // A concurrent fork can retain the open file description until exec.
        // Release the lock as soon as the owning store closes.
        let _ = self.lock.unlock();
    }
}

pub(crate) fn write_snapshot(
    path: &Path,
    directory: &File,
    next: &impl serde::Serialize,
) -> Result<()> {
    let temp = path.with_extension("json.tmp");
    // The directory lock makes a leftover scratch entry ours to discard. A fresh
    // inode keeps old contents and permissions out of the new snapshot.
    match fs::remove_file(&temp) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&temp)?;
    let mut writer = BufWriter::new(&file);
    serde_json::to_writer(&mut writer, next)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    file.sync_all()?;
    fs::rename(&temp, path)?;
    directory.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Control, Message, ProviderEvent};
    use std::os::{fd::OwnedFd, unix::fs::PermissionsExt};

    fn fixture() -> Result<Config> {
        let root = std::env::temp_dir().join(format!("orbmux-store-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&root)?;
        let mut config: Config = serde_json::from_value(serde_json::json!({
            "thread": "dev/default", "listen": "127.0.0.1:8080", "control_token": "unused",
            "workspace": &root
        }))?;
        config.directory = root;
        Ok(config)
    }

    fn streaming_store(config: &Config) -> Result<Store> {
        let mut store = Store::open(config)?;
        store.edit_thread(&config.thread, |s| {
            s.apply(
                "running",
                ProviderEvent::Started {
                    provider: None,
                    provider_thread_id: None,
                },
            )
        })?;
        store.progress(
            &config.thread,
            "running",
            ProviderEvent::TextDelta {
                text: "saved".into(),
            },
            None,
        )?;
        Ok(store)
    }

    #[test]
    fn upgrade_replays_journals_and_keeps_receipts_and_queue_entries() -> Result<()> {
        for version in [10, 11, 12] {
            let config = fixture()?;
            drop(streaming_store(&config)?);
            let path = config.directory.join("state.json");
            let mut old: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
            old["version"] = serde_json::json!(version);
            old.as_object_mut().unwrap().remove("bindings");
            let prompt = Uuid::new_v4();
            if version >= 11 {
                old["prompt_operations"][prompt.to_string()] = serde_json::to_value([1u8; 32])?;
            }
            let queued = Uuid::new_v4();
            if version == 12 {
                old["offline_queue"][queued.to_string()] =
                    serde_json::to_value(crate::offline::tests::example())?;
            }
            fs::write(&path, serde_json::to_vec(&old)?)?;
            let store = Store::open(&config)?;
            assert_eq!(store.data.thread(&config.thread)?.turns[0].reply, "saved");
            if version >= 11 {
                assert_eq!(store.data.prompt_operations[&prompt], [1; 32]);
            }
            if version == 12 {
                assert!(store.data.offline_queue.contains_key(&queued));
            }
            store.data.bindings.validate()?;
            let upgraded: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
            drop(store);
            fs::remove_dir_all(config.directory)?;
            assert_eq!(upgraded["version"], 13);
        }
        Ok(())
    }

    #[test]
    fn binding_checkpoint_is_atomic_and_ambiguous_mappings_fail_closed() -> Result<()> {
        let config = fixture()?;
        let mut store = Store::open(&config)?;
        let project = "a".repeat(64);
        let pin = store
            .data
            .bindings
            .pin(&config, &config.thread, &config.thread, None);
        let before = store.reader_revision(&config.thread)?;
        let wake = store.events.watch();
        store.save_binding(project.clone(), Some(pin.clone()))?;
        assert_eq!(store.reader_revision(&config.thread)?, before);
        assert!(!wake.has_changed()?);
        let scratch = config.directory.join("state.json.tmp");
        fs::create_dir(&scratch)?;
        assert!(store.save_binding(project.clone(), None).is_err());
        assert_eq!(store.data.bindings.get(&project), Some(pin.as_str()));
        fs::remove_dir(&scratch)?;
        let path = store.path.clone();
        drop(store);
        let store = Store::open(&config)?;
        assert_eq!(store.data.bindings.get(&project), Some(pin.as_str()));
        drop(store);
        let mut catalog: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        let entries = catalog["bindings"]["projects"].as_array_mut().unwrap();
        entries.push(entries[0].clone());
        fs::write(&path, serde_json::to_vec(&catalog)?)?;
        assert!(Store::open(&config).is_err());
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn queue_updates_roll_back_without_changing_readers_and_recover_after_restart() -> Result<()> {
        use crate::offline::{State as QueueState, tests::example};
        let config = fixture()?;
        let mut store = Store::open(&config)?;
        let before = store.reader_revision(&config.thread)?;
        let wake = store.events.watch();
        let id = Uuid::new_v4();
        let scratch = config.directory.join("state.json.tmp");
        let mut entry = example();
        fs::create_dir(&scratch)?;
        assert!(store.save_queue_entry(id, entry.clone()).is_err());
        assert!(store.data.offline_queue.is_empty());
        fs::remove_dir(&scratch)?;
        store.save_queue_entry(id, entry.clone())?;
        let snapshot = fs::read(&store.path)?;
        entry.state = QueueState::Sending;
        fs::create_dir(&scratch)?;
        assert!(store.save_queue_entry(id, entry.clone()).is_err());
        assert_eq!(store.data.offline_queue[&id].state, QueueState::Pending);
        assert_eq!(fs::read(&store.path)?, snapshot);
        fs::remove_dir(&scratch)?;
        store.save_queue_entry(id, entry.clone())?;
        let held_id = Uuid::new_v4();
        store.save_queue_entry(held_id, example())?;
        assert_eq!(store.reader_revision(&config.thread)?, before);
        assert!(!wake.has_changed()?);
        drop(store);

        let store = Store::open(&config)?;
        let durable: Catalog = serde_json::from_slice(&fs::read(&store.path)?)?;
        for catalog in [&store.data, &durable] {
            let uncertain = &catalog.offline_queue[&id];
            assert_eq!(uncertain.state, QueueState::Uncertain);
            assert_eq!(uncertain.text, entry.text);
            assert_eq!(uncertain.destination_id, entry.destination_id);
            assert_eq!(catalog.offline_queue[&held_id].state, QueueState::Held);
        }
        drop(store);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn prompt_receipts_and_thread_changes_commit_or_roll_back_together() -> Result<()> {
        let config = fixture()?;
        let mut store = Store::open(&config)?;
        let key = &config.thread;
        let id = Uuid::new_v4();
        let submit = |s: &mut State| {
            s.control(Control::FollowUp {
                text: "once".into(),
            })
        };
        let initial = store.reader_revision(key)?;
        let before = fs::read(&store.path)?;
        let wake = store.events.watch();
        assert!(
            store
                .edit_prompt::<()>(key, id, [1; 32], |s| {
                    s.draft = Some("uncommitted".into());
                    anyhow::bail!("reject edit")
                })
                .is_err()
        );
        assert!(store.data.thread(key)?.draft.is_none());
        assert!(!store.data.prompt_operations.contains_key(&id));

        let scratch = config.directory.join("state.json.tmp");
        fs::create_dir(&scratch)?;
        assert!(store.edit_prompt(key, id, [1; 32], submit).is_err());
        assert!(!store.data.prompt_operations.contains_key(&id));
        assert!(store.data.thread(key)?.inbox.is_empty());
        assert_eq!(store.reader_revision(key)?, initial);
        assert_eq!(fs::read(&store.path)?, before);
        assert!(!wake.has_changed()?);
        fs::remove_dir(&scratch)?;

        store.edit_prompt(key, id, [1; 32], submit)?;
        assert_ne!(store.reader_revision(key)?, initial);
        drop(store);
        let mut store = Store::open(&config)?;
        assert_eq!(store.data.prompt_operations[&id], [1; 32]);
        assert_eq!(store.data.thread(key)?.inbox.len(), 1);
        assert_eq!(store.data.thread(key)?.inbox[0].text, "once");
        assert!(
            store
                .edit_prompt::<()>(key, id, [2; 32], |_| panic!("duplicate edit"))
                .is_err()
        );
        assert_eq!(store.data.prompt_operations[&id], [1; 32]);
        drop(store);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn prompt_receipt_recovers_with_the_draft_after_a_failed_directory_sync() -> Result<()> {
        let config = fixture()?;
        let mut store = Store::open(&config)?;
        let key = &config.thread;
        let id = Uuid::new_v4();
        // The atomic rename succeeded, but the caller never saw a receipt.
        let (pipe, _writer) = std::io::pipe()?;
        store.directory = OwnedFd::from(pipe).into();
        let save = |state: &mut State| {
            state.draft = Some("private".into());
            Ok(())
        };
        assert!(store.edit_prompt(key, id, [2; 32], save).is_err());
        assert!(store.data.thread(key)?.draft.is_none());
        assert!(!store.data.prompt_operations.contains_key(&id));
        drop(store);

        let store = Store::open(&config)?;
        assert_eq!(store.data.thread(key)?.draft.as_deref(), Some("private"));
        assert_eq!(store.data.prompt_operations[&id], [2; 32]);
        drop(store);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn prompt_bindings_survive_restart_without_editing_local_threads() -> Result<()> {
        let config = fixture()?;
        let mut store = Store::open(&config)?;
        let initial = store.reader_revision(&config.thread)?;
        let wake = store.events.watch();
        let id = Uuid::new_v4();
        let scratch = config.directory.join("state.json.tmp");
        fs::create_dir(&scratch)?;
        assert!(store.bind_prompt(id, [3; 32]).is_err());
        assert!(store.data.prompt_operations.is_empty());
        fs::remove_dir(&scratch)?;
        assert!(store.bind_prompt(Uuid::nil(), [3; 32]).is_err());
        store.bind_prompt(id, [3; 32])?;
        assert_eq!(store.reader_revision(&config.thread)?, initial);
        assert!(!wake.has_changed()?);
        drop(store);
        let mut store = Store::open(&config)?;
        assert!(store.bind_prompt(id, [4; 32]).is_err());
        assert_eq!(store.data.prompt_operations[&id], [3; 32]);
        drop(store);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn reader_revisions_follow_committed_stream_and_catalog_changes() -> Result<()> {
        let config = fixture()?;
        let mut store = streaming_store(&config)?;
        let key = &config.thread;
        let initial = store.reader_revision(key)?;
        let delta = || ProviderEvent::TextDelta {
            text: "more".into(),
        };
        assert!(store.progress(key, "wrong", delta(), None).is_err());
        assert_eq!(store.reader_revision(key)?, initial);
        store.progress(key, "running", delta(), None)?;
        let streamed = store.reader_revision(key)?;
        assert_ne!(streamed, initial);
        store.edit(|catalog| {
            catalog.thread_mut(key)?.context.thread_name = "New name".into();
            Ok(())
        })?;
        assert_ne!(store.reader_revision(key)?, streamed);
        drop(store);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn recovery_ignores_only_a_torn_tail_and_never_reapplies_a_retired_log() -> Result<()> {
        let config = fixture()?;
        let path = config.directory.join("state.wal");
        drop(streaming_store(&config)?);
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
        let original = fs::read(&path)?;
        OpenOptions::new()
            .append(true)
            .open(&path)?
            .write_all(b"partial-record")?;
        let store = Store::open(&config)?;
        assert_eq!(store.data.thread(&config.thread)?.turns[0].reply, "saved");
        drop(store);
        // Simulate a crash after a durable snapshot but before journal unlink.
        fs::write(&path, original)?;
        let store = Store::open(&config)?;
        assert_eq!(store.data.thread(&config.thread)?.turns[0].reply, "saved");
        assert_eq!(
            store
                .data
                .thread(&config.thread)?
                .history
                .iter()
                .filter(|e| e.kind == "agent_delta")
                .count(),
            1
        );
        drop(store);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn a_corrupt_complete_record_preserves_both_files_for_recovery() -> Result<()> {
        let config = fixture()?;
        let path = config.directory.join("state.wal");
        let snapshot = config.directory.join("state.json");
        drop(streaming_store(&config)?);
        let checkpoint = fs::read(&snapshot)?;
        let corrupted = fs::read_to_string(&path)?.replace("saved", "wrong");
        fs::write(&path, &corrupted)?;
        assert!(Store::open(&config).is_err());
        assert_eq!(fs::read(&snapshot)?, checkpoint);
        assert_eq!(fs::read_to_string(&path)?, corrupted);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn missing_snapshot_does_not_destroy_a_surviving_journal() -> Result<()> {
        let config = fixture()?;
        let path = config.directory.join("state.wal");
        drop(streaming_store(&config)?);
        let journal = fs::read(&path)?;
        fs::remove_file(config.directory.join("state.json"))?;
        assert!(Store::open(&config).is_err());
        assert_eq!(fs::read(&path)?, journal);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn replay_pages_committed_activity_and_fences_a_previous_feature_after_restart() -> Result<()> {
        let config = fixture()?;
        let mut store = Store::open(&config)?;
        let key = &config.thread;
        let context = &store.data.thread(key)?.context;
        let original = format!("{}/{}", context.session_host, context.session_id);
        let started = || ProviderEvent::Started {
            provider: None,
            provider_thread_id: None,
        };
        store.edit_thread(key, |s| s.apply("first", started()))?;
        for index in 1..=19 {
            store.edit_thread(key, |s| {
                s.apply(
                    "first",
                    ProviderEvent::Activity {
                        text: format!("Activity {index}"),
                    },
                )
            })?;
        }
        store.edit_thread(key, |s| s.apply("first", ProviderEvent::Completed))?;
        store.edit(|catalog| {
            let new = catalog.create_session(crate::catalog::SessionName {
                session: "dev/new-feature".into(),
                name: "New feature".into(),
            })?;
            let thread = catalog.thread_mut(key)?;
            thread.context.session_id = new.session_id;
            thread.context.session_name = new.session_name;
            Ok(())
        })?;
        store.edit_thread(key, |s| s.apply("second", started()))?;
        // The provider dies without a final event. Recovery must journal the
        // terminal state in the same snapshot as the interrupted turn itself.
        drop(store);
        let store = Store::open(&config)?;
        let state = store.data.thread(key)?;
        let end = (u64::MAX, u64::MAX);
        let first = state.teammate_replay((0, 0), end, &original);
        assert_eq!(first.len(), 16);
        assert_eq!(first[0].activity, "Turn started");
        assert_eq!(first[15].activity, "Activity 15");
        let rest = state.teammate_replay((1, 15), end, &original);
        assert_eq!(rest.len(), 5);
        assert!(rest.last().unwrap().terminal());
        assert!(rest.iter().all(|r| r.task_id == "first"));
        let current = state.teammate_replay((0, 0), end, "dev/new-feature");
        assert_eq!(current.len(), 2);
        assert_eq!(current[0].task_id, "second");
        assert_eq!(current[1].state, "TASK_STATE_CANCELED");
        drop(store);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn a_clean_close_releases_the_store_while_a_forked_child_still_has_its_descriptor() -> Result<()>
    {
        let config = fixture()?;
        let store = Store::open(&config)?;
        // A fork shares the open file description until the child execs Git.
        let inherited = store.lock.try_clone()?;
        drop(store);
        let reopened = Store::open(&config)?;
        drop(inherited);
        drop(reopened);
        fs::remove_dir_all(&config.directory)?;
        Ok(())
    }

    #[test]
    fn commit_replaces_stale_scratch_with_a_private_snapshot() -> Result<()> {
        let config = fixture()?;
        let scratch = config.directory.join("state.json.tmp");
        let previous = config.directory.join("previous-scratch");
        fs::write(&previous, b"{\"version\":")?;
        fs::set_permissions(&previous, fs::Permissions::from_mode(0o644))?;
        fs::hard_link(&previous, &scratch)?;

        let store = Store::open(&config)?;
        assert_eq!(fs::read(&previous)?, b"{\"version\":");
        assert_eq!(
            fs::metadata(&store.path)?.permissions().mode() & 0o777,
            0o600
        );
        assert!(!scratch.exists());
        drop(store);
        let reopened = Store::open(&config)?;
        assert_eq!(reopened.data.thread(&config.thread)?.thread, config.thread);
        drop(reopened);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn a_claim_and_a_stop_are_returned_only_after_the_snapshot_commits() -> Result<()> {
        let config = fixture()?;
        let mut store = Store::open(&config)?;
        let key = &config.thread;
        store.edit_thread(key, |s| {
            s.control(Control::Say {
                text: "Run once".into(),
            })
        })?;
        let scratch = config.directory.join("state.json.tmp");
        fs::create_dir(&scratch)?;
        assert!(store.edit_thread(key, |s| Ok(s.begin())).is_err());
        let thread = store.data.thread(key)?;
        assert!(thread.active.is_none() && thread.turns.is_empty());
        assert_eq!(thread.inbox.front().unwrap().text, "Run once");
        fs::remove_dir(&scratch)?;
        let id = store.edit_thread(key, |s| Ok(s.begin().id))?;
        assert!(!store.data.thread(key)?.ready(u64::MAX));

        let stop = |s: &mut State| {
            s.control(Control::Stop {
                turn_id: id.clone(),
            })
        };
        fs::create_dir(&scratch)?;
        assert!(store.edit_thread(key, stop).is_err());
        assert_eq!(
            store.data.thread(key)?.summary().status.label(),
            "working..."
        );
        fs::remove_dir(&scratch)?;
        store.edit_thread(key, stop)?;
        // A crash after the stop commits but before provider cleanup preserves the stop.
        drop(store);
        let store = Store::open(&config)?;
        let thread = store.data.thread(key)?;
        assert!(thread.active.is_none() && !thread.ready(u64::MAX));
        assert_eq!(thread.needs_you.as_ref().unwrap().text, "Stopped by user.");
        assert_eq!(
            thread
                .history
                .iter()
                .filter(|e| e.kind == "interrupted")
                .count(),
            1
        );
        drop(store);
        fs::remove_dir_all(config.directory)?;
        Ok(())
    }

    #[test]
    fn reopening_a_terminal_claim_preserves_the_observed_outcome_and_closes_it_once() -> Result<()>
    {
        for (terminal, expected) in [
            (ProviderEvent::Completed, "Turn finished"),
            (
                ProviderEvent::Failed {
                    error: "lost provider".into(),
                },
                "Failed",
            ),
        ] {
            let config = fixture()?;
            let mut store = Store::open(&config)?;
            let key = &config.thread;
            store.edit_thread(key, |s| {
                s.control(Control::Say {
                    text: "Run once".into(),
                })?;
                let id = s.begin().id;
                s.apply(
                    &id,
                    ProviderEvent::TextDelta {
                        text: "Recorded reply".into(),
                    },
                )?;
                s.apply(&id, terminal)?;
                Ok(())
            })?;
            drop(store);
            let reopened = Store::open(&config)?;
            let thread = reopened.data.thread(key)?;
            assert_eq!(thread.summary().status.label(), expected);
            assert!(thread.active.is_none() && !thread.ready(u64::MAX));
            assert_eq!(thread.turns.len(), 1);
            assert_eq!(thread.turns[0].reply, "Recorded reply");
            assert!(thread.history.iter().all(|e| e.kind != "interrupted"));
            let snapshot = fs::read(&reopened.path)?;
            drop(reopened);
            let reopened = Store::open(&config)?;
            assert_eq!(fs::read(&reopened.path)?, snapshot);
            drop(reopened);
            fs::remove_dir_all(config.directory)?;
        }
        Ok(())
    }

    #[test]
    fn receipt_retries_once_even_if_directory_sync_failed_after_rename() -> Result<()> {
        for restart in [false, true] {
            let config = fixture()?;
            let mut store = Store::open(&config)?;
            let message = Message {
                id: uuid::Uuid::new_v4().to_string(),
                from: "build/peer".into(),
                to: config.thread.clone(),
                text: "Keep this input".into(),
                hops: 1,
                kind: None,
                pair_revision: None,
                test: None,
                goals: Default::default(),
            };
            let receive = |thread: &mut State| {
                thread.receive(message.clone(), None);
                Ok(())
            };
            // fsync on a pipe fails, after the snapshot itself has been replaced.
            let (pipe, _writer) = std::io::pipe()?;
            let original = std::mem::replace(&mut store.directory, OwnedFd::from(pipe).into());
            assert!(store.edit_thread(&config.thread, receive).is_err());
            assert!(
                !store
                    .data
                    .thread(&config.thread)?
                    .seen
                    .contains(&message.id)
            );
            let (visible, _) = Catalog::load(&fs::read(&store.path)?, &config)?;
            assert!(visible.thread(&config.thread)?.seen.contains(&message.id));

            if restart {
                drop(store);
                store = Store::open(&config)?;
            } else {
                store.directory = original;
            }
            store.edit_thread(&config.thread, receive)?;
            drop(store);
            let reopened = Store::open(&config)?;
            let thread = reopened.data.thread(&config.thread)?;
            assert_eq!(thread.seen.len(), 1);
            assert!(thread.seen.contains(&message.id));
            assert_eq!(thread.inbox.len(), 1);
            assert_eq!(thread.inbox[0].text, message.text);
            assert_eq!(
                thread
                    .history
                    .iter()
                    .filter(|e| e.kind == "peer_received")
                    .count(),
                1
            );
            drop(reopened);
            fs::remove_dir_all(config.directory)?;
        }
        Ok(())
    }
}
