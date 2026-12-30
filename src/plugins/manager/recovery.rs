//! An exact operation uses one lock for both distribution expansion and Git
//! selection. Personal Lua still supplies the declarations and requirements.
use super::{Action, BTreeSet, Plan, Result, Source, ensure, explain};
use anyhow::Context;

impl Plan {
    pub(super) fn recovering(&self) -> bool {
        matches!(self.action, Action::Restore | Action::Rollback)
    }

    pub(super) fn prepare_recovery(&mut self, names: &BTreeSet<String>) -> Result<()> {
        let target = self.rollback.as_ref().unwrap_or(&self.old);
        ensure!(
            self.next.distributions == target.distributions
                && target.distributions.keys().eq(self.graph.reviewed.keys()),
            "distribution lock mismatch · compare init.lua and its imports with the selected lock"
        );
        // Validate every active requirement before contacting any plugin server.
        // Old inactive pins can remain in a lock, but never authorize a fetch.
        for node in &self.graph.nodes {
            let name = &node.name;
            if !names.contains(name) || !node.enabled {
                continue;
            }
            let at = |field: &str| {
                self.graph
                    .origins
                    .get(name)
                    .and_then(|origin| origin.children.get(field))
                    .and_then(|origin| origin.winner.as_deref())
                    .map(explain::location)
                    .unwrap_or_else(|| node.origin.display().to_string())
            };
            let entry = target.plugins.get(name);
            let Source::Git(url) = &node.source else {
                ensure!(
                    entry.is_none(),
                    "{name} source mismatch in {} · remove the local replacement or use install",
                    at("source")
                );
                continue;
            };
            let entry = entry.with_context(|| {
                format!(
                    "missing lock entry for {name} in {} · check the declaration or use install",
                    at("source")
                )
            })?;
            ensure!(
                entry.source == *url,
                "{name} source mismatch in {} · select {} or use install",
                at("source"),
                entry.source
            );
            ensure!(
                entry.requested == node.requested,
                "{name} requested ref mismatch in {} · select {} or use install",
                at("requested"),
                entry.requested
            );
            if self.rollback.is_some()
                && node.pin
                && self
                    .old
                    .plugins
                    .get(name)
                    .is_some_and(|active| active != entry)
            {
                anyhow::bail!(
                    "{name} pinned in {} · remove the pin to roll back",
                    at("pin")
                );
            }
            let independent = target.independent.contains(name);
            if independent || self.old.independent.contains(name) {
                let mode = if independent { "independent" } else { "follow" };
                self.lines
                    .push(format!("  {name} · restore {mode} tracking"));
            }
            if self.name.is_some() {
                self.next.plugins.insert(name.clone(), entry.clone());
                self.next.set_independent(name, independent);
            }
        }
        if self.name.is_none() {
            for (name, entry) in &target.plugins {
                if !names.contains(name) || !self.graph.get(name).is_some_and(|node| node.enabled) {
                    let mode = if target.independent.contains(name) {
                        "independent"
                    } else {
                        "follow"
                    };
                    self.lines.push(format!(
                        "{name} · inactive lock entry · {} {} {} · {mode} · no fetch or grant",
                        entry.source, entry.requested, entry.commit
                    ));
                    if let Some(old) = self.old.plugins.get(name).filter(|old| *old != entry) {
                        self.lines.push(format!(
                            "  From {} {} {}",
                            old.source, old.requested, old.commit
                        ));
                    }
                }
            }
            for (name, entry) in &self.old.plugins {
                if !target.plugins.contains_key(name) {
                    self.lines.push(format!("Remove {name} {}", entry.commit));
                }
            }
            self.next.clone_from(target);
        }
        Ok(())
    }
}
