use crate::tmux::handoff::Origin;
use anyhow::{Context, Result, ensure};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{
    env,
    fmt::Write,
    fs, io,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, ExitStatus},
};

const DIVIDER: &str = "--- Write your prompt below this line ---";

pub(super) fn shortcut(key: KeyEvent) -> bool {
    key.code == KeyCode::Char('g') && key.modifiers == KeyModifiers::CONTROL
}

pub(super) struct Prompt<'a> {
    pub draft: &'a mut String,
    pub previous: Option<&'a str>,
    pub question: Option<&'a str>,
}

impl Prompt<'_> {
    pub fn edit(self, origin: Option<&Origin>) -> Result<()> {
        // Editors can replace the file on save and leave backups alongside it.
        let directory = tempfile::Builder::new()
            .prefix("orbmux-prompt-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .context("creating the prompt directory")?;
        let path = directory.path().join("prompt.md");
        let mut document = String::new();
        for (heading, text) in [
            ("Previous agent message", self.previous),
            ("Question", self.question),
        ] {
            if let Some(text) = text {
                writeln!(document, "{heading}")?;
                for line in text.lines() {
                    writeln!(document, "> {line}")?;
                }
                document.push('\n');
            }
        }
        if !document.is_empty() {
            writeln!(document, "{DIVIDER}")?;
        }
        let draft_line = document.lines().count() + 1;
        writeln!(document, "{}", self.draft)?;
        fs::write(&path, document).context("writing the prompt file")?;
        run_editor(&path, draft_line, origin)?;

        let saved = fs::read_to_string(path).context("reading the edited prompt")?;
        let mut lines = saved.lines();
        if draft_line > 1 {
            ensure!(
                lines.any(|line| line == DIVIDER),
                "The prompt divider was removed. Your original draft was kept."
            );
        }
        // Editors may add a final line terminator. Keep intentional blank lines.
        *self.draft = lines.collect::<Vec<_>>().join("\n");
        Ok(())
    }
}

fn run_editor(path: &Path, draft_line: usize, origin: Option<&Origin>) -> Result<()> {
    let status = configured(origin, |program, args| {
        launch(program, args, path, draft_line)
    })?;
    ensure!(
        status.success(),
        "Editor exited with {status}. Your original draft was kept."
    );
    Ok(())
}

/// Source navigation never passes through the temporary prompt document.
pub(super) fn open_source(path: &Path, line: usize, origin: Option<&Origin>) -> Result<()> {
    ensure!(path.is_absolute() && line > 0, "Invalid source location");
    let status = configured(origin, |program, args| {
        let mut command = Command::new(program);
        command.args(args);
        let name = Path::new(program).file_name().and_then(|n| n.to_str());
        match name {
            Some("code" | "code-insiders" | "codium") => {
                command
                    .arg("--goto")
                    .arg(format!("{}:{line}", path.display()));
            }
            Some("subl" | "sublime_text") => {
                command.arg(format!("{}:{line}", path.display()));
            }
            _ => {
                command.arg(format!("+{line}")).arg(path);
            }
        }
        command.status()
    })?;
    ensure!(status.success(), "Editor exited with {status}");
    Ok(())
}

fn configured(
    origin: Option<&Origin>,
    mut start: impl FnMut(&str, &[String]) -> io::Result<ExitStatus>,
) -> Result<ExitStatus> {
    let setting = ["EDITOR", "VISUAL"]
        .iter()
        .filter_map(|name| env::var(name).ok())
        .find(|value| !value.trim().is_empty())
        .or_else(|| origin.and_then(Origin::editor));
    if let Some(setting) = setting {
        let words = shlex::split(&setting).context("invalid quoting in editor command")?;
        let (program, args) = words.split_first().context("empty editor command")?;
        start(program, args).with_context(|| format!("could not open editor {program}"))
    } else {
        default_editor(|program| start(program, &[]))
    }
}

fn default_editor(mut start: impl FnMut(&str) -> io::Result<ExitStatus>) -> Result<ExitStatus> {
    for program in ["vi", "vim", "nvim", "nano"] {
        match start(program) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            result => return result.with_context(|| format!("could not open editor {program}")),
        }
    }
    anyhow::bail!("No editor found. Set EDITOR or VISUAL before starting Orbmux.")
}

fn launch(
    program: &str,
    args: &[String],
    path: &Path,
    draft_line: usize,
) -> io::Result<ExitStatus> {
    let mut command = Command::new(program);
    command.args(args);
    let name = Path::new(program).file_name().and_then(|n| n.to_str());
    if draft_line > 1
        && matches!(
            name,
            Some("vi" | "vim" | "nvim" | "nano" | "emacs" | "emacsclient")
        )
    {
        command.arg(format!("+{draft_line}"));
    }
    command.arg(path).status()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn missing_vi_tries_vim_and_stops_even_on_unsuccessful_exit() {
        let mut attempts = Vec::new();
        let status = default_editor(|program| {
            attempts.push(program.to_owned());
            match program {
                "vi" => Err(io::ErrorKind::NotFound.into()),
                "vim" => Ok(ExitStatus::from_raw(1 << 8)),
                _ => panic!("unexpected editor {program}"),
            }
        })
        .unwrap();
        assert_eq!(attempts, ["vi", "vim"]);
        assert_eq!(status.code(), Some(1));
    }
}
