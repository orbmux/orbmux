//! An open directory handle pins a snapshot, including dormant lazy triggers.
use super::{
    paths::Roots,
    store::{self, Entry, Lock},
};
use anyhow::Result;
use std::{collections::BTreeMap, fs::File, os::unix::fs::MetadataExt, path::PathBuf, sync::Arc};

#[derive(Clone, Debug, Default)]
pub struct Leases(BTreeMap<PathBuf, Arc<File>>);

impl Leases {
    pub fn contains(&self, roots: &Roots, entry: &Entry) -> bool {
        let path = store::directory(roots, entry);
        let Some(file) = self.0.get(&path) else {
            return false;
        };
        match (file.metadata(), path.symlink_metadata()) {
            (Ok(held), Ok(current)) => held.ino() == current.ino() && held.dev() == current.dev(),
            _ => false,
        }
    }
}

/// The caller must hold the shared store lock until the complete generation
/// has been pinned. An absent snapshot can never be loaded by this generation.
pub fn hold<'a>(roots: &Roots, locks: impl IntoIterator<Item = &'a Lock>) -> Result<Leases> {
    let mut shared = BTreeMap::new();
    for entry in locks.into_iter().flat_map(Lock::snapshots) {
        let path = store::directory(roots, entry);
        if !shared.contains_key(&path)
            && path
                .parent()
                .unwrap()
                .symlink_metadata()
                .is_ok_and(|m| m.is_dir())
            && path.symlink_metadata().is_ok_and(|m| m.is_dir())
        {
            let directory = File::open(&path)?;
            directory.lock_shared()?;
            shared.insert(path, Arc::new(directory));
        }
    }
    Ok(Leases(shared))
}
