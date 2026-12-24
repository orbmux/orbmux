//! Per-client watches. Source reads and approval checks stay on the worker.
use super::*;
use std::time::Instant;

type Version = [u8; 32];

#[derive(Debug)]
pub(super) struct Superseded;

impl std::fmt::Display for Superseded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("watch changed during reload")
    }
}

struct Watch {
    last: Version,
    pending: Option<(Version, Instant)>,
}

impl Watch {
    fn new(last: Version) -> Self {
        Self {
            last,
            pending: None,
        }
    }

    fn observe(&mut self, now: Instant, version: Version) -> Option<Version> {
        if self.last == version {
            self.pending = None;
        } else if let Some((previous, since)) = self.pending
            && previous == version
        {
            if now.duration_since(since) >= Duration::from_millis(200) {
                return Some(version);
            }
        } else {
            self.pending = Some((version, now));
        }
        None
    }

    fn consumed(&mut self, version: Version) {
        *self = Self::new(version);
    }
}

#[derive(Default)]
pub(super) struct Watches {
    active: BTreeMap<String, Watch>,
    overrides: BTreeMap<String, bool>,
}

impl Worker {
    pub(super) fn watch_consumed(&mut self, name: &str, version: Version) {
        if let Some(watch) = self.dev.active.get_mut(name) {
            watch.consumed(version);
        }
    }

    pub(super) fn watch_pending(&self, name: &str, version: Version) -> bool {
        self.dev
            .active
            .get(name)
            .and_then(|watch| watch.pending)
            .is_some_and(|(v, _)| v == version)
    }

    fn start_watch(&mut self, name: &str) -> Result<()> {
        ensure!(!self.clean, "Clean mode · user Lua disabled");
        let entry = self
            .instances
            .entries
            .get(name)
            .context("watch needs an approved local directory · check :Plug health")?;
        let (_, hash) = entry.watched_source(&self.roots)?;
        self.dev
            .active
            .entry(name.to_owned())
            .or_insert_with(|| Watch::new(hash));
        self.info.watching.insert(name.to_owned());
        self.info
            .diagnostics
            .retain(|d| !d.starts_with(&format!("Watch stopped · {name} · ")));
        Ok(())
    }

    fn stop_watch(&mut self, name: &str, error: anyhow::Error) -> String {
        self.retire_console(name);
        self.dev.active.remove(name);
        self.info.watching.remove(name);
        let message = plain(&format!(
            "Watch stopped · {name} · {error:#} · check :Plug health"
        ));
        self.info.diagnostics.push(message.clone());
        message
    }

    pub(super) fn configure_watches(&mut self) {
        self.dev.active.clear();
        let requested: Vec<_> = self
            .info
            .graph
            .nodes
            .iter()
            .filter(|node| {
                node.enabled
                    && self
                        .dev
                        .overrides
                        .get(&node.name)
                        .copied()
                        .unwrap_or(node.dev)
            })
            .map(|node| node.name.clone())
            .collect();
        for name in requested {
            if let Err(error) = self.start_watch(&name) {
                self.stop_watch(&name, error);
            }
        }
    }

    pub(super) fn toggle_watch(&mut self, name: String, enabled: bool) -> Result<()> {
        let node = self
            .info
            .graph
            .get(&name)
            .context("unknown plugin · check :Plug health")?;
        ensure!(
            matches!(node.source, Source::Local(_)),
            "watch needs an approved local directory"
        );
        let notice = if enabled {
            self.start_watch(&name)?;
            format!("Watching · {name}")
        } else {
            self.dev.active.remove(&name);
            self.info.watching.remove(&name);
            if self.retire_console(&name) {
                format!("Watch off · {name} · debug instance retired · run :Plug reload")
            } else {
                format!("Watch off · {name}")
            }
        };
        self.dev.overrides.insert(name, enabled);
        self.announce();
        let _ = self.tx.send(Reply::Dev(None, Some(notice)));
        Ok(())
    }

    pub(super) fn poll_dev(&mut self, now: Instant) {
        let mut stable = BTreeMap::new();
        let mut errors = Vec::new();
        for (name, watch) in &mut self.dev.active {
            let result = self
                .instances
                .entries
                .get(name)
                .context("plugin unloaded")
                .and_then(|entry| entry.watched_source(&self.roots));
            match result {
                Ok((_, hash)) => {
                    if let Some(version) = watch.observe(now, hash) {
                        stable.insert(name.clone(), version);
                    }
                }
                Err(error) => errors.push((name.clone(), error)),
            }
        }
        if !errors.is_empty() {
            let revoked = self.revoke_invalid();
            self.retire_changed(&revoked);
            let notices: Vec<_> = errors
                .into_iter()
                .map(|(name, error)| self.stop_watch(&name, error))
                .collect();
            self.announce();
            for message in notices {
                let _ = self.tx.send(Reply::Dev(None, Some(message)));
            }
        }
        // A library reload also activates its consumers. Wait for the whole
        // group to settle and let that one reload consume all their edits.
        let mut covered = BTreeSet::new();
        let mut ready = None;
        for node in &self.info.graph.nodes {
            let name = &node.name;
            if covered.contains(name)
                || !self
                    .dev
                    .active
                    .get(name)
                    .is_some_and(|w| w.pending.is_some())
            {
                continue;
            }
            let group = self.info.graph.affected_by(name);
            if let Some(&version) = stable.get(name)
                && group.iter().all(|member| {
                    stable.contains_key(member)
                        || self
                            .dev
                            .active
                            .get(member)
                            .is_none_or(|w| w.pending.is_none())
                })
            {
                ready = Some((name.clone(), version));
                break;
            }
            covered.extend(group);
        }
        let _ = self.tx.send(Reply::Dev(ready, None));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn only_a_stable_edit_is_eligible_and_a_failed_version_does_not_repeat() {
        let start = Instant::now();
        let mut watch = Watch::new([0; 32]);
        let later = |ms| start + Duration::from_millis(ms);
        for offset in 0..=8 {
            assert_eq!(watch.observe(later(35 * offset), [offset as u8; 32]), None);
        }
        assert_eq!(watch.observe(later(281), [8; 32]), None);
        assert_eq!(watch.observe(later(580), [8; 32]), Some([8; 32]));
        watch.consumed([8; 32]);
        assert_eq!(watch.observe(later(900), [8; 32]), None);
        assert_eq!(watch.observe(later(1000), [9; 32]), None);
        assert_eq!(watch.observe(later(1010), [8; 32]), None);
        assert_eq!(watch.observe(later(1500), [8; 32]), None);
    }
}
