//! A queued job may outlive local consent, even without a configuration
//! reload. Check the publishers of the running generation, never a candidate.
use super::{BTreeSet, Identity, Worker, store, trust};
use anyhow::{Result, ensure};

impl Worker {
    pub(super) fn changing_distribution(&self, disk: &store::Lock) -> bool {
        self.info.generation > 0
            && self.info.lock != *disk
            && (!self.info.lock.distributions.is_empty() || !disk.distributions.is_empty())
    }

    // A shell update belongs to every client. Report the two sides of the
    // first changed pin without changing the lock on behalf of this client.
    pub(super) fn update_recovery(&self) -> Option<String> {
        let disk = store::read(&self.roots).ok()?;
        if !self.changing_distribution(&disk) {
            return None;
        }
        let live = &self.info.lock;
        for (old, new) in [
            (&live.distributions, &disk.distributions),
            (&live.plugins, &disk.plugins),
        ] {
            for name in old.keys().chain(new.keys()) {
                let active = old.get(name);
                let selected = new.get(name);
                if active != selected {
                    let short = |entry: Option<&store::Entry>| {
                        entry
                            .map(|e| e.commit[..8].to_owned())
                            .unwrap_or_else(|| "none".into())
                    };
                    return Some(format!(
                        "Active {} · disk {} · :Plug rollback",
                        short(active),
                        short(selected)
                    ));
                }
            }
        }
        None
    }

    fn approved_callback(&self, name: &str, approvals: &BTreeSet<Identity>) -> bool {
        self.instances
            .entries
            .get(name)
            .is_some_and(|entry| entry.storage.approved_by(approvals))
    }

    pub(super) fn check_routing_grant(&self, name: &str) -> Result<()> {
        if !self.info.graph.reviewed.is_empty() {
            ensure!(
                self.approved_callback(name, &trust::read(&self.roots)?),
                "routing approval revoked"
            );
        }
        Ok(())
    }

    pub(super) fn retire_distribution_callbacks(&mut self) {
        if self.info.graph.reviewed.is_empty() {
            return;
        }
        let approvals = trust::read(&self.roots).unwrap_or_default();
        let mut retired = BTreeSet::new();
        for node in &self.info.graph.nodes {
            if self.instances.entries.contains_key(&node.name)
                && (!self.approved_callback(&node.name, &approvals)
                    || node.dependencies.iter().any(|id| retired.contains(id)))
            {
                retired.insert(node.name.clone());
            }
        }
        if retired.is_empty() {
            return;
        }
        for name in &retired {
            if let Some(handle) = self.info.previews.get(name) {
                handle.retire();
            }
            self.instances.entries.remove(name);
            self.info
                .diagnostics
                .push(format!("{name} approval revoked · :Plug install"));
        }
        if self
            .info
            .connections
            .as_ref()
            .is_some_and(|links| retired.contains(&links.script))
        {
            self.info.connections = None;
        }
        if let Some(scope) = self.scope.take() {
            scope.cancel();
        }
        self.remove_retired(false);
        self.retire_changed(&retired);
        self.announce();
    }
}
