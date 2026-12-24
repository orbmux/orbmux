//! Editors send an opaque checkout identity. Branches and revisions can
//! change in place without invalidating the user's binding.
use super::{Failure, Result};
use crate::worktrees::git;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::ErrorKind,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    time::UNIX_EPOCH,
};

pub(super) fn key(path: &Path) -> Result<String> {
    identity(path).ok_or(Failure::Usage("Choose a directory in a Git checkout"))
}

fn identity(path: &Path) -> Option<String> {
    let path = path.canonicalize().ok()?;
    // Git can walk past a broken .git directory and report its parent.
    // Require the closest marker to agree with Git's actual working tree.
    let root = path.ancestors().find(|dir| {
        !matches!(dir.join(".git").symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound)
    })?;
    let marker = root.join(".git");
    let meta = marker.symlink_metadata().ok()?;
    if !(meta.is_dir() || meta.is_file())
        || git::reuse(&path).ok()?.root.canonicalize().ok()? != root
    {
        return None;
    }

    let mut hash = Sha256::new();
    hash.update(b"orbmux.checkout.v1\0");
    hash.update(root.as_os_str().as_bytes());
    hash.update([0]);
    // Birth time protects against inode reuse on filesystems that provide it.
    for metadata in [root.metadata().ok()?, meta] {
        hash.update(metadata.dev().to_be_bytes());
        hash.update(metadata.ino().to_be_bytes());
        let birth = metadata
            .created()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .unwrap_or_default();
        hash.update(birth.as_nanos().to_be_bytes());
        if metadata.is_file() {
            // A linked worktree's .git file can be retargeted in place.
            hash.update(fs::read(&marker).ok()?);
        }
    }
    Some(format!("{:x}", hash.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink, process::Command};

    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgSign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?} {:?}", output.stderr);
    }

    #[test]
    fn aliases_nested_directories_and_branch_changes_share_a_key() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("project with spaces");
        git(tmp.path(), &["init", "--template=", "project with spaces"]);
        let original = key(&root).ok().unwrap();
        assert_eq!(original.len(), 64);
        assert!(
            original
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        git(&root, &["symbolic-ref", "HEAD", "refs/heads/another"]);
        fs::create_dir(root.join("src")).unwrap();
        let alias = tmp.path().join("alias");
        symlink(&root, &alias).unwrap();
        assert_eq!(key(&alias.join("src")).ok().unwrap(), original);
    }

    #[test]
    fn linked_worktrees_and_replacements_have_independent_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        git(tmp.path(), &["init", "--template=", "repo"]);
        git(&root, &["commit", "--allow-empty", "-m", "first"]);
        git(&root, &["worktree", "add", "--detach", "../linked"]);
        let original = key(&root).ok().unwrap();
        assert_ne!(key(&tmp.path().join("linked")).ok().unwrap(), original);
        fs::rename(root.join(".git"), tmp.path().join("old.git")).unwrap();
        git(tmp.path(), &["init", "--template=", "repo"]);
        assert_ne!(key(&root).ok().unwrap(), original);
    }

    #[test]
    fn broken_nested_checkout_cannot_fall_back_to_its_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path();
        git(path, &["init", "--template=", "--bare", "bare"]);
        git(path, &["init", "--template=", "parent"]);
        fs::create_dir_all(path.join("parent/nested/.git")).unwrap();
        for name in [".", "missing", "bare", "parent/.git", "parent/nested"] {
            assert!(
                matches!(key(&path.join(name)), Err(Failure::Usage(_))),
                "{name}"
            );
        }
    }
}
