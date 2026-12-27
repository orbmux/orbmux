//! Prepare each replacement and its exact previous bytes before touching
//! the active generation. Publish the personal entry point last.
use super::{Lock, MAX_LOCK, Roots, bounded, check_dir, read, read_bounded, regular};
use crate::plugins::trust::{self, Identity};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

struct Change {
    path: PathBuf,
    next: NamedTempFile,
    backup: Option<NamedTempFile>,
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
            .map(|file| stage(&path, &bounded(file, MAX_LOCK)?))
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

    fn install(self) -> Result<Installed> {
        let file = if let Some(backup) = &self.backup {
            ensure!(
                read_bounded(&self.path, MAX_LOCK)? == read_bounded(backup.path(), MAX_LOCK)?,
                "stale plan: {} changed during publication",
                self.path.display()
            );
            self.next.persist(&self.path)
        } else {
            self.next.persist_noclobber(&self.path)
        }
        .with_context(|| format!("publishing {}", self.path.display()))?;
        Ok(Installed {
            path: self.path,
            file,
            backup: self.backup,
        })
    }
}

struct Installed {
    path: PathBuf,
    file: File,
    backup: Option<NamedTempFile>,
}

impl Installed {
    fn restore(self) -> Result<()> {
        // Never remove a path replaced by the user after our own rename.
        let current = self.path.symlink_metadata()?;
        let ours = self.file.metadata()?;
        ensure!(
            current.dev() == ours.dev() && current.ino() == ours.ino(),
            "file replaced during publication"
        );
        if let Some(backup) = self.backup {
            backup.persist(&self.path)?;
        } else {
            fs::remove_file(&self.path)?;
        }
        File::open(self.path.parent().unwrap())?.sync_all()?;
        Ok(())
    }
}

fn install(changes: Vec<Change>) -> Result<()> {
    let mut applied = Vec::new();
    let result = changes.into_iter().try_for_each(|change| -> Result<()> {
        let parent = File::open(change.path.parent().unwrap())?;
        applied.push(change.install()?);
        parent.sync_all()?;
        Ok(())
    });
    if let Err(error) = result {
        let mut recovery = None;
        for installed in applied.into_iter().rev() {
            if let Err(e) = installed.restore() {
                recovery = Some(e);
            }
        }
        if let Some(e) = recovery {
            return Err(error.context(format!("incomplete Plug rollback: {e}")));
        }
        return Err(error);
    }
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

// The caller holds store::writer from revalidation through this publication.
pub(in crate::plugins) fn publish_review(
    roots: &Roots,
    previous: &Lock,
    next: &Lock,
    grants: &[Identity],
    bootstrap: Option<&str>,
) -> Result<()> {
    ensure!(read(roots)? == *previous, "stale plan: lock changed");
    fs::create_dir_all(&roots.state)?;
    let mut changes = vec![];
    if previous != next {
        changes.push(Change::replace(
            roots.state.join("previous.json"),
            previous,
        )?);
        let lock = Change::replace(roots.config.join("plug-lock.json"), next)?;
        ensure!(
            bootstrap.is_none() || lock.backup.is_none(),
            "plug-lock.json appeared during review"
        );
        changes.push(lock);
    }
    let approvals;
    if !grants.is_empty() {
        approvals = trust::prepare(roots, grants)?;
        changes.push(Change::replace(
            roots.state.join("approvals.json"),
            &approvals.1,
        )?);
    }
    if let Some(init) = bootstrap {
        changes.push(Change::exclusive(
            roots.config.join("init.lua"),
            init.as_bytes(),
        )?);
        let mut created = vec![];
        let result =
            personal_directory(&roots.config, &mut created).and_then(|()| install(changes));
        if result.is_err() {
            for dir in created.into_iter().rev() {
                let _ = fs::remove_dir(dir);
            }
        }
        result
    } else {
        install(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn exclusive_creation_failure_restores_exact_lock_history_and_grants() -> Result<()> {
        let home = tempfile::tempdir()?;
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
            Change::replace(approvals.clone(), &["new approval"])?,
            Change::exclusive(init.clone(), b"approved root")?,
        ];
        // Simulate a competing writer after staging, during publication.
        symlink("other", &init)?;
        assert!(install(changes).is_err());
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
        let path = home.path().join("approvals.json");
        fs::write(&path, "[\"old\"]")?;
        let changes = vec![Change::replace(path.clone(), &["old", "new"])?];
        fs::write(&path, "[]")?;
        assert!(install(changes).is_err());
        assert_eq!(fs::read_to_string(path)?, "[]");
        Ok(())
    }
}
