//! One profile and source per directory. The directory lock survives atomic
//! replacement of records.json and serializes the revision check with publication.
mod receipts;
use receipts::Ledger;
pub(crate) use receipts::{Attempt, Failure};

use rustix::{
    fs::{AtFlags, Mode, OFlags, mkdirat, openat, renameat, unlinkat},
    io::Errno,
};
use serde::{Deserialize, Serialize};
use serde_json::{
    Value,
    value::{RawValue, to_raw_value},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{File, TryLockError},
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const FILE: &str = "records.json";
const STAGING: &str = ".records.tmp";
const TOTAL: usize = 1024 * 1024;
// The v2 envelope reserves a separate MiB for the bounded receipt ledger.
const DOCUMENT_LIMIT: usize = 2 * TOTAL;
const MAX_KEYS: usize = 256;
const MAX_VALUE: usize = 16 * 1024;
// Lua 5.1 can represent every integer in this range exactly.
pub(crate) const MAX_REVISION: u64 = (1 << 53) - 1;
const EXPIRED: &str = "Storage permission expired";
const UNAVAILABLE: &str = "Storage unavailable · check data directory ownership and permissions";
const CORRUPT: &str = "Invalid plugin data · restore records.json from a backup";
const WRITE_ERROR: &str =
    "Storage write failed · check free space and permissions, then read again";
const UNCERTAIN: &str =
    "Storage changed but durability is uncertain · read the latest revision before retrying";
const QUOTA: &str = "Storage quota exceeded · reduce stored data below 1 MiB";
const BUSY: &str = "Storage busy · retry the operation";
pub(super) const FLAGS: OFlags = OFlags::NOFOLLOW
    .union(OFlags::CLOEXEC)
    .union(OFlags::NONBLOCK);

pub(crate) type Snapshot = BTreeMap<String, Record>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    pub revision: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    pub value: Option<Value>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Commit {
    Committed(Record),
    Conflict(Option<Record>),
}

#[derive(Clone)]
pub(crate) enum Backend {
    Disk(PathBuf),
    Memory(Arc<Mutex<Snapshot>>),
}

pub(crate) fn valid_key(key: &str) -> bool {
    (1..=128).contains(&key.len()) && !key.chars().any(char::is_control)
}

pub(super) fn bounded_value(value: &Value) -> Option<Vec<u8>> {
    fn plain(value: &Value, depth: usize, remaining: &mut usize) -> bool {
        if depth > 8 || *remaining == 0 {
            return false;
        }
        *remaining -= 1;
        match value {
            Value::Null => false,
            Value::Array(values) => values.iter().all(|v| plain(v, depth + 1, remaining)),
            Value::Object(values) => values.values().all(|v| plain(v, depth + 1, remaining)),
            _ => true,
        }
    }
    if !plain(value, 0, &mut 256) {
        return None;
    }
    // A reserved JSON object key can deserialize as a different type.
    // Both the offline queue and the authority must reject it before saving.
    serde_json::to_vec(value)
        .ok()
        .filter(|bytes| bytes.len() <= MAX_VALUE)
        .filter(|bytes| serde_json::from_slice::<Value>(bytes).as_ref().ok() == Some(value))
}

impl Backend {
    pub fn disk(directory: PathBuf) -> Self {
        Self::Disk(directory)
    }

    pub fn memory() -> Self {
        Self::Memory(Arc::default())
    }

    pub fn snapshot(&self) -> Result<Snapshot, &'static str> {
        match self {
            Self::Memory(current) => Ok(current.lock().map_err(|_| UNAVAILABLE)?.clone()),
            Self::Disk(path) => match directory(path, false)? {
                Some(dir) => read(&dir.source).map(|(data, _)| data),
                None => Ok(Snapshot::new()),
            },
        }
    }

    pub fn commit(
        &self,
        key: &str,
        value: Option<Value>,
        expected: u64,
    ) -> Result<Commit, &'static str> {
        self.commit_checked(key, value, expected, || true)
    }

    // A daemon grant may expire while this writer waits for the directory
    // lock or syncs its staged file. Recheck before making the change visible.
    pub(crate) fn commit_checked(
        &self,
        key: &str,
        value: Option<Value>,
        expected: u64,
        authorized: impl FnOnce() -> bool,
    ) -> Result<Commit, &'static str> {
        self.commit_with_sync(key, value, expected, File::sync_all, authorized)
    }

    fn commit_with_sync(
        &self,
        key: &str,
        value: Option<Value>,
        expected: u64,
        sync_dir: impl Fn(&File) -> io::Result<()>,
        authorized: impl FnOnce() -> bool,
    ) -> Result<Commit, &'static str> {
        self.commit_inner(key, value, expected, None, sync_dir, authorized)
            .map_err(|error| match error {
                Failure::Rejected(reason) | Failure::Unavailable(reason) => reason,
                Failure::Expired | Failure::Mismatch => unreachable!("no receipt requested"),
            })
    }

    pub(crate) fn apply_checked(
        &self,
        key: &str,
        value: Option<Value>,
        expected: u64,
        attempt: Attempt<'_>,
        authorized: impl FnOnce() -> bool,
    ) -> Result<Commit, Failure> {
        self.commit_inner(
            key,
            value,
            expected,
            Some(attempt),
            File::sync_all,
            authorized,
        )
    }

    fn commit_inner(
        &self,
        key: &str,
        value: Option<Value>,
        expected: u64,
        attempt: Option<Attempt<'_>>,
        sync_dir: impl Fn(&File) -> io::Result<()>,
        authorized: impl FnOnce() -> bool,
    ) -> Result<Commit, Failure> {
        use Failure::Rejected;
        if !valid_key(key) {
            return Err(Rejected("Use a key of 1–128 UTF-8 bytes without controls"));
        }
        if let Some(data) = &value {
            bounded_value(data).ok_or(Rejected(
                "Use plain data up to 16 KiB, 256 values and 8 levels",
            ))?;
        }
        let change = |records: &mut Snapshot, mut receipts: Ledger, disk: Option<&Directory>| {
            if let Some(attempt) = attempt {
                let dir = disk.ok_or(UNAVAILABLE)?;
                // Check the exact request before the current revision. A
                // subsequent edit may already have overwritten this one.
                if receipts.replay(&attempt, key, expected, value.as_ref(), crate::model::now())? {
                    // A previous rename may have succeeded but its sync failed.
                    sync_dir(&dir.source).map_err(|_| UNCERTAIN)?;
                    if !authorized() {
                        return Err(EXPIRED.into());
                    }
                    return Ok(Commit::Committed(Record {
                        revision: expected + 1,
                        value,
                    }));
                }
            }
            let current = records.get(key);
            let revision = current.map_or(0, |row| row.revision);
            if revision != expected {
                return Ok(Commit::Conflict(current.cloned()));
            }
            if current.is_none() && records.len() >= MAX_KEYS {
                return Err(Rejected(
                    "Storage quota exceeded · reuse an existing key (256 including deletions)",
                ));
            }
            if revision >= MAX_REVISION {
                return Err(Rejected("Revision limit reached · use another key"));
            }
            let record = Record {
                revision: revision + 1,
                value,
            };
            let mut next = records.clone();
            next.insert(key.to_owned(), record.clone());
            let bytes = encode(&next, disk.is_some(), &receipts)?;
            if let Some(dir) = disk {
                // Another creator may have stopped between mkdir and fsync.
                // Only an existing publication proves the path is durable.
                if records.is_empty() {
                    for parent in &dir.parents {
                        sync_dir(parent).map_err(|_| WRITE_ERROR)?;
                    }
                }
                publish_private(&dir.source, STAGING, FILE, &bytes, &sync_dir, authorized)?;
            } else if !authorized() {
                return Err(EXPIRED.into());
            }
            *records = next;
            Ok(Commit::Committed(record))
        };
        match self {
            Self::Memory(data) => {
                let mut records = data.lock().map_err(|_| UNAVAILABLE)?;
                change(&mut records, Ledger::default(), None)
            }
            Self::Disk(path) => {
                let dir = directory(path, true)?.ok_or(UNAVAILABLE)?;
                let started = Instant::now();
                loop {
                    match dir.source.try_lock() {
                        Ok(()) => break,
                        Err(TryLockError::WouldBlock)
                            if started.elapsed() < Duration::from_millis(50) =>
                        {
                            std::thread::sleep(Duration::from_millis(1))
                        }
                        Err(TryLockError::WouldBlock) => return Err(BUSY.into()),
                        Err(_) => return Err(UNAVAILABLE.into()),
                    }
                }
                let result = read(&dir.source)
                    .map_err(Failure::from)
                    .and_then(|(mut records, receipts)| change(&mut records, receipts, Some(&dir)));
                // A concurrent fork can temporarily inherit this open file
                // description. Release the lock before acknowledging a commit
                // instead of waiting for the last descriptor to close on exec.
                let _ = dir.source.unlock();
                result
            }
        }
    }
}

pub(super) fn private(file: &File, mode: u32) -> Result<(), &'static str> {
    let m = file.metadata().map_err(|_| UNAVAILABLE)?;
    // SAFETY: geteuid has no arguments or preconditions.
    let uid = unsafe { libc::geteuid() };
    if m.uid() != uid || m.mode() & 0o777 != mode {
        return Err(UNAVAILABLE);
    }
    Ok(())
}

pub(super) struct Directory {
    pub(super) source: File,
    pub(super) parents: Vec<File>,
}

// Resolve each component relative to an open directory. In particular a
// symlink substituted for plugin-data must not redirect a read or a write.
pub(super) fn directory(path: &Path, create: bool) -> Result<Option<Directory>, &'static str> {
    if !path.is_absolute() || path.file_name().is_none() {
        return Err(UNAVAILABLE);
    }
    let mut parent = File::open("/").map_err(|_| UNAVAILABLE)?;
    let mut parents = Vec::new();
    let flags = FLAGS | OFlags::RDONLY | OFlags::DIRECTORY;
    for component in path.components().skip(1) {
        let Component::Normal(name) = component else {
            return Err(UNAVAILABLE);
        };
        let child = match openat(&parent, name, flags, Mode::empty()) {
            Ok(fd) => fd,
            Err(Errno::NOENT) if !create => return Ok(None),
            Err(Errno::NOENT) => {
                match mkdirat(&parent, name, Mode::RWXU) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(_) => return Err(UNAVAILABLE),
                }
                openat(&parent, name, flags, Mode::empty()).map_err(|_| UNAVAILABLE)?
            }
            Err(_) => return Err(UNAVAILABLE),
        };
        if create {
            parents.push(parent);
        }
        parent = File::from(child);
    }
    private(&parent, 0o700)?;
    Ok(Some(Directory {
        source: parent,
        parents,
    }))
}

// Check the original payload bytes before decoding any records. Re-encoding
// a parsed floating point value to verify the checksum could change its text.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<T> {
    version: u8,
    records: T,
    sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WithReceipts<S, L> {
    values: S,
    receipts: L,
}

fn encode(snapshot: &Snapshot, durable: bool, receipts: &Ledger) -> Result<Vec<u8>, &'static str> {
    let bytes = if durable {
        let records = to_raw_value(snapshot).map_err(|_| WRITE_ERROR)?;
        serde_json::to_vec(&Document {
            version: 1,
            sha256: format!("{:x}", Sha256::digest(records.get().as_bytes())),
            records,
        })
    } else {
        // The playground enforces exactly the same size limit, including
        // the checksum field, without hashing data it will never reopen.
        serde_json::to_vec(&Document {
            version: 1,
            records: snapshot,
            sha256: "0".repeat(64),
        })
    }
    .map_err(|_| WRITE_ERROR)?;
    if bytes.len() > TOTAL {
        return Err(QUOTA);
    }
    if receipts.empty() {
        return Ok(bytes);
    }
    // Preserve the v1 value quota independently of the size of the ledger.
    let records = to_raw_value(&WithReceipts {
        values: snapshot,
        receipts,
    })
    .map_err(|_| WRITE_ERROR)?;
    let bytes = serde_json::to_vec(&Document {
        version: 2,
        sha256: format!("{:x}", Sha256::digest(records.get().as_bytes())),
        records,
    })
    .map_err(|_| WRITE_ERROR)?;
    if bytes.len() > DOCUMENT_LIMIT {
        return Err(QUOTA);
    }
    Ok(bytes)
}

fn read(dir: &File) -> Result<(Snapshot, Ledger), &'static str> {
    let file = match openat(dir, FILE, FLAGS | OFlags::RDONLY, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(Errno::NOENT) => return Ok((Snapshot::new(), Ledger::default())),
        Err(_) => return Err(UNAVAILABLE),
    };
    let metadata = file.metadata().map_err(|_| UNAVAILABLE)?;
    // A concurrent replacement can unlink our prior, still readable snapshot.
    if !metadata.is_file() || metadata.nlink() > 1 {
        return Err(UNAVAILABLE);
    }
    private(&file, 0o600)?;
    if metadata.len() > DOCUMENT_LIMIT as u64 {
        return Err(CORRUPT);
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take((DOCUMENT_LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| UNAVAILABLE)?;
    if bytes.len() > DOCUMENT_LIMIT {
        return Err(CORRUPT);
    }
    let data: Document<&RawValue> = serde_json::from_slice(&bytes).map_err(|_| CORRUPT)?;
    let payload = data.records.get();
    if data.sha256 != format!("{:x}", Sha256::digest(payload.as_bytes())) {
        return Err(CORRUPT);
    }
    let (records, receipts) = match data.version {
        1 if bytes.len() <= TOTAL => (
            serde_json::from_str::<Snapshot>(payload).map_err(|_| CORRUPT)?,
            Ledger::default(),
        ),
        2 => {
            let saved: WithReceipts<&RawValue, Ledger> =
                serde_json::from_str(payload).map_err(|_| CORRUPT)?;
            if saved.values.get().len() > TOTAL || !saved.receipts.valid() {
                return Err(CORRUPT);
            }
            (
                serde_json::from_str(saved.values.get()).map_err(|_| CORRUPT)?,
                saved.receipts,
            )
        }
        _ => return Err(CORRUPT),
    };
    if records.len() > MAX_KEYS
        || records.iter().any(|(key, row)| {
            !valid_key(key)
                || !(1..=MAX_REVISION).contains(&row.revision)
                || row
                    .value
                    .as_ref()
                    .is_some_and(|v| bounded_value(v).is_none())
        })
    {
        return Err(CORRUPT);
    }
    Ok((records, receipts))
}

pub(super) fn publish_private(
    dir: &File,
    staging: &str,
    file: &str,
    bytes: &[u8],
    sync_dir: impl FnOnce(&File) -> io::Result<()>,
    authorized: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    // Only the writer holding the directory lock can own the staging name.
    // A leftover file belongs to an interrupted commit. Never read or reuse it.
    match unlinkat(dir, staging, AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => {}
        Err(_) => return Err(WRITE_ERROR),
    }
    let fd = openat(
        dir,
        staging,
        FLAGS | OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL,
        Mode::RUSR | Mode::WUSR,
    )
    .map_err(|_| WRITE_ERROR)?;
    let mut stage = File::from(fd);
    private(&stage, 0o600)?;
    stage
        .write_all(bytes)
        .and_then(|_| stage.sync_all())
        .map_err(|_| WRITE_ERROR)?;
    if !authorized() {
        let _ = unlinkat(dir, staging, AtFlags::empty());
        return Err(EXPIRED);
    }
    renameat(dir, staging, dir, file).map_err(|_| WRITE_ERROR)?;
    // The new revision is already visible. A failed fsync cannot roll it back.
    sync_dir(dir).map_err(|_| UNCERTAIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt, symlink},
        sync::Barrier,
        thread,
    };

    fn stored(result: Result<Commit, &'static str>) -> Record {
        match result.unwrap() {
            Commit::Committed(record) => record,
            Commit::Conflict(_) => panic!("expected successful publication"),
        }
    }

    #[test]
    fn false_delete_and_stale_writes_survive_reopen() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("plugin-data/source");
        let store = Backend::disk(dir.clone());
        assert!(store.snapshot().unwrap().is_empty());
        assert!(!dir.exists());
        let first = stored(store.commit("ui/dark", Some(json!(false)), 0));
        assert_eq!(
            first,
            Record {
                revision: 1,
                value: Some(json!(false))
            }
        );
        assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(dir.join(FILE)).unwrap().mode() & 0o777, 0o600);
        let reopened = Backend::disk(dir.clone());
        assert_eq!(reopened.snapshot().unwrap()["ui/dark"], first);
        assert_eq!(
            reopened.commit("ui/dark", None, 0),
            Ok(Commit::Conflict(Some(first)))
        );
        let deleted = stored(reopened.commit("ui/dark", None, 1));
        assert_eq!(
            deleted,
            Record {
                revision: 2,
                value: None
            }
        );
        for stale in [0, 1] {
            assert_eq!(
                store.commit("ui/dark", Some(json!(true)), stale),
                Ok(Commit::Conflict(Some(deleted.clone())))
            );
        }
        // A killed writer can leave an incomplete staging file next to the last commit.
        fs::write(dir.join(STAGING), b"{").unwrap();
        assert_eq!(
            Backend::disk(dir.clone()).snapshot().unwrap()["ui/dark"],
            deleted
        );
        assert_eq!(
            stored(store.commit("ui/dark", Some(json!(true)), 2)).revision,
            3
        );
        assert!(!dir.join(STAGING).exists());
        assert_eq!(stored(store.commit("other", Some(json!(0)), 0)).revision, 1);
    }

    #[test]
    fn racing_delete_and_set_have_exactly_one_winner() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("source");
        let store = Backend::disk(dir.clone());
        stored(store.commit("theme", Some(json!("night")), 0));
        let barrier = Arc::new(Barrier::new(2));
        let threads = [None, Some(json!("day"))].map(|value| {
            let client = Backend::disk(dir.clone());
            let start = barrier.clone();
            thread::spawn(move || {
                start.wait();
                client.commit("theme", value, 1).unwrap()
            })
        });
        let outcomes = threads.map(|t| t.join().unwrap());
        let winner = store.snapshot().unwrap()["theme"].clone();
        assert_eq!(winner.revision, 2);
        assert!(outcomes.contains(&Commit::Conflict(Some(winner.clone()))));
        assert!(outcomes.contains(&Commit::Committed(winner)));
    }

    #[test]
    fn a_busy_directory_or_failed_publication_cannot_mutate_an_accepted_commit() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("source");
        let store = Backend::disk(dir.clone());
        let first = stored(store.commit("theme", Some(json!("night")), 0));
        let lock = File::open(&dir).unwrap();
        lock.try_lock().unwrap();
        assert_eq!(store.snapshot().unwrap()["theme"], first);
        assert_eq!(store.commit("theme", None, 1), Err(BUSY));
        drop(lock);
        fs::create_dir(dir.join(STAGING)).unwrap();
        assert_eq!(store.commit("theme", None, 1), Err(WRITE_ERROR));
        assert_eq!(store.snapshot().unwrap()["theme"], first);
    }

    pub(super) fn fail_sync_for(directory: &Path) -> impl Fn(&File) -> io::Result<()> {
        let target = fs::metadata(directory).unwrap();
        move |dir| {
            let actual = dir.metadata()?;
            if (actual.dev(), actual.ino()) == (target.dev(), target.ino()) {
                Err(io::Error::other("private-marker"))
            } else {
                dir.sync_all()
            }
        }
    }

    #[test]
    fn first_publication_syncs_ancestors_left_by_an_interrupted_creator() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("orbmux/plugin-data/source");
        let store = Backend::disk(dir.clone());
        // Another process already created the path but stopped before syncing it.
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        for parent in [
            home.path(),
            &home.path().join("orbmux"),
            dir.parent().unwrap(),
        ] {
            assert_eq!(
                store.commit_with_sync(
                    "theme",
                    Some(json!(false)),
                    0,
                    fail_sync_for(parent),
                    || true
                ),
                Err(WRITE_ERROR)
            );
            assert!(!dir.join(FILE).exists());
        }
        assert_eq!(
            stored(store.commit("theme", Some(json!(false)), 0)).revision,
            1
        );
        // An existing commit proves the path has already been persisted.
        stored(store.commit_with_sync(
            "theme",
            None,
            1,
            fail_sync_for(dir.parent().unwrap()),
            || true,
        ));
    }

    #[test]
    fn loss_of_authority_while_staging_preserves_the_previous_revision() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("source");
        let store = Backend::disk(dir.clone());
        stored(store.commit("theme", Some(json!(false)), 0));
        let saved = fs::read(dir.join(FILE)).unwrap();
        assert_eq!(
            store.commit_checked("theme", None, 1, || {
                assert!(dir.join(STAGING).is_file());
                false
            }),
            Err(EXPIRED)
        );
        assert!(!dir.join(STAGING).exists());
        assert_eq!(fs::read(dir.join(FILE)).unwrap(), saved);
    }

    #[test]
    fn directory_sync_failure_after_rename_reports_an_uncertain_visible_revision() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("source");
        let store = Backend::disk(dir.clone());
        stored(store.commit("theme", Some(json!(false)), 0));
        assert_eq!(
            store.commit_with_sync("theme", None, 1, fail_sync_for(&dir), || true),
            Err(UNCERTAIN)
        );
        let visible = Record {
            revision: 2,
            value: None,
        };
        assert_eq!(store.snapshot().unwrap()["theme"], visible);
        assert_eq!(
            store.commit("theme", None, 1),
            Ok(Commit::Conflict(Some(visible)))
        );
    }

    #[test]
    fn acknowledged_fractional_values_return_without_rounding_after_restart() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("source");
        let store = Backend::disk(dir.clone());
        let data = json!((1..80).map(|i| f64::from(i) / 37.0).collect::<Vec<_>>());
        stored(store.commit("ratios", Some(data.clone()), 0));
        stored(store.commit("other", Some(json!("unrelated")), 0));
        let fetched = Backend::disk(dir).snapshot().unwrap();
        for (i, ratio) in data.as_array().unwrap().iter().enumerate() {
            assert_eq!(fetched["ratios"].value.as_ref().unwrap()[i], *ratio);
        }
    }

    #[test]
    fn ambiguous_json_objects_cannot_change_type_or_break_other_keys_on_restart() {
        let home = tempfile::tempdir().unwrap();
        let store = Backend::disk(home.path().join("source"));
        let first = stored(store.commit("safe", Some(json!(true)), 0));
        for data in [
            json!({"$serde_json::private::RawValue":"false"}),
            json!([{"$serde_json::private::RawValue":"invalid"}]),
        ] {
            assert!(bounded_value(&data).is_none());
            assert!(store.commit("other", Some(data), 0).is_err());
            assert_eq!(store.snapshot().unwrap()["safe"], first);
        }
    }

    #[test]
    fn damaged_data_is_never_replaced_or_echoed() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("source");
        let store = Backend::disk(dir.clone());
        stored(store.commit("safe", Some(json!("original")), 0));
        let file = dir.join(FILE);
        let prior = fs::read_to_string(&file).unwrap();
        let changed = prior.replace("original", "tampered");
        assert_ne!(prior, changed);
        for bad in [
            b"private-marker".to_vec(),
            vec![b' '; TOTAL + 1],
            changed.into_bytes(),
        ] {
            fs::write(&file, &bad).unwrap();
            assert!(store.snapshot().is_err());
            let err = store
                .commit("other", Some(json!("discarded")), 0)
                .unwrap_err();
            assert!(!err.contains("private-marker") && err.len() < 150);
            assert_eq!(fs::read(&file).unwrap(), bad);
        }
    }

    #[test]
    fn out_of_range_records_are_rejected_even_with_a_valid_checksum() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("source");
        let store = Backend::disk(dir.clone());
        stored(store.commit("safe", Some(json!(true)), 0));
        let file = dir.join(FILE);
        for (key, revision, value) in [
            ("theme", 0, None),
            ("theme", MAX_REVISION + 1, None),
            ("theme", 1, Some(json!(vec![true; 256]))),
            ("invalid\nkey", 1, Some(json!(true))),
        ] {
            let snapshot = Snapshot::from([(key.to_owned(), Record { revision, value })]);
            let bad = encode(&snapshot, true, &Ledger::default()).unwrap();
            fs::write(&file, &bad).unwrap();
            assert_eq!(store.snapshot(), Err(CORRUPT));
            assert_eq!(store.commit("other", None, 0), Err(CORRUPT));
            assert_eq!(fs::read(&file).unwrap(), bad);
        }
    }

    #[test]
    fn memory_handles_share_only_their_own_session_and_preserve_limits() {
        let store = Backend::memory();
        let other = store.clone();
        let name = "界".repeat(42);
        assert!(valid_key(&name));
        stored(store.commit(&name, Some(json!({"list":[1,2,"three"]})), 0));
        assert_eq!(other.snapshot().unwrap()[&name].revision, 1);
        assert!(Backend::memory().snapshot().unwrap().is_empty());
        for key in ["", "one\ntwo", &"界".repeat(43)] {
            assert!(!valid_key(key));
            assert!(store.commit(key, Some(json!(true)), 0).is_err());
        }
        let mut deep = json!(false);
        for _ in 0..9 {
            deep = json!([deep]);
        }
        for value in [
            Value::Null,
            json!([null]),
            deep,
            json!(vec![1; 256]),
            json!("x".repeat(16383)),
        ] {
            assert!(store.commit("invalid", Some(value), 0).is_err());
        }
        for i in 1..256 {
            stored(store.commit(&i.to_string(), None, 0));
        }
        assert!(store.commit("overflow", None, 0).is_err());
        assert_eq!(other.snapshot().unwrap().len(), 256);
        assert_eq!(stored(store.commit(&name, None, 1)).revision, 2);
    }

    #[test]
    fn aggregate_quota_keeps_the_last_snapshot_intact() {
        let store = Backend::memory();
        // Quoted text occupies exactly 16 KiB after JSON escaping. A second
        // layer of escapes would spuriously halve the effective quota.
        let value = json!("\"".repeat(8191));
        for n in 0..63 {
            stored(store.commit(&n.to_string(), Some(value.clone()), 0));
        }
        let before = store.snapshot().unwrap();
        assert!(store.commit("next", Some(value), 0).is_err());
        assert_eq!(store.snapshot().unwrap(), before);
    }

    #[test]
    fn links_private_modes_and_special_files_are_checked_without_blocking() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("plugin-data/source");
        let store = Backend::disk(dir.clone());
        stored(store.commit("safe", Some(json!(true)), 0));
        let file = dir.join(FILE);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(store.snapshot().is_err());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        let link = home.path().join("linked");
        symlink(dir.parent().unwrap(), &link).unwrap();
        assert!(Backend::disk(link.join("source")).snapshot().is_err());
        let original = dir.join("original");
        fs::rename(&file, &original).unwrap();
        symlink(&original, &file).unwrap();
        assert!(store.snapshot().is_err());
        assert!(store.commit("other", None, 0).is_err());
        assert!(file.is_symlink());
        fs::remove_file(&file).unwrap();
        rustix::fs::mkfifoat(rustix::fs::CWD, &file, rustix::fs::Mode::RUSR).unwrap();
        assert!(store.snapshot().is_err());
        assert!(store.commit("other", None, 0).is_err());
    }
}
