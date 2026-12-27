//! A queued job may outlive local consent, even without a configuration
//! reload. Check the publishers of the running generation, never a candidate.
use super::{BTreeSet, Identity, Worker, trust};
use anyhow::{Result, ensure};

impl Worker {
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
