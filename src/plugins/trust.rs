//! Machine-local consent is independent of the shared lockfile.
use super::paths::Roots;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{BufReader, ErrorKind},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum Identity {
    Local(PathBuf),
    Git {
        source: String,
        commit: String,
    },
    Distribution {
        source: String,
        commit: String,
        hash: String,
    },
}

pub fn local(roots: &Roots, path: &Path) -> Result<PathBuf> {
    let path = path
        .canonicalize()
        .with_context(|| format!("checkout {}", path.display()))?;
    ensure!(path.is_dir(), "{} is not a directory", path.display());
    if roots.data.try_exists()? {
        ensure!(
            !path.starts_with(roots.data.canonicalize()?),
            "managed snapshots cannot be used as local checkouts"
        );
    }
    Ok(path)
}

pub(super) fn read(roots: &Roots) -> Result<BTreeSet<Identity>> {
    match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(roots.state.join("approvals.json"))
    {
        Ok(file) => {
            ensure!(file.metadata()?.is_file(), "invalid plugin approvals file");
            serde_json::from_reader(BufReader::new(file)).context("invalid plugin approvals")
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(e) => Err(e.into()),
    }
}

pub fn approved(roots: &Roots, identity: &Identity) -> Result<bool> {
    Ok(read(roots)?.contains(identity))
}

// Hold this writer through publication or rollback of the complete review.
pub(super) fn prepare(
    roots: &Roots,
    identities: &[Identity],
) -> Result<(File, BTreeSet<Identity>)> {
    fs::create_dir_all(&roots.state)?;
    let writer = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(roots.state.join("approvals.lock"))?;
    writer.lock()?;
    let mut grants = read(roots)?;
    for identity in identities {
        if let Identity::Local(path) = identity {
            ensure!(
                local(roots, path)? == *path,
                "checkout changed since review"
            );
        }
        grants.insert(identity.clone());
    }
    Ok((writer, grants))
}

#[cfg(test)]
pub fn record(roots: &Roots, identities: &[Identity]) -> Result<()> {
    let unchanged = super::store::read(roots)?;
    super::store::publish_review(roots, &unchanged, &unchanged, identities, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn consent_files_must_not_follow_links() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().join("config"),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        fs::create_dir_all(&roots.state)?;
        fs::create_dir_all(&roots.config)?;
        let id = Identity::Local(roots.config.canonicalize()?);
        let outside = roots.config.join("shared.json");
        let supplied = serde_json::to_vec(std::slice::from_ref(&id))?;
        fs::write(&outside, &supplied)?;
        symlink(&outside, roots.state.join("approvals.json"))?;
        assert!(approved(&roots, &id).is_err());
        fs::remove_file(roots.state.join("approvals.json"))?;
        symlink(&outside, roots.state.join("approvals.lock"))?;
        assert!(record(&roots, &[id]).is_err());
        assert_eq!(fs::read(outside)?, supplied);
        Ok(())
    }

    #[test]
    fn retargeted_dir() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().join("config"),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let link = home.path().join("dev");
        for name in ["one", "two", "data/snapshot"] {
            std::fs::create_dir_all(home.path().join(name))?;
        }
        symlink("one", &link)?;
        let grant = Identity::Local(local(&roots, &link)?);
        record(&roots, std::slice::from_ref(&grant))?;
        assert!(approved(&roots, &grant)?);
        std::fs::remove_file(&link)?;
        symlink("two", &link)?;
        assert!(!approved(&roots, &Identity::Local(local(&roots, &link)?))?);
        std::fs::remove_file(&link)?;
        symlink("data/snapshot", &link)?;
        assert!(local(&roots, &link).is_err());
        Ok(())
    }
}
