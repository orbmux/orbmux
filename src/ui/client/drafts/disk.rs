//! Client-only checkpoints. The lock belongs to the directory, so replacing
//! the JSON inode never lets a second writer race a revision check.
use super::{Config, Record, State, Target};
use crate::store::write_snapshot;
use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashSet, VecDeque},
    fmt,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::PathBuf,
    time::{Duration, Instant},
};
use uuid::Uuid;

const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_RETIRED: usize = 4096;

#[derive(Debug)]
pub(super) struct Removed;

impl fmt::Display for Removed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Draft no longer available")
    }
}

impl std::error::Error for Removed {}

#[derive(Debug)]
pub(super) struct Stale;

impl fmt::Display for Stale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Draft changed · reopen :Drafts")
    }
}

impl std::error::Error for Stale {}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
enum Retirement {
    Discarded,
    Consumed,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    orb: String,
    entries: Vec<Record>,
    // Keep only the ID and outcome. Late edits to an acknowledged send
    // survive as conflicts. A discard must never restore the old text.
    retired: VecDeque<(Uuid, Retirement)>,
}

impl Snapshot {
    fn current(&mut self, r: &Record) -> Result<()> {
        if r.revision.is_some() {
            self.matching(r)?;
        } else {
            ensure!(
                !self
                    .entries
                    .iter()
                    .any(|entry| !entry.conflict && entry.target.same(&r.target))
                    && !self.retired.iter().any(|(id, _)| *id == r.id),
                Stale
            );
        }
        Ok(())
    }

    fn matching(&mut self, r: &Record) -> Result<&mut Record> {
        let saved = self
            .entries
            .iter_mut()
            .find(|saved| saved.id == r.id)
            .ok_or(Removed)?;
        ensure!(
            saved.revision == r.revision && saved.target == r.target && saved.text == r.text,
            Stale
        );
        Ok(saved)
    }

    fn save(&mut self, record: &Record) -> Result<Record> {
        let mut next = record.clone();
        let same_id = self.entries.iter_mut().find(|saved| saved.id == record.id);
        let retired = self.retired.iter().find(|(id, _)| *id == record.id);
        let previous = if let Some(saved) = same_id {
            if record.revision == saved.revision {
                ensure!(
                    saved.target.same(&record.target) && saved.conflict == record.conflict,
                    Stale
                );
                // A placement receipt is valid for one payload. Unchanged
                // retries keep the receipt, edits after a lost reply cannot.
                if saved.state == State::Uncertain
                    && (saved.text != next.text || saved.target != next.target)
                    && let Target::New { id, .. } = &mut next.target
                {
                    *id = Uuid::new_v4();
                }
                next.revision = Some(Uuid::new_v4());
                *saved = next.clone();
                return Ok(next);
            }
            Some(&*saved)
        } else if record.revision.is_some() || retired.is_some() {
            ensure!(
                record.revision.is_some() && matches!(retired, Some((_, Retirement::Consumed))),
                Removed
            );
            next.conflict = true;
            None
        } else {
            self.entries
                .iter()
                .find(|candidate| !candidate.conflict && record.target.same(&candidate.target))
        };
        if let Some(current) = previous {
            if current.target == record.target && current.text == record.text {
                ensure!(current.state == record.state, Stale);
                return Ok(current.clone());
            }
            next.conflict = true;
        }
        if next.conflict {
            next.id = Uuid::new_v4();
            if let Target::New { id, .. } = &mut next.target {
                *id = next.id;
            }
        }
        next.revision = Some(Uuid::new_v4());
        self.entries.push(next.clone());
        Ok(next)
    }
}

pub(super) struct Disk {
    root: PathBuf,
    file: PathBuf,
    orb: String,
}

// Atomic replacement changes the inode. Include the timestamp in case
// multiple saves between refreshes let the filesystem reuse an inode.
pub(super) type Stamp = (u64, i64, i64);

impl Disk {
    pub(super) fn new(config: &Config) -> Self {
        let root = config.directory.join("private-drafts");
        // Validated host and thread identifiers cannot contain '+'.
        let file = root.join(format!("{}.json", config.thread.replace('/', "+")));
        Self {
            root,
            file,
            orb: config.thread.clone(),
        }
    }

    fn lock(&self) -> Result<File> {
        let parent = self.root.parent().unwrap();
        ensure!(parent.is_absolute(), "Missing orb state directory");
        match fs::DirBuilder::new().mode(0o700).create(&self.root) {
            Ok(()) => File::open(parent)?.sync_all()?,
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err.into()),
        }
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&self.root)?;
        let metadata = directory.metadata()?;
        ensure!(
            private(&metadata, 0o700),
            "Private drafts need a user-owned directory with permissions 0700"
        );
        // A paused client must not indefinitely block the terminal.
        let started = Instant::now();
        loop {
            match directory.try_lock() {
                Ok(()) => return Ok(directory),
                Err(fs::TryLockError::WouldBlock)
                    if started.elapsed() < Duration::from_millis(100) =>
                {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn read(&self) -> Result<Snapshot> {
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&self.file)
        {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Snapshot {
                    orb: self.orb.clone(),
                    entries: Vec::new(),
                    retired: VecDeque::new(),
                });
            }
            Err(error) => return Err(error.into()),
        };
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.nlink() == 1 && private(&metadata, 0o600),
            "Private drafts need a user-owned regular file with permissions 0600"
        );
        ensure!(
            metadata.len() <= MAX_BYTES as u64,
            "Private draft file too large"
        );
        // Serde errors can include the value it could not parse.
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        file.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= MAX_BYTES, "Private draft file too large");
        let data: Snapshot =
            serde_json::from_slice(&bytes).map_err(|_| anyhow!("Invalid private draft file"))?;
        let mut ids = HashSet::new();
        ensure!(
            data.orb == self.orb
                && data.retired.len() <= MAX_RETIRED
                && data.retired.iter().all(|(id, _)| ids.insert(*id))
                && data.entries.iter().all(|r| r.revision.is_some()
                    && ids.insert(r.id)
                    && r.text.is_char_boundary(r.caret)),
            "Invalid private draft file"
        );
        Ok(data)
    }

    pub(super) fn load(&self) -> Result<Vec<Record>> {
        if !self.root.try_exists()? {
            return Ok(Vec::new());
        }
        let _lock = self.lock()?;
        Ok(self.read()?.entries)
    }

    pub(super) fn discarded(&self, seen: &mut Option<Stamp>) -> Result<HashSet<Uuid>> {
        let metadata = fs::symlink_metadata(&self.file)?;
        let stamp = (metadata.ino(), metadata.mtime(), metadata.mtime_nsec());
        if *seen == Some(stamp) {
            return Ok(HashSet::new());
        }
        let _lock = self.lock()?;
        let retired = self.read()?.retired;
        *seen = Some(stamp);
        Ok(retired
            .into_iter()
            .filter_map(|(id, reason)| matches!(reason, Retirement::Discarded).then_some(id))
            .collect())
    }

    fn update<T>(&self, change: impl FnOnce(&mut Snapshot) -> Result<T>) -> Result<T> {
        let directory = self.lock()?;
        let mut data = self.read()?;
        let output = change(&mut data)?;
        // Never install a checkpoint another client would refuse to open.
        let size = serde_json::to_vec(&data)
            .map_err(|_| anyhow!("Cannot encode private drafts"))?
            .len();
        ensure!(size < MAX_BYTES, "Private draft file too large");
        write_snapshot(&self.file, &directory, &data)?;
        Ok(output)
    }

    pub(super) fn save(&self, record: &Record) -> Result<Record> {
        ensure!(
            record.text.is_char_boundary(record.caret),
            "Invalid draft caret"
        );
        self.update(|data| data.save(record))
    }

    pub(super) fn check(&self, record: &Record) -> Result<()> {
        let _lock = self.lock()?;
        self.read()?.current(record)
    }

    // Unlike a human edit, a plugin operation must never fork a stale copy.
    pub(super) fn commit(&self, original: &Record, next: &Record) -> Result<Record> {
        self.update(|data| {
            data.current(original)?;
            data.save(next)
        })
    }

    pub(super) fn move_caret(&self, record: &Record) -> Result<()> {
        ensure!(
            record.text.is_char_boundary(record.caret),
            "Invalid draft caret"
        );
        self.update(|data| {
            data.matching(record)?.caret = record.caret;
            Ok(())
        })
    }

    pub(super) fn transition(&self, record: &Record, state: State) -> Result<Record> {
        self.update(|data| {
            let saved = data.matching(record)?;
            saved.state = state;
            saved.revision = Some(Uuid::new_v4());
            Ok(saved.clone())
        })
    }

    pub(super) fn remove(&self, id: Uuid, revision: Uuid) -> Result<()> {
        self.retire(id, revision, Retirement::Discarded)
    }

    pub(super) fn consume(&self, id: Uuid, revision: Uuid) -> Result<()> {
        self.retire(id, revision, Retirement::Consumed)
    }

    fn retire(&self, id: Uuid, revision: Uuid, reason: Retirement) -> Result<()> {
        self.update(|data| {
            let index = data
                .entries
                .iter()
                .position(|saved| saved.id == id)
                .ok_or(Removed)?;
            ensure!(data.entries[index].revision == Some(revision), Stale);
            data.entries.remove(index);
            if data.retired.len() == MAX_RETIRED {
                data.retired.pop_front();
            }
            data.retired.push_back((id, reason));
            Ok(())
        })
    }
}

fn private(metadata: &fs::Metadata, mode: u32) -> bool {
    // SAFETY: geteuid takes no arguments and returns the effective user ID.
    let uid = unsafe { libc::geteuid() };
    metadata.uid() == uid && metadata.mode() & 0o777 == mode
}

#[cfg(test)]
mod tests;
