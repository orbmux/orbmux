//! Build beside the requested destination and publish once, without clobbering.
use crate::plugins::config;
use anyhow::{Context, Result, bail, ensure};
use std::{fs, io::ErrorKind, path::Path};

struct Names<'a> {
    project: &'a str,
    module: String,
    command: String,
}

impl<'a> Names<'a> {
    fn new(project: &'a str) -> Result<Self> {
        let stem = project.strip_suffix(".orbmux").unwrap_or(project);
        let valid_stem = stem.starts_with(|c: char| c.is_ascii_alphabetic())
            && stem
                .split(['-', '_'])
                .all(|word| !word.is_empty() && word.bytes().all(|c| c.is_ascii_alphanumeric()));
        ensure!(
            valid_stem && config::valid_plugin_name(project),
            "invalid plugin name · try my-board"
        );
        let module = stem.replace('-', "_");
        let mut command = String::new();
        for word in module.split('_') {
            command.push((word.as_bytes()[0] as char).to_ascii_uppercase());
            command.push_str(&word[1..]);
        }
        config::command(&command).context("choose a different plugin name")?;
        Ok(Self {
            project,
            module,
            command,
        })
    }

    fn render(&self, template: &str) -> String {
        template
            .replace("{{name}}", self.project)
            .replace("{{module}}", &self.module)
            .replace("{{command}}", &self.command)
    }
}

pub(super) fn create(path: &Path) -> Result<()> {
    let names = Names::new(
        path.file_name()
            .and_then(|n| n.to_str())
            .context("expected a plugin name · try my-board")?,
    )?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dest = parent
        .canonicalize()
        .with_context(|| format!("open parent directory {}", parent.display()))?
        .join(names.project);
    let dir = dest
        .to_str()
        .filter(|s| !s.contains(char::is_control))
        .context("expected a UTF-8 path without control characters")?;
    // Quote the path last, so punctuation or template markers in the parent
    // directory are data in the generated Lua snippet.
    let setup = names
        .render(include_str!("../templates/setup.lua"))
        .replace("{{dir}}", &serde_json::to_string(dir)?);
    publish(&dest, |temp| {
        fs::create_dir(temp.join("plugin"))?;
        let module = temp.join("lua").join(&names.module);
        fs::create_dir_all(&module)?;
        fs::write(
            temp.join("plugin").join(format!("{}.lua", names.module)),
            names.render(include_str!("../templates/plugin.lua")),
        )?;
        fs::write(
            module.join("init.lua"),
            names.render(include_str!("../templates/module.lua")),
        )?;
        fs::write(
            temp.join("fixture.json"),
            include_str!("../templates/fixture.json"),
        )?;
        fs::write(temp.join("setup.lua"), setup)?;
        fs::write(
            temp.join("README.md"),
            names.render(include_str!("../templates/README.md")),
        )?;
        Ok(())
    })?;
    println!("Created :{} · see {dir}/README.md", names.command);
    Ok(())
}

fn publish(dest: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    match dest.symlink_metadata() {
        Ok(_) => bail!("{} already exists · choose a new directory", dest.display()),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e).context("checking plugin destination"),
    }
    let temp = tempfile::Builder::new()
        .prefix(".orbmux-new-")
        .tempdir_in(dest.parent().context("missing parent directory")?)?;
    write(temp.path()).context("writing plugin templates")?;
    publish_exclusive(temp.path(), dest)
        .with_context(|| format!("cannot create {} · choose a new directory", dest.display()))?;
    // The staging name no longer belongs to us after a successful rename.
    let _ = temp.keep();
    Ok(())
}

#[cfg(any(
    target_os = "linux",
    target_vendor = "apple",
    target_os = "android",
    target_os = "redox"
))]
fn publish_exclusive(from: &Path, to: &Path) -> Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?;
    Ok(())
}

#[cfg(not(any(
    target_os = "linux",
    target_vendor = "apple",
    target_os = "android",
    target_os = "redox"
)))]
fn publish_exclusive(_from: &Path, _to: &Path) -> Result<()> {
    bail!("exclusive directory rename is unavailable on this platform")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn project_suffix_stays_out_of_module_and_command_names() -> Result<()> {
        let names = Names::new("my-board_2.orbmux")?;
        assert_eq!(names.project, "my-board_2.orbmux");
        assert_eq!(names.module, "my_board_2");
        assert_eq!(names.command, "MyBoard2");
        assert!(Names::new("plug.orbmux").is_err());
        Ok(())
    }

    #[test]
    fn concurrent_creators_keep_their_own_destination() -> Result<()> {
        for kind in ["directory", "file", "dangling link"] {
            let home = tempfile::tempdir()?;
            let destination = home.path().join("my-board");
            let result = publish(&destination, |temp| {
                fs::write(temp.join("candidate"), "prepared")?;
                match kind {
                    "directory" => fs::create_dir(&destination)?,
                    "file" => fs::write(&destination, "other")?,
                    _ => symlink("missing", &destination)?,
                }
                Ok(())
            });
            assert!(result.is_err(), "{kind} overwritten");
            assert_eq!(fs::read_dir(home.path())?.count(), 1);
            match kind {
                "directory" => assert_eq!(fs::read_dir(&destination)?.count(), 0),
                "file" => assert_eq!(fs::read_to_string(&destination)?, "other"),
                _ => assert_eq!(fs::read_link(&destination)?, Path::new("missing")),
            }
        }
        Ok(())
    }

    #[test]
    fn failed_write_leaves_neither_a_partial_checkout_nor_a_staging_directory() -> Result<()> {
        let home = tempfile::tempdir()?;
        let destination = home.path().join("my-board");
        let result = publish(&destination, |temp| {
            let first = temp.join("plugin");
            fs::create_dir(&first)?;
            fs::write(first.join("example.lua"), "partial")?;
            fs::write(first, "cannot replace a directory")?;
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(fs::read_dir(home.path())?.count(), 0);
        Ok(())
    }
}
