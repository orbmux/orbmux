//! Portable lockfiles name exact Git objects. Paths and trust remain machine-local.
use super::{config, git, leases, paths::Roots};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    os::unix::fs::OpenOptionsExt,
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

const MAX_LOCK: u64 = 8 * 1024 * 1024;

fn regular(path: &Path) -> Result<Option<File>> {
    match File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
    {
        Ok(file) => {
            ensure!(
                file.metadata()?.is_file(),
                "{} must be a regular file",
                path.display()
            );
            Ok(Some(file))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn bounded(file: File, limit: u64) -> Result<Vec<u8>> {
    ensure!(file.metadata()?.len() <= limit, "plugin file too large");
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "plugin file too large");
    Ok(bytes)
}

pub(super) fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>> {
    bounded(regular(path)?.context("file not found")?, limit)
}

fn read_file(path: &Path) -> Result<Option<Lock>> {
    let Some(file) = regular(path)? else {
        return Ok(None);
    };
    let bytes = bounded(file, MAX_LOCK).context("reading plug-lock.json")?;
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
    verify(roots, entry, None)
}

// The runtime keeps exactly the bytes covered by the verified digest, even for
// entry points and modules that won't be executed until the first invocation.
pub fn verified_sources(
    roots: &Roots,
    entry: &Entry,
) -> Result<(PathBuf, BTreeMap<PathBuf, Vec<u8>>)> {
    let mut sources = BTreeMap::new();
    let tree = verify(roots, entry, Some(&mut sources))?;
    Ok((tree.canonicalize()?, sources))
}

fn verify(
    roots: &Roots,
    entry: &Entry,
    sources: Option<&mut BTreeMap<PathBuf, Vec<u8>>>,
) -> Result<PathBuf> {
    let dir = directory(roots, entry);
    check_dir(&roots.data)?;
    check_dir(dir.parent().unwrap())?;
    check_dir(&dir)?;
    let tree = dir.join("tree");
    check_dir(&tree)?;
    let recorded = read_receipt(&dir)?;
    ensure!(
        recorded.source == entry.source
            && recorded.commit == entry.commit
            && recorded.hash == tree_hash(&tree, sources)?,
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

fn read_receipt(dir: &Path) -> Result<Receipt> {
    let file = regular(&dir.join("receipt.json"))?.context("missing snapshot receipt")?;
    Ok(serde_json::from_slice(&bounded(file, 8192)?)?)
}

// Include file names and lengths in the digest so moving a module, adding a new
// entry point or replacing a file with a link invalidates the snapshot.
fn tree_hash(root: &Path, mut sources: Option<&mut BTreeMap<PathBuf, Vec<u8>>>) -> Result<String> {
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
            let name = path.strip_prefix(root)?;
            let bytes = bounded(
                regular(&path)?.context("missing snapshot file")?,
                remaining as u64,
            )?;
            remaining = remaining
                .checked_sub(bytes.len())
                .context("snapshot too large")?;
            hash.update(name.as_os_str().as_encoded_bytes());
            hash.update([0]);
            hash.update((bytes.len() as u64).to_le_bytes());
            hash.update(&bytes);
            if let Some(sources) = sources.as_mut()
                && name.extension().is_some_and(|ext| ext == "lua")
                && (name.starts_with("plugin") || name.starts_with("lua"))
            {
                sources.insert(name.to_owned(), bytes);
            }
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
        hash: tree_hash(&tree, None)?,
    };
    ensure!(
        receipt.hash == tree_hash(&scratch.join("tree"), None)?,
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
    ensure!(
        temp.as_file().metadata()?.len() <= MAX_LOCK,
        "plug-lock.json too large"
    );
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
    use std::io::{Seek, SeekFrom};
    let Some(mut file) = regular(&roots.state.join("history.log"))? else {
        return Ok(vec![]);
    };
    let len = file.metadata()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(128 * 1024)))?;
    let mut lines = vec![];
    file.take(128 * 1024).read_to_end(&mut lines)?;
    Ok(String::from_utf8_lossy(&lines)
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
    let receipt = read_receipt(dir)?;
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
