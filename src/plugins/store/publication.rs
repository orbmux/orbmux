//! Prepare each replacement and its exact previous bytes before touching
//! the active generation. Publish the personal entry point last.
mod journal;
use super::{Lock, MAX_LOCK, Roots, bounded, check_dir, read, read_bounded, regular};
use crate::plugins::trust::{self, Identity};
use anyhow::{Context, Result, ensure};
pub(in crate::plugins) use journal::recover;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

struct Change {
    path: PathBuf,
    next: NamedTempFile,
    backup: Option<Vec<u8>>,
}

fn stage(path: &Path, bytes: &[u8]) -> Result<NamedTempFile> {
    ensure!(bytes.len() as u64 <= MAX_LOCK, "Plug state too large");
    let mut temp = NamedTempFile::new_in(path.parent().unwrap())?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

impl Change {
    fn replace(path: PathBuf, value: &impl serde::Serialize) -> Result<Self> {
        let backup = regular(&path)?
            .map(|file| bounded(file, MAX_LOCK))
            .transpose()?;
        let mut bytes = serde_json::to_vec_pretty(value)?;
        bytes.push(b'\n');
        let next = stage(&path, &bytes)?;
        Ok(Self { path, next, backup })
    }

    fn exclusive(path: PathBuf, bytes: &[u8]) -> Result<Self> {
        ensure!(
            path.symlink_metadata()
                .is_err_and(|e| e.kind() == ErrorKind::NotFound),
            "{} already exists or is inaccessible",
            path.display()
        );
        let next = stage(&path, bytes)?;
        Ok(Self {
            path,
            next,
            backup: None,
        })
    }

    fn install(self) -> Result<()> {
        if let Some(backup) = &self.backup {
            ensure!(
                read_bounded(&self.path, MAX_LOCK)? == *backup,
                "stale plan: {} changed during publication",
                self.path.display()
            );
            self.next.persist(&self.path)
        } else {
            self.next.persist_noclobber(&self.path)
        }
        .with_context(|| format!("publishing {}", self.path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
thread_local! {
    static INTERRUPT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn interrupt_after(step: usize) {
    INTERRUPT.set(step);
}

fn install(roots: &Roots, changes: Vec<Change>) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    // A standalone approval has a single atomic rename and can precede
    // creation of the user's config directory.
    if changes.len() == 1 {
        let change = changes.into_iter().next().unwrap();
        let parent = File::open(change.path.parent().unwrap())?;
        change.install()?;
        return Ok(parent.sync_all()?);
    }
    let journal = journal::Journal::begin(roots, &changes)?;
    let result = changes.into_iter().try_for_each(|change| -> Result<()> {
        let parent = File::open(change.path.parent().unwrap())?;
        change.install()?;
        parent.sync_all()?;
        #[cfg(test)]
        if INTERRUPT.get() > 0 {
            INTERRUPT.set(INTERRUPT.get() - 1);
            assert_ne!(INTERRUPT.get(), 0, "simulated interrupted publication");
        }
        Ok(())
    });
    if let Err(error) = result {
        journal.undo(roots).context("incomplete Plug rollback")?;
        return Err(error);
    }
    // A surviving journal describes a complete generation. The next reader
    // will finish cleanup, even after an interruption here.
    let _ = journal::finish(roots);
    Ok(())
}

fn personal_directory(config: &Path, created: &mut Vec<PathBuf>) -> Result<()> {
    check_dir(config)?;
    for dir in [config.join("lua"), config.join("lua/plugins")] {
        match fs::create_dir(&dir) {
            Ok(()) => created.push(dir),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => check_dir(&dir)?,
            Err(error) => return Err(error.into()),
        }
    }
    ensure!(
        fs::read_dir(config.join("lua/plugins"))?.next().is_none(),
        "personal plugins appeared during review"
    );
    Ok(())
}

#[cfg(test)]
pub(in crate::plugins) fn publish_review(
    roots: &Roots,
    previous: &Lock,
    next: &Lock,
    grants: &[Identity],
    bootstrap: Option<&str>,
) -> Result<()> {
    publish_checked(roots, previous, next, grants, bootstrap, None, None)
}

// The caller holds store::writer from revalidation through this publication.
pub(in crate::plugins) fn publish_checked(
    roots: &Roots,
    previous: &Lock,
    next: &Lock,
    grants: &[Identity],
    bootstrap: Option<&str>,
    expected: Option<&BTreeSet<Identity>>,
    expected_history: Option<&Lock>,
) -> Result<()> {
    ensure!(read(roots)? == *previous, "stale plan: lock changed");
    super::validate_lock(next)?;
    let _state_writer = trust::writer(roots)?;
    let mut changes = vec![];
    let history_path = roots.state.join("previous.json");
    let history = (previous != next)
        .then(|| Change::replace(history_path.clone(), previous))
        .transpose()?;
    if let Some(expected) = expected_history {
        // Check the exact file staged for replacement. A grant-only
        // rollback must also verify the selection the user reviewed.
        let prior = match &history {
            Some(change) => change
                .backup
                .as_deref()
                .map(super::parse_lock)
                .transpose()?,
            None => super::read_file(&history_path)?,
        };
        ensure!(
            prior.as_ref() == Some(expected),
            "stale plan: previous lock changed"
        );
    }
    changes.extend(history);
    let existing = trust::read_file(roots)?;
    if let Some(expected) = expected {
        ensure!(*expected == existing, "stale plan: approvals changed");
    }
    if !grants.is_empty() {
        let mut approved = existing.clone();
        for grant in grants {
            if let Identity::Local(path) = grant {
                ensure!(
                    trust::local(roots, path)? == *path,
                    "checkout changed since review"
                );
            }
            approved.insert(grant.clone());
        }
        let change = Change::replace(roots.state.join("approvals.json"), &approved)?;
        let prior = change
            .backup
            .as_deref()
            .map(serde_json::from_slice::<BTreeSet<Identity>>)
            .transpose()?
            .unwrap_or_default();
        ensure!(prior == existing, "stale plan: approvals changed");
        changes.push(change);
    }
    // Publish the visible lock only after its approvals and rollback point
    // are durable. A fresh bootstrap adds its exclusive init.lua last.
    if previous != next {
        let lock = Change::replace(roots.config.join("plug-lock.json"), next)?;
        ensure!(
            bootstrap.is_none() || lock.backup.is_none(),
            "plug-lock.json appeared during review"
        );
        let prior = lock
            .backup
            .as_deref()
            .map(super::parse_lock)
            .transpose()?
            .unwrap_or_default();
        ensure!(prior == *previous, "stale plan: lock changed");
        changes.push(lock);
    }
    if let Some(init) = bootstrap {
        changes.push(Change::exclusive(
            roots.config.join("init.lua"),
            init.as_bytes(),
        )?);
        let mut created = vec![];
        let result =
            personal_directory(&roots.config, &mut created).and_then(|()| install(roots, changes));
        if result.is_err() {
            for dir in created.into_iter().rev() {
                let _ = fs::remove_dir(dir);
            }
        }
        result
    } else {
        install(roots, changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn exclusive_creation_failure_restores_exact_lock_history_and_grants() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = &Roots {
            config: home.path().to_owned(),
            state: home.path().to_owned(),
            data: home.path().to_owned(),
        };
        let lock = home.path().join("plug-lock.json");
        let approvals = home.path().join("approvals.json");
        let previous = home.path().join("previous.json");
        let init = home.path().join("init.lua");
        let json = b"{ \"plugins\": {}, \"version\": 1 }";
        fs::write(&lock, json)?;
        fs::write(&approvals, "[ ]")?;
        let changes = vec![
            Change::replace(previous.clone(), &Lock::default())?,
            Change::replace(lock.clone(), &Lock::default())?,
            Change::replace(approvals.clone(), &[Identity::Local(roots.config.clone())])?,
            Change::exclusive(init.clone(), b"approved root")?,
        ];
        // Simulate a competing writer after staging, during publication.
        symlink("other", &init)?;
        assert!(install(roots, changes).is_err());
        assert_eq!(fs::read(&lock)?, json);
        assert_eq!(fs::read(&approvals)?, b"[ ]");
        assert!(!previous.try_exists()?);
        assert_eq!(init.read_link()?, Path::new("other"));
        assert!(!home.path().join("other").try_exists()?);
        Ok(())
    }

    #[test]
    fn never_restore_a_concurrently_revoked_grant() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = &Roots {
            config: home.path().to_owned(),
            state: home.path().to_owned(),
            data: home.path().to_owned(),
        };
        let path = home.path().join("approvals.json");
        fs::write(&path, "[\"old\"]")?;
        let changes = vec![Change::replace(path.clone(), &["old", "new"])?];
        fs::write(&path, "[]")?;
        assert!(install(roots, changes).is_err());
        assert_eq!(fs::read_to_string(path)?, "[]");
        Ok(())
    }
}
