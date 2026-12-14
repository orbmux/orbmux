//! Portable lockfiles name exact Git objects. Paths and trust remain machine-local.
use super::{config, git, paths::Roots};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::ErrorKind,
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

fn directory(roots: &Roots, entry: &Entry) -> PathBuf {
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
    Ok(tree)
}
