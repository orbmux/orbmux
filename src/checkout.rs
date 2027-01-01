//! Git checkout discovery for the operator and execution hosts.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkout {
    pub root: PathBuf,
    pub branch: Option<String>,
}

/// Find the containing working tree. A directory outside a checkout (including
/// a bare repository) has no checkout. An inaccessible or broken repo is an error.
pub fn discover(directory: &Path) -> Result<Option<Checkout>> {
    let top = git(directory)
        .args(["rev-parse", "--show-toplevel"])
        .output();
    if top
        .as_ref()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        && directory.is_dir()
    {
        // A plain project can still run its worker on a host without Git.
        // A worktree marker requires Git to resolve it, including a linked tree.
        let path = directory.canonicalize()?;
        if path
            .ancestors()
            .all(|parent| match parent.join(".git").read_dir() {
                Ok(mut entries) => entries.next().is_none(),
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            })
        {
            return Ok(None);
        }
    }
    let top =
        top.with_context(|| format!("discovering a Git checkout in {}", directory.display()))?;
    if !top.status.success()
        && (top.stderr.starts_with(b"fatal: not a git repository (")
            || top
                .stderr
                .starts_with(b"fatal: this operation must be run in a work tree"))
    {
        return Ok(None);
    }
    let bytes = checked(top)?;
    // Git writes the raw path followed by one LF. Whitespace can belong to the name.
    let root = PathBuf::from(OsStr::from_bytes(
        bytes.strip_suffix(b"\n").unwrap_or(&bytes),
    ));
    let head = git(&root)
        .args(["symbolic-ref", "--quiet", "HEAD"])
        .output()?;
    let branch = if head.status.code() == Some(1) {
        None // Detached HEAD.
    } else {
        let name = String::from_utf8(checked(head)?).context("branch name is not UTF-8")?;
        Some(
            name.trim_end_matches('\n')
                .strip_prefix("refs/heads/")
                .context("HEAD does not name a local branch")?
                .to_owned(),
        )
    };
    Ok(Some(Checkout { root, branch }))
}

/// Select an existing working tree, including its index and local edits.
pub fn reuse(directory: &Path) -> Result<Checkout> {
    discover(directory)?
        .with_context(|| format!("no Git checkout contains {}", directory.display()))
}

pub fn git(directory: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(directory)
        .arg("--no-replace-objects")
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    // The supplied directory selects the repository, including when invoked from a Git hook.
    for name in [
        "GIT_DIR",
        "GIT_COMMON_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        cmd.env_remove(name);
    }
    cmd
}

pub fn checked(output: Output) -> Result<Vec<u8>> {
    ensure!(
        output.status.success(),
        "git exited with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr).trim_end()
    );
    Ok(output.stdout)
}
