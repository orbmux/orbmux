//! Machine-local consent is independent of the shared lockfile.
use super::paths::Roots;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub enum Identity {
    Local(PathBuf),
    Git { source: String, commit: String },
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

fn read(roots: &Roots) -> Result<BTreeSet<Identity>> {
    match fs::read(roots.state.join("approvals.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes).context("invalid plugin approvals"),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(BTreeSet::new()),
        Err(e) => Err(e.into()),
    }
}

pub fn approved(roots: &Roots, identity: &Identity) -> Result<bool> {
    Ok(read(roots)?.contains(identity))
}

pub fn record(roots: &Roots, identities: &[Identity]) -> Result<()> {
    if identities.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(&roots.state)?;
    let writer = File::create(roots.state.join("approvals.lock"))?;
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
    let file = NamedTempFile::new_in(&roots.state)?;
    serde_json::to_writer_pretty(file.as_file(), &grants)?;
    file.as_file().sync_all()?;
    file.persist(roots.state.join("approvals.json"))?;
    File::open(&roots.state)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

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
