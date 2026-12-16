//! High-frequency changes are committed as small, checksummed records. A
//! snapshot includes all earlier records and gives subsequent writes a new ID.
//! Replacing a snapshot and retiring its journal need not be atomic together.
use super::{Catalog, write_snapshot};
use crate::model::{Event, ProviderEvent, Readings, TeammateReport};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, ErrorKind, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use uuid::Uuid;

const CHECKPOINT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) enum Change {
    Progress {
        thread: String,
        turn: String,
        activity_at: u64,
        revision: u64,
        events: Vec<Event>,
    },
    Readings {
        thread: String,
        readings: Readings,
    },
    Teammates {
        recipients: Vec<String>,
        report: TeammateReport,
    },
}

impl Change {
    fn replay(self, data: &mut Catalog) -> Result<()> {
        match self {
            Self::Progress {
                thread,
                turn,
                activity_at,
                revision,
                events,
            } => {
                let state = data.thread_mut(&thread)?;
                ensure!(
                    state.turns.last().is_some_and(|t| t.id == turn),
                    "wrong journal turn"
                );
                let start = state.history.len();
                for event in &events {
                    let update = match event.kind.as_str() {
                        "agent_delta" => ProviderEvent::TextDelta {
                            text: event.text.clone(),
                        },
                        "activity" => ProviderEvent::Activity {
                            text: event.text.clone(),
                        },
                        "command_detail" => continue,
                        _ => anyhow::bail!("unexpected progress event"),
                    };
                    state.apply(&turn, update)?;
                }
                // apply uses the current time. Preserve the original events and
                // revision, including repeated text chunks in the same second.
                state.history.truncate(start);
                state.history.extend(events);
                let last = state.turns.last_mut().expect("checked journal turn");
                last.activity_at = activity_at;
                last.activity_revision = revision;
                state.journal_teammate_activity();
            }
            Self::Readings { thread, readings } => data.thread_mut(&thread)?.readings = readings,
            Self::Teammates { recipients, report } => {
                for key in recipients {
                    data.thread_mut(&key)?
                        .teammate_status
                        .insert(report.sender.clone(), report.clone());
                }
            }
        }
        Ok(())
    }
}

pub(super) struct Journal {
    path: PathBuf,
    file: Option<File>,
    bytes: u64,
    needs_checkpoint: bool,
}

impl Journal {
    pub fn new(snapshot: &Path) -> Self {
        Self {
            path: snapshot.with_extension("wal"),
            file: None,
            bytes: 0,
            needs_checkpoint: false,
        }
    }

    pub fn replay(&self, data: &mut Catalog) -> Result<bool> {
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&self.path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        let mut reader = BufReader::new(file);
        let mut line = Vec::new();
        reader.read_until(b'\n', &mut line)?;
        let Some(id) = line.strip_suffix(b"\n") else {
            return Ok(false);
        };
        if Uuid::try_parse_ascii(id)? != data.checkpoint {
            // The snapshot committed before the previous log was unlinked.
            return Ok(false);
        }
        let mut changed = false;
        loop {
            line.clear();
            reader.read_until(b'\n', &mut line)?;
            // Only an incomplete final append can be discarded. A corrupt
            // complete record must never silently erase acknowledged output.
            let Some(record) = line.strip_suffix(b"\n") else {
                break;
            };
            let (checksum, payload) = record
                .split_at_checked(64)
                .context("short journal record")?;
            ensure!(
                format!("{:x}", Sha256::digest(payload)).as_bytes() == checksum,
                "journal checksum mismatch"
            );
            serde_json::from_slice::<Change>(payload)?.replay(data)?;
            changed = true;
        }
        Ok(changed)
    }

    pub fn checkpoint(&mut self, path: &Path, directory: &File, data: &mut Catalog) -> Result<()> {
        // If directory sync fails after rename, first establish a known durable
        // base before accepting another append, even if the caller retries.
        self.needs_checkpoint = true;
        let previous = std::mem::replace(&mut data.checkpoint, Uuid::new_v4());
        if let Err(error) = write_snapshot(path, directory, data) {
            data.checkpoint = previous;
            return Err(error);
        }
        self.needs_checkpoint = false;
        self.bytes = 0;
        self.file = None;
        // A crash or failed unlink is harmless because of the generation check.
        let _ = fs::remove_file(&self.path);
        Ok(())
    }

    pub fn prepare(&mut self, path: &Path, directory: &File, data: &mut Catalog) -> Result<()> {
        if self.needs_checkpoint || self.bytes >= CHECKPOINT_BYTES {
            self.checkpoint(path, directory, data)?;
        }
        if self.file.is_none() {
            match fs::remove_file(&self.path) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&self.path)?;
            writeln!(file, "{}", data.checkpoint)?;
            file.sync_all()?;
            directory.sync_all()?;
            self.bytes = file.metadata()?.len();
            self.file = Some(file);
        }
        Ok(())
    }

    pub fn append(&mut self, change: &Change) -> Result<()> {
        let file = self.file.as_mut().expect("prepared journal");
        let mut record = vec![0; 64];
        serde_json::to_writer(&mut record, change)?;
        let digest = format!("{:x}", Sha256::digest(&record[64..]));
        record[..64].copy_from_slice(digest.as_bytes());
        record.push(b'\n');
        if let Err(error) = file.write_all(&record).and_then(|_| file.sync_data()) {
            self.needs_checkpoint = true;
            file.set_len(self.bytes)?;
            file.sync_data()?;
            return Err(error.into());
        }
        self.bytes += record.len() as u64;
        Ok(())
    }
}
