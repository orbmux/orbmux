//! Resolve a registration only against the sources that the VM actually loaded.
use super::{Worker, source::Origin};
use anyhow::{Context, Result, bail, ensure};
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub struct Location {
    pub label: String,
    owner: String,
    generation: u64,
    instance: usize,
    line: usize,
    path: PathBuf,
}

impl Worker {
    pub(super) fn location(&self, owner: &str, registration: Option<&str>) -> Option<Location> {
        let label = registration?;
        let (file, number) = label.rsplit_once(':')?;
        let path = Path::new(file);
        if label.contains(char::is_control)
            || !(path.starts_with("plugin") || path.starts_with("lua"))
            || !path.extension().is_some_and(|ext| ext == "lua")
            || !number.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let line = number.parse::<usize>().ok().filter(|n| *n != 0)?;
        let plugin = self.callbacks(owner).ok()?.plugin;
        Some(Location {
            label: label.to_owned(),
            owner: owner.to_owned(),
            generation: self.info.generation,
            instance: plugin.order,
            path: path.into(),
            line,
        })
    }

    pub(super) fn verify_location(&self, location: &Location) -> Result<(PathBuf, usize)> {
        // Never surface a profile error, a Lua traceback, or an arbitrary
        // filesystem path as the response to an editor jump.
        match self.checked_source(location) {
            Ok(Some(path)) => Ok((path, location.line)),
            Ok(None) => bail!("Source unavailable · use a local checkout and run :Inspect"),
            Err(_) => bail!("Source unavailable or changed · reload and run :Inspect again"),
        }
    }

    fn checked_source(&self, location: &Location) -> Result<Option<PathBuf>> {
        ensure!(
            !self.instances.playground_only(),
            "no editor in the playground"
        );
        ensure!(
            location.generation == self.info.generation,
            "stale registry"
        );
        let plugin = self.callbacks(&location.owner)?.plugin;
        ensure!(location.instance == plugin.order, "stale registration");
        let origin = Origin::lookup(&plugin.lua, &location.path).context("unknown source")?;
        if origin.immutable {
            return Ok(None);
        }
        let approved = self.instances.reviewed_roots(
            &self.roots,
            &self.info,
            &self.leases,
            [location.owner.clone()].into(),
        )?;
        ensure!(
            approved.values().any(|entry| entry.path == origin.root),
            "unapproved source"
        );
        origin.verify(&location.path, location.line).map(Some)
    }
}
