//! Fetch into a private bare repository. Never run checkout, hooks, filters or submodules.
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

pub const MAX_TREE: usize = 16 * 1024 * 1024;
const MAX_LISTING: usize = 512 * 1024;
const MAX_DIFF: usize = 64 * 1024;

fn git(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "/bin/false")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.ssh.allow=always",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "fetch.fsckObjects=true",
            "-c",
            "credential.helper=",
        ]);
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        command.env("GIT_SSH_COMMAND", "ssh -oBatchMode=yes");
    }
    command
}

// Don't echo arbitrary remote messages or Git errors (which may contain secrets).
fn output(command: &mut Command, operation: &str, limit: usize) -> Result<Vec<u8>> {
    let mut child = command.spawn().context("starting git")?;
    let mut bytes = vec![];
    let result = child
        .stdout
        .take()
        .unwrap()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() > limit {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    if bytes.len() > limit {
        if operation == "diff" {
            bytes.extend_from_slice(b"\n[diff truncated]");
            return Ok(bytes);
        }
        bail!("git {operation} output too large");
    }
    ensure!(
        status.success() || (operation == "diff" && status.code() == Some(1)),
        "git {operation} failed"
    );
    Ok(bytes)
}

pub fn commit(id: &str) -> bool {
    id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn stage(source: &str, requested: &str, scratch: &Path) -> Result<String> {
    ensure!(
        super::config::git_source(source)? == source,
        "invalid Git source"
    );
    super::config::validate_ref(requested)?;
    let reference = match requested.split_once(':') {
        None if requested == "HEAD" => String::from("HEAD"),
        Some(("branch", name)) => format!("refs/heads/{name}"),
        Some(("tag", name)) => format!("refs/tags/{name}"),
        Some(("commit", id)) if commit(id) => id.to_owned(),
        _ => bail!("invalid Git revision"),
    };
    if reference.starts_with("refs/") {
        output(
            git(scratch).args(["check-ref-format", &reference]),
            "check-ref-format",
            0,
        )?;
    }
    output(
        git(scratch).args(["init", "--bare", "--template=", "-q"]),
        "init",
        0,
    )?;
    output(
        git(scratch).args([
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            "--depth=1",
            "--",
            source,
            &reference,
        ]),
        "fetch",
        8192,
    )
    .with_context(|| format!("fetching {source} {requested}"))?;
    let revision = output(
        git(scratch).args(["rev-parse", "--verify", "FETCH_HEAD^{commit}"]),
        "rev-parse",
        128,
    )?;
    let id = std::str::from_utf8(&revision)?.trim();
    ensure!(commit(id), "invalid resolved commit");
    if let Some(expected) = requested.strip_prefix("commit:") {
        ensure!(
            id.eq_ignore_ascii_case(expected),
            "Git returned a different commit"
        );
    }
    export(scratch, id, &scratch.join("tree"))?;
    Ok(id.to_owned())
}

pub fn export(repo: &Path, id: &str, tree: &Path) -> Result<()> {
    let listing = output(
        git(repo).args(["ls-tree", "-r", "-z", id]),
        "ls-tree",
        MAX_LISTING,
    )?;
    fs::create_dir(tree)?;
    let mut remaining = MAX_TREE;
    for (index, record) in listing
        .split(|b| *b == 0)
        .filter(|r| !r.is_empty())
        .enumerate()
    {
        ensure!(index < 1024, "too many plugin files");
        let (info, name) = std::str::from_utf8(record)?
            .split_once('\t')
            .context("invalid Git entry")?;
        let mut fields = info.split(' ');
        ensure!(
            matches!(fields.next(), Some("100644" | "100755")) && fields.next() == Some("blob"),
            "symlinks and submodules are unsupported"
        );
        let blob = fields
            .next()
            .filter(|id| commit(id))
            .context("invalid blob")?;
        ensure!(
            name.split('/').count() <= 64
                && !name.chars().any(char::is_control)
                && name
                    .split('/')
                    .all(|part| !matches!(part, "" | "." | "..")
                        && !part.eq_ignore_ascii_case(".git")),
            "unsafe Git path"
        );
        let bytes = output(
            git(repo).args(["cat-file", "blob", blob]),
            "cat-file",
            remaining,
        )?;
        remaining -= bytes.len();
        let file = tree.join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(&file, bytes)?;
        fs::File::open(file)?.sync_all()?;
    }
    Ok(())
}

pub fn diff(scratch: &Path, previous: Option<&Path>, candidate: &Path) -> Result<Vec<String>> {
    let empty = scratch.join("empty");
    fs::create_dir(&empty)?;
    let bytes = output(
        git(scratch)
            .args([
                "diff",
                "--no-color",
                "--no-textconv",
                "--no-ext-diff",
                "--no-index",
                "--",
            ])
            .arg(previous.unwrap_or(&empty))
            .arg(candidate),
        "diff",
        MAX_DIFF,
    )?;
    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .take(1000)
        .map(|s| plain(s, 512))
        .collect())
}

pub fn plain(line: &str, limit: usize) -> String {
    line.chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect()
}
