//! Portable lockfiles name exact Git objects. Paths and trust remain machine-local.
use super::{config, git, leases, paths::Roots};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub source: String,
    pub requested: String,
    pub commit: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    version: u8,
    pub plugins: BTreeMap<String, Entry>,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            version: 1,
            plugins: BTreeMap::new(),
        }
    }
}

fn read_file(path: &Path) -> Result<Option<Lock>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let lock: Lock = serde_json::from_slice(&bytes).context("invalid plug-lock.json")?;
    ensure!(lock.version == 1, "unsupported plug-lock.json format");
    for (name, entry) in &lock.plugins {
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "invalid lock name"
        );
        ensure!(
            config::git_source(&entry.source)? == entry.source,
            "invalid lock source"
        );
        config::validate_ref(&entry.requested)?;
        ensure!(git::commit(&entry.commit), "invalid commit for {name}");
        if let Some(id) = entry.requested.strip_prefix("commit:") {
            ensure!(
                id.eq_ignore_ascii_case(&entry.commit),
                "wrong locked commit for {name}"
            );
        }
    }
    Ok(Some(lock))
}

pub fn read(roots: &Roots) -> Result<Lock> {
    Ok(read_file(&roots.config.join("plug-lock.json"))?.unwrap_or_default())
}

pub(super) fn directory(roots: &Roots, entry: &Entry) -> PathBuf {
    let source = format!("{:x}", Sha256::digest(entry.source.as_bytes()));
    roots.data.join(source).join(&entry.commit)
}

fn check_dir(path: &Path) -> Result<()> {
    ensure!(
        fs::symlink_metadata(path)?.is_dir(),
        "unsafe plugin store path {}",
        path.display()
    );
    Ok(())
}

pub fn snapshot(roots: &Roots, entry: &Entry) -> Result<PathBuf> {
    let dir = directory(roots, entry);
    check_dir(&roots.data)?;
    check_dir(dir.parent().unwrap())?;
    check_dir(&dir)?;
    let tree = dir.join("tree");
    check_dir(&tree)?;
    let receipt = dir.join("receipt.json");
    ensure!(
        fs::symlink_metadata(&receipt)?.is_file(),
        "unsafe snapshot receipt"
    );
    let recorded: Receipt = serde_json::from_slice(&fs::read(receipt)?)?;
    ensure!(
        recorded.source == entry.source
            && recorded.commit == entry.commit
            && recorded.hash == tree_hash(&tree)?,
        "snapshot does not match approved revision"
    );
    Ok(tree)
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    source: String,
    commit: String,
    hash: String,
}

// Include file names and lengths in the digest so moving a module, adding a new
// entry point or replacing a file with a link invalidates the snapshot.
fn tree_hash(root: &Path) -> Result<String> {
    let mut pending = vec![root.to_owned()];
    let mut hash = Sha256::new();
    let mut remaining = git::MAX_TREE;
    while let Some(dir) = pending.pop() {
        let mut files = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
        files.sort_by_key(|file| file.file_name());
        for file in files {
            let path = file.path();
            let kind = file.file_type()?;
            if kind.is_dir() {
                pending.push(path);
                continue;
            }
            ensure!(kind.is_file(), "unsafe file in snapshot");
            let name = path.strip_prefix(root)?.as_os_str().as_encoded_bytes();
            ensure!(
                file.metadata()?.len() <= remaining as u64,
                "snapshot too large"
            );
            let bytes = fs::read(&path)?;
            remaining = remaining
                .checked_sub(bytes.len())
                .context("snapshot too large")?;
            hash.update(name);
            hash.update([0]);
            hash.update((bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

// Serialize both the config's transaction and changes to a shared snapshot store.
pub fn writer(roots: &Roots) -> Result<(File, File)> {
    fs::create_dir_all(&roots.config)?;
    fs::create_dir_all(&roots.data)?;
    check_dir(&roots.data)?;
    let config = File::open(&roots.config)?;
    let data = File::open(&roots.data)?;
    config.lock()?;
    data.lock()?;
    Ok((config, data))
}

pub fn materialize(roots: &Roots, entry: &Entry, scratch: &Path) -> Result<PathBuf> {
    let dir = directory(roots, entry);
    let source = dir.parent().unwrap();
    fs::create_dir_all(source)?;
    check_dir(source)?;
    if dir.try_exists()? {
        return snapshot(roots, entry);
    }
    let staging = tempfile::tempdir_in(source)?;
    let tree = staging.path().join("tree");
    // Re-export the reviewed object without re-resolving a moving ref.
    git::export(scratch, &entry.commit, &tree)?;
    let receipt = Receipt {
        source: entry.source.clone(),
        commit: entry.commit.clone(),
        hash: tree_hash(&tree)?,
    };
    ensure!(
        receipt.hash == tree_hash(&scratch.join("tree"))?,
        "staged plugin changed"
    );
    let file = File::create(staging.path().join("receipt.json"))?;
    serde_json::to_writer(&file, &receipt)?;
    file.sync_all()?;
    File::open(staging.path())?.sync_all()?;
    fs::rename(staging.path(), &dir)?;
    File::open(source)?.sync_all()?;
    File::open(&roots.data)?.sync_all()?;
    Ok(dir.join("tree"))
}

fn save(path: &Path, value: &Lock) -> Result<()> {
    let parent = path.parent().unwrap();
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut temp, value)?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}

// The caller holds writer from revalidation through this publication.
pub fn publish(roots: &Roots, previous: &Lock, next: &Lock) -> Result<()> {
    ensure!(read(roots)? == *previous, "stale plan: lock changed");
    if previous != next {
        fs::create_dir_all(&roots.state)?;
        save(&roots.state.join("previous.json"), previous)?;
        save(&roots.config.join("plug-lock.json"), next)?;
    }
    Ok(())
}

pub fn previous(roots: &Roots) -> Result<Option<Lock>> {
    read_file(&roots.state.join("previous.json"))
}

// Logs are diagnostic only. Failure to append must never turn a published
// transaction into a reported failure.
pub fn log(roots: &Roots, message: &str) {
    use std::os::unix::fs::OpenOptionsExt;
    let Ok(()) = fs::create_dir_all(&roots.state) else {
        return;
    };
    let Ok(mut file) = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(roots.state.join("history.log"))
    else {
        return;
    };
    let line = git::plain(message, 2048)
        .split_whitespace()
        .map(|word| {
            if word.contains("://") && word.contains(['@', '?', '#']) {
                "[redacted]"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let _ = file.write_all(format!("{line}\n").as_bytes());
}

pub fn recent(roots: &Roots) -> Result<Vec<String>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = match File::open(roots.state.join("history.log")) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let len = file.metadata()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(128 * 1024)))?;
    let mut lines = String::new();
    file.take(128 * 1024).read_to_string(&mut lines)?;
    Ok(lines
        .lines()
        .rev()
        .take(200)
        .map(|s| git::plain(s, 2048))
        .collect())
}

pub fn acquire(roots: &Roots) -> Result<(Lock, leases::Leases)> {
    if !roots.config.join("plug-lock.json").try_exists()? || !roots.data.try_exists()? {
        return Ok((read(roots)?, leases::Leases::default()));
    }
    check_dir(&roots.data)?;
    let guard = File::open(&roots.data)?;
    guard.lock_shared()?;
    let lock = read(roots)?;
    let leases = leases::hold(roots, &lock)?;
    Ok((lock, leases))
}

fn retained(roots: &Roots, keep: &[Lock], dir: &Path) -> bool {
    keep.iter()
        .flat_map(|lock| lock.plugins.values())
        .any(|entry| directory(roots, entry) == dir)
}

// A hexadecimal name alone does not establish ownership. Accept only the
// expected directory layout, intact receipt and exact source/commit path.
fn managed(roots: &Roots, dir: &Path) -> Result<Entry> {
    check_dir(dir.parent().unwrap())?;
    check_dir(dir)?;
    ensure!(
        fs::read_dir(dir)?.count() == 2,
        "unexpected files beside snapshot"
    );
    let path = dir.join("receipt.json");
    ensure!(
        path.symlink_metadata()?.is_file(),
        "unsafe snapshot receipt"
    );
    let receipt: Receipt = serde_json::from_slice(&fs::read(path)?)?;
    ensure!(
        git::commit(&receipt.commit) && config::git_source(&receipt.source)? == receipt.source,
        "unsafe snapshot identity"
    );
    let entry = Entry {
        source: receipt.source,
        commit: receipt.commit,
        requested: "HEAD".into(),
    };
    ensure!(
        directory(roots, &entry) == dir,
        "snapshot identity mismatch"
    );
    snapshot(roots, &entry)?;
    Ok(entry)
}

pub fn unused(roots: &Roots, keep: &[Lock]) -> Result<Vec<Entry>> {
    let mut list = vec![];
    if !roots.data.try_exists()? {
        return Ok(list);
    }
    check_dir(&roots.data)?;
    for source in fs::read_dir(&roots.data)? {
        let source = source?;
        let name = source.file_name();
        if !source.file_type()?.is_dir()
            || name.len() != 64
            || !name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit)
        {
            continue;
        }
        for dir in fs::read_dir(source.path())? {
            let path = dir?.path();
            if !retained(roots, keep, &path)
                && let Ok(entry) = managed(roots, &path)
            {
                list.push(entry);
            }
        }
    }
    list.sort_by(|a, b| (&a.source, &a.commit).cmp(&(&b.source, &b.commit)));
    Ok(list)
}

/// Require both the writer lock and a successful, non-blocking exclusive lease.
/// Restrict deletion to the exact set shown before confirmation.
pub fn collect(roots: &Roots, keep: &[Lock], reviewed: &[Entry]) -> Result<Vec<PathBuf>> {
    let mut removed = vec![];
    for entry in reviewed {
        let dir = directory(roots, entry);
        if retained(roots, keep, &dir) || managed(roots, &dir).as_ref().ok() != Some(entry) {
            continue;
        }
        let lease = File::open(&dir)?;
        if lease.try_lock().is_err() {
            continue;
        }
        fs::remove_dir_all(&dir)?;
        removed.push(dir);
    }
    Ok(removed)
}
