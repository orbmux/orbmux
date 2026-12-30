//! A tracking choice belongs to the recipient and never declares a plugin.
use super::{Action, BTreeSet, Node, Plan, Result, Roots, Source, ensure, store};

pub(super) fn tracks(node: &Node) -> bool {
    !node.pin && (node.requested == "HEAD" || node.requested.starts_with("branch:"))
}

impl Plan {
    // Set the candidate mode once, before the dependency walk can pause for
    // consent. A mode-only change goes through the same review as a new tree.
    pub(super) fn prepare_tracking(
        &mut self,
        roots: &Roots,
        names: &BTreeSet<String>,
    ) -> Result<bool> {
        let Some(name) = self.name.as_deref() else {
            return Ok(true);
        };
        if !matches!(self.action, Action::Update | Action::Follow) {
            return Ok(true);
        }
        let node = self.graph.get(name).expect("selected name");
        let follow = self.action == Action::Follow;
        let Source::Git(url) = &node.source else {
            ensure!(!follow, "{name} is not a Git plugin");
            return Ok(true);
        };
        ensure!(
            node.enabled && node.error.is_none(),
            "{name} is disabled or blocked"
        );
        let independent = self.old.independent.contains(name);
        let distributed = self.graph.distributions.contains_key(name);
        ensure!(
            !follow || independent || distributed,
            "{name} has no distribution or independent selection"
        );
        if !tracks(node) {
            let rule = if node.pin { "pin = true" } else { "fixed ref" };
            let field = if node.pin { "pin" } else { "requested" };
            let file = self
                .graph
                .origins
                .get(name)
                .and_then(|history| history.children.get(field))
                .and_then(|field| field.winner.as_deref())
                .map(super::explain::location)
                .unwrap_or_else(|| node.origin.display().to_string());
            self.lines.push(format!(
                "{name} · {rule} in {file} · change this declaration to track a branch"
            ));
            return Ok(false);
        }
        let Some(entry) = self.old.plugins.get(name).filter(|e| {
            e.source == *url && e.requested == node.requested && store::directory(roots, e).is_dir()
        }) else {
            self.lines.push(format!(
                "{name} · missing or changed declaration · use install first"
            ));
            return Ok(false);
        };
        self.discovery.allow_installed(
            &self.graph,
            &self.old,
            self.approvals.as_ref().expect("update checks grants"),
        );
        if follow {
            let reason = match self.graph.recommendations.get(name) {
                Some(advice) if advice.commit != entry.commit => {
                    "distribution recommendation · possible downgrade"
                }
                Some(_) => "distribution recommendation",
                None => "declared ref · no current recommendation",
            };
            self.lines.push(format!("{name} · follow {reason}"));
        } else if distributed || independent {
            self.lines.push(format!(
                "{name} · track independent upstream until :Plug follow {name}"
            ));
        }
        self.next
            .set_independent(name, !follow && (distributed || independent));
        for dependency in names {
            let mut consumers = self.graph.affected_by(dependency);
            consumers.remove(dependency);
            if !consumers.is_empty() {
                self.lines.push(format!(
                    "{dependency} used by {}",
                    consumers.into_iter().collect::<Vec<_>>().join(", ")
                ));
            }
        }
        for (other, locked) in &self.old.plugins {
            if !names.contains(other) {
                self.lines.push(format!("  Keep {other} {}", locked.commit));
            }
        }
        Ok(true)
    }
}
