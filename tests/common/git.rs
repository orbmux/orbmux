use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

/// An isolated Git upload-pack endpoint. The fixture never contacts a network.
pub struct Repo(tempfile::TempDir);

impl Repo {
    pub fn new() -> Self {
        let repo = Self(tempfile::tempdir().unwrap());
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.email", "author@example.invalid"]);
        repo.git(&["config", "user.name", "Author"]);
        let ssh = repo.path().join(".git/ssh");
        fs::write(
            &ssh,
            r#"#!/bin/sh
set -eu
for arg; do last="$arg"; done
case "$last" in
    "git-upload-pack '/alice/"* | "git-upload-pack '/bob/"*)
        exec git upload-pack "$(dirname "$0")" ;;
    *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
        repo
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    pub fn source(&self) -> &str {
        "ssh://git@fixture/alice/waiting.orbmux"
    }

    pub fn ssh_command(&self) -> String {
        self.path().join(".git/ssh").display().to_string()
    }

    pub fn env(&self, command: &mut Command) {
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_ALLOW_PROTOCOL", "ssh")
            .env("GIT_SSH_VARIANT", "ssh")
            .env("GIT_SSH_COMMAND", self.ssh_command())
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "url.ssh://git@fixture/.insteadOf")
            .env("GIT_CONFIG_VALUE_0", "https://github.com/");
    }

    pub fn command(&self) -> Command {
        let mut cmd = Command::new("git");
        cmd.env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", self.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .current_dir(self.path());
        cmd
    }

    pub fn git(&self, args: &[&str]) -> String {
        let output = self.command().args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().into()
    }

    pub fn commit(&self, file: &str, contents: &str) -> String {
        let path = self.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        self.git(&["add", "--", file]);
        self.git(&["commit", "-qm", "publish"]);
        self.git(&["rev-parse", "HEAD"])
    }
}
