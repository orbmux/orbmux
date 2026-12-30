//! Write-ahead undo for files split between XDG state and config.
//! The last rename (lock or bootstrap entry point)
//! commits the generation. The journal never chooses a filesystem path.
use super::{
    Change, File, Identity, MAX_LOCK, PathBuf, Result, Roots, ensure, fs, regular, stage, trust,
};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    io::{ErrorKind, Write},
    os::unix::fs::MetadataExt,
};
use tempfile::NamedTempFile;

const PENDING: &str = "review.pending";
// Allow escaped JSON backup text for history, approvals, and the active lock.
const MAX_JOURNAL: u64 = 7 * MAX_LOCK;

#[derive(Serialize, Deserialize)]
enum Target {
    History,
    Approvals,
    Lock,
    Init,
}

impl Target {
    fn path(&self, roots: &Roots) -> PathBuf {
        match self {
            Self::History => roots.state.join("previous.json"),
            Self::Approvals => roots.state.join("approvals.json"),
            Self::Lock => roots.config.join("plug-lock.json"),
            Self::Init => roots.config.join("init.lua"),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Record {
    target: Target,
    device: u64,
    inode: u64,
    hash: [u8; 32],
    before: Option<String>,
}

impl Record {
    fn new(roots: &Roots, change: &Change) -> Result<Self> {
        let target = [
            Target::History,
            Target::Approvals,
            Target::Lock,
            Target::Init,
        ]
        .into_iter()
        .find(|t| t.path(roots) == change.path)
        .context("unexpected Plug publication target")?;
        let meta = change.next.as_file().metadata()?;
        Ok(Self {
            target,
            device: meta.dev(),
            inode: meta.ino(),
            hash: Sha256::digest(super::read_bounded(change.next.path(), MAX_LOCK)?).into(),
            before: change
                .backup
                .as_deref()
                .map(std::str::from_utf8)
                .transpose()?
                .map(str::to_owned),
        })
    }

    // A user can edit in place, replace a file or revoke a grant while
    // Orbmux is stopped. Neither identity nor content alone is enough.
    fn installed(&self, roots: &Roots) -> Result<bool> {
        let path = self.target.path(roots);
        let meta = match path.symlink_metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        if !meta.is_file()
            || meta.dev() != self.device
            || meta.ino() != self.inode
            || meta.len() > MAX_LOCK
        {
            return Ok(false);
        }
        let hash: [u8; 32] = Sha256::digest(super::read_bounded(&path, MAX_LOCK)?).into();
        Ok(hash == self.hash)
    }

    fn undo(&self, roots: &Roots) -> Result<()> {
        if !self.installed(roots)? {
            return Ok(());
        }
        let path = self.target.path(roots);
        if let Some(old) = &self.before {
            match self.target {
                Target::Approvals => {
                    let before: BTreeSet<Identity> = serde_json::from_str(old)?;
                    ensure!(
                        before.is_subset(&trust::read_file(roots)?),
                        "cannot restore revoked approvals"
                    );
                }
                Target::Lock => {
                    super::super::parse_lock(old.as_bytes())?;
                }
                Target::Init => anyhow::bail!("bootstrap cannot replace personal configuration"),
                Target::History => {}
            }
            let backup = stage(&path, old.as_bytes())?;
            if self.installed(roots)? {
                backup.persist(&path)?;
            }
        } else {
            fs::remove_file(&path)?;
        }
        File::open(path.parent().unwrap())?.sync_all()?;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct Journal {
    config: (u64, u64),
    changes: Vec<Record>,
}

fn profile(roots: &Roots) -> Result<(u64, u64)> {
    let meta = roots.config.metadata()?;
    Ok((meta.dev(), meta.ino()))
}

impl Journal {
    pub(super) fn begin(roots: &Roots, changes: &[Change]) -> Result<Self> {
        let changes = changes
            .iter()
            .map(|change| Record::new(roots, change))
            .collect::<Result<_>>()?;
        let journal = Self {
            config: profile(roots)?,
            changes,
        };
        let mut file = NamedTempFile::new_in(&roots.state)?;
        file.write_all(&serde_json::to_vec(&journal)?)?;
        ensure!(
            file.as_file().metadata()?.len() <= MAX_JOURNAL,
            "Plug transaction too large"
        );
        file.as_file().sync_all()?;
        file.persist_noclobber(roots.state.join(PENDING))?;
        File::open(&roots.state)?.sync_all()?;
        Ok(journal)
    }

    pub(super) fn undo(&self, roots: &Roots) -> Result<()> {
        for record in self.changes.iter().rev() {
            record.undo(roots)?;
        }
        finish(roots)
    }
}

pub(super) fn finish(roots: &Roots) -> Result<()> {
    fs::remove_file(roots.state.join(PENDING))?;
    File::open(&roots.state)?.sync_all()?;
    Ok(())
}

// The state writer covers both recovery and the entire publication. A normal
// read neither creates the state directory nor takes any writer locks.
pub(in crate::plugins) fn recover(roots: &Roots) -> Result<()> {
    let pending = roots.state.join(PENDING);
    if pending
        .symlink_metadata()
        .is_err_and(|e| e.kind() == ErrorKind::NotFound)
    {
        return Ok(());
    }
    let _guard = trust::writer(roots)?;
    let Some(file) = regular(&pending)? else {
        return Ok(());
    };
    let bytes = super::super::bounded(file, MAX_JOURNAL)?;
    let journal: Journal =
        serde_json::from_slice(&bytes).context("invalid pending Plug publication")?;
    ensure!(
        journal.config == profile(roots)?,
        "recover interrupted Plug review with its original configuration directory"
    );
    let last = journal.changes.last().context("empty Plug transaction")?;
    if last.installed(roots)? {
        finish(roots)
    } else {
        journal.undo(roots)
    }
}
