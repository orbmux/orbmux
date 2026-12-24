//! One private snapshot per client configuration. The directory lock covers
//! a local transaction only. Network I/O never holds the snapshot lock.
use super::{Ledger, Result, Roots, backend};
use rustix::{
    fs::{Mode, OFlags, openat},
    io::Errno,
};
use serde::{Deserialize, Serialize};
use serde_json::value::{RawValue, to_raw_value};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

const FILE: &str = "queue.json";
const STAGING: &str = ".queue.tmp";
const MAX_BYTES: usize = 8 * 1024 * 1024;
const CORRUPT: &str = "Invalid offline storage · restore the private queue before continuing";
const FAILED: &str = "Cannot open the private plugin queue";
const BUSY: &str = "Plugin edit in flight · retry after synchronization";
const ADMISSION: usize = MAX_BYTES - 64 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    version: u8,
    payload: T,
    sha256: String,
}

pub(super) fn digest(path: &Path) -> String {
    format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()))
}

pub(super) struct Disk(PathBuf);

pub(super) struct Guard(File);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Disk {
    pub fn new(roots: &Roots) -> Self {
        Self(
            roots
                .state
                .join("plugin-offline")
                .join(digest(&roots.config)),
        )
    }

    // Only one process can send or discard a given grant's edits. A crash
    // releases this lock; the durable first-attempt timestamp then survives.
    pub fn delivery(&self, stamp: &str) -> Result<Option<Guard>> {
        let path = self.0.join(format!("sending-{}", digest(Path::new(stamp))));
        let dir = backend::directory(&path, true)?.ok_or(FAILED)?;
        match dir.source.try_lock() {
            Ok(()) => Ok(Some(Guard(dir.source))),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(_) => Err(BUSY),
        }
    }

    pub fn load(&self) -> Result<Ledger> {
        let Some(dir) = backend::directory(&self.0, false)? else {
            return Ok(Ledger::default());
        };
        Ok(read(&dir.source)?.unwrap_or_default())
    }

    pub fn edit<T>(&self, change: impl FnOnce(&mut Ledger) -> Result<T>) -> Result<T> {
        self.transaction(change, MAX_BYTES, || Ok(()))
    }

    pub fn admit<T>(&self, change: impl FnOnce(&mut Ledger) -> Result<T>) -> Result<T> {
        // Leave room for first-attempt timestamps, blocked flags and receipt
        // bookkeeping even if a new payload fills the admission quota.
        self.transaction(change, ADMISSION, || Ok(()))
    }

    pub fn resolve(
        &self,
        replace: bool,
        change: impl FnOnce(&mut Ledger) -> Result<()>,
        validate: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        self.transaction(
            change,
            if replace { ADMISSION } else { MAX_BYTES },
            validate,
        )
    }

    fn transaction<T>(
        &self,
        change: impl FnOnce(&mut Ledger) -> Result<T>,
        limit: usize,
        validate: impl FnOnce() -> Result<()>,
    ) -> Result<T> {
        let dir = backend::directory(&self.0, true)?.ok_or(FAILED)?;
        dir.source.lock().map_err(|_| FAILED)?;
        let lock = Guard(dir.source);
        let previous = read(&lock.0)?;
        let mut ledger = previous.clone().unwrap_or_default();
        ledger.expire();
        let result = change(&mut ledger)?;
        // Host review may complete an edit while the plugin remains
        // retired. Never keep a new readable snapshot under a denied grant.
        ledger.grants.retain(|_, saved| {
            if !saved.denied {
                return true;
            }
            saved.rows.retain(|_, row| row.pending() > 0);
            !saved.rows.is_empty()
        });
        if previous.as_ref() != Some(&ledger) {
            if previous.is_none() {
                for parent in &dir.parents {
                    parent.sync_all().map_err(|_| FAILED)?;
                }
            }
            let bytes = encode(&ledger)?;
            if bytes.len() > limit {
                return Err(super::QUOTA);
            }
            // Staging and fsync can outlive a view or its credentials.
            let mut permission = Ok(());
            let publication =
                backend::publish_private(&lock.0, STAGING, FILE, &bytes, File::sync_all, || {
                    permission = validate();
                    permission.is_ok()
                });
            permission?;
            publication?;
        }
        Ok(result)
    }
}

fn encode(ledger: &Ledger) -> Result<Vec<u8>> {
    let payload = to_raw_value(ledger).map_err(|_| FAILED)?;
    let bytes = serde_json::to_vec(&Envelope {
        version: 1,
        sha256: format!("{:x}", Sha256::digest(payload.get().as_bytes())),
        payload,
    })
    .map_err(|_| FAILED)?;
    if bytes.len() > MAX_BYTES {
        return Err(super::QUOTA);
    }
    Ok(bytes)
}

fn read(dir: &File) -> Result<Option<Ledger>> {
    let file = match openat(dir, FILE, backend::FLAGS | OFlags::RDONLY, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(Errno::NOENT) => return Ok(None),
        Err(_) => return Err(FAILED),
    };
    backend::private(&file, 0o600)?;
    let meta = file.metadata().map_err(|_| FAILED)?;
    if !meta.is_file() || meta.nlink() > 1 || meta.len() > MAX_BYTES as u64 {
        return Err(CORRUPT);
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FAILED)?;
    let doc: Envelope<&RawValue> = serde_json::from_slice(&bytes).map_err(|_| CORRUPT)?;
    if doc.version != 1
        || doc.sha256 != format!("{:x}", Sha256::digest(doc.payload.get().as_bytes()))
    {
        return Err(CORRUPT);
    }
    let ledger: Ledger = serde_json::from_str(doc.payload.get()).map_err(|_| CORRUPT)?;
    if !ledger.valid() {
        return Err(CORRUPT);
    }
    Ok(Some(ledger))
}
