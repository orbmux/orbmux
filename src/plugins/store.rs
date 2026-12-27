//! Portable lockfiles name exact Git objects. Paths and trust remain machine-local.
use super::{config, git, leases, paths::Roots};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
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
    #[serde(deserialize_with = "unique_entries")]
    pub plugins: BTreeMap<String, Entry>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "unique_entries"
    )]
    pub distributions: BTreeMap<String, Entry>,
    #[serde(
        default,
        skip_serializing_if = "BTreeSet::is_empty",
        deserialize_with = "unique_names"
    )]
    pub(super) independent: BTreeSet<String>,
}

fn unique_names<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeSet<String>, D::Error> {
    let names = Vec::<String>::deserialize(deserializer)?;
    let count = names.len();
    let names: BTreeSet<_> = names.into_iter().collect();
    if count == 0 || count != names.len() {
        return Err(serde::de::Error::custom(
            "expected a nonempty list of unique independent plugins",
        ));
    }
    Ok(names)
}

// A publisher must not be able to hide one pin behind a duplicate JSON key.
fn unique_entries<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, Entry>, D::Error> {
    struct Entries;
    impl<'de> serde::de::Visitor<'de> for Entries {
        type Value = BTreeMap<String, Entry>;

        fn expecting(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
            out.write_str("unique lock entries")
        }

        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut map: M,
        ) -> Result<Self::Value, M::Error> {
            let mut entries = BTreeMap::new();
            while let Some((name, pin)) = map.next_entry()? {
                if entries.insert(name, pin).is_some() {
                    return Err(serde::de::Error::custom("duplicate lock entry"));
                }
            }
            Ok(entries)
        }
    }
    deserializer.deserialize_map(Entries)
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            version: 1,
            plugins: BTreeMap::new(),
            distributions: BTreeMap::new(),
            independent: BTreeSet::new(),
        }
    }
}

impl Lock {
    // A personal declaration may keep its tracking choice after the last
    // distribution is removed. Keep legacy formats for all other profiles.
    fn required_version(&self) -> u8 {
        if !self.independent.is_empty() {
            3
        } else if !self.distributions.is_empty() {
            2
        } else {
            1
        }
    }

    pub(super) fn set_distributions(&mut self, entries: BTreeMap<String, Entry>) {
        self.distributions = entries;
        self.version = self.required_version();
    }

    pub(super) fn set_independent(&mut self, name: &str, value: bool) {
        if value {
            self.independent.insert(name.to_owned());
        } else {
            self.independent.remove(name);
        }
        self.version = self.required_version();
    }

    pub(super) fn snapshots(&self) -> impl Iterator<Item = &Entry> {
        self.plugins.values().chain(self.distributions.values())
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
    parse_lock(&bytes).map(Some)
}

pub(super) fn parse_lock(bytes: &[u8]) -> Result<Lock> {
    ensure!(bytes.len() as u64 <= MAX_LOCK, "plug-lock.json too large");
    let lock: Lock = serde_json::from_slice(bytes).context("invalid plug-lock.json")?;
    validate_lock(&lock)?;
    Ok(lock)
}

fn validate_lock(lock: &Lock) -> Result<()> {
    ensure!(
        lock.version == lock.required_version(),
        "unsupported plug-lock.json format"
    );
    ensure!(
        lock.plugins
            .keys()
            .all(|name| config::valid_plugin_name(name)),
        "invalid plugin lock name"
    );
    for name in &lock.independent {
        ensure!(
            lock.plugins.contains_key(name),
            "unknown independent plugin"
        );
    }
    for (source, entry) in &lock.distributions {
        ensure!(source == &entry.source, "invalid distribution lock key");
    }
    for (name, entry) in lock.plugins.iter().chain(&lock.distributions) {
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
    Ok(())
}

pub fn read(roots: &Roots) -> Result<Lock> {
    recover(roots)?;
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
    verify(roots, entry, None).map(|(tree, _)| tree)
}

// Exact recovery may fetch an absent object. A present but damaged receipt,
// tree or symlink must be reported before any contact with the repository.
pub(super) fn ensure_absent(roots: &Roots, entry: &Entry) -> Result<()> {
    let path = directory(roots, entry);
    for dir in [&*roots.data, path.parent().unwrap(), &path] {
        match dir.symlink_metadata() {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Ok(meta) if meta.is_dir() => continue,
            _ => break,
        }
    }
    anyhow::bail!("invalid snapshot for {} {}", entry.source, entry.commit)
}

pub(super) fn verified_digest(roots: &Roots, entry: &Entry) -> Result<String> {
    verify(roots, entry, None).map(|(_, hash)| hash)
}

// The runtime keeps exactly the bytes covered by the verified digest, even for
// entry points and modules that won't be executed until the first invocation.
pub fn verified_sources(
    roots: &Roots,
    entry: &Entry,
) -> Result<(PathBuf, BTreeMap<PathBuf, Vec<u8>>, String)> {
    let mut sources = BTreeMap::new();
    let (tree, hash) = verify(roots, entry, Some(&mut sources))?;
    sources.retain(|name, _| {
        name.extension().is_some_and(|ext| ext == "lua")
            && (name.starts_with("plugin") || name.starts_with("lua"))
    });
    Ok((tree.canonicalize()?, sources, hash))
}

pub(super) fn tree_digest(tree: &Path) -> Result<String> {
    tree_hash(tree, None)
}

// Configuration and published lock advice must come from the very bytes
// covered by the distribution approval, including root-level files.
pub(super) fn distribution_files(tree: &Path) -> Result<(String, BTreeMap<PathBuf, Vec<u8>>)> {
    let mut files = BTreeMap::new();
    let hash = tree_hash(tree, Some(&mut files))?;
    Ok((hash, files))
}

fn verify(
    roots: &Roots,
    entry: &Entry,
    sources: Option<&mut BTreeMap<PathBuf, Vec<u8>>>,
) -> Result<(PathBuf, String)> {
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
    Ok((tree, recorded.hash))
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
    let mut count = 0;
    let mut entries = 1024 * 64;
    while let Some(dir) = pending.pop() {
        check_dir(&dir)?;
        let mut files = fs::read_dir(dir)?
            .take(entries + 1)
            .collect::<std::io::Result<Vec<_>>>()?;
        entries = entries
            .checked_sub(files.len())
            .context("too many snapshot entries")?;
        files.sort_by_key(|file| file.file_name());
        for file in files {
            let path = file.path();
            let kind = file.file_type()?;
            if kind.is_dir() {
                pending.push(path);
                continue;
            }
            ensure!(kind.is_file(), "unsafe file in snapshot");
            count += 1;
            ensure!(count <= 1024, "too many snapshot files");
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
            if let Some(sources) = sources.as_mut() {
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

mod publication;
#[cfg(test)]
pub(super) use publication::publish_review;
pub(super) use publication::{publish_checked, recover};

#[cfg(test)]
pub fn publish(roots: &Roots, previous: &Lock, next: &Lock) -> Result<()> {
    publish_review(roots, previous, next, &[], None)
}

pub fn previous(roots: &Roots) -> Result<Option<Lock>> {
    recover(roots)?;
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

fn read_guard(roots: &Roots) -> Result<Option<File>> {
    let path = if roots.data.try_exists()? {
        check_dir(&roots.data)?;
        &roots.data
    } else if roots.config.try_exists()? {
        // The writer also locks config. Reviewing an uncached profile
        // must not create a snapshot store.
        &roots.config
    } else {
        return Ok(None);
    };
    let guard = File::open(path)?;
    guard.lock_shared()?;
    Ok(Some(guard))
}

pub fn acquire(roots: &Roots) -> Result<(Lock, leases::Leases)> {
    if !roots.config.join("plug-lock.json").try_exists()? || !roots.data.try_exists()? {
        return Ok((read(roots)?, leases::Leases::default()));
    }
    let _guard = read_guard(roots)?;
    let lock = read(roots)?;
    let leases = leases::hold(roots, [&lock])?;
    Ok((lock, leases))
}

// Keep both sides of a rollback available for review even if another client
// publishes a new generation and retires the previous recovery point.
pub(super) fn acquire_recovery(roots: &Roots) -> Result<(Lock, Lock, leases::Leases)> {
    let _guard = read_guard(roots)?;
    let active = read(roots)?;
    let prior = previous(roots)?.context("no recoverable previous lock")?;
    let leases = leases::hold(roots, [&active, &prior])?;
    Ok((active, prior, leases))
}

fn retained(roots: &Roots, keep: &[Lock], dir: &Path) -> bool {
    keep.iter()
        .flat_map(Lock::snapshots)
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

#[cfg(test)]
mod tests;
