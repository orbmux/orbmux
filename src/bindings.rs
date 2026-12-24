//! Project keys describe a checkout on the client. A pin identifies a target
//! on one originating orb, independently of relay choice and display names.
use crate::config::{Config, address_parts};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(crate) fn valid_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

pub(crate) fn pinned_thread(pin: &str) -> Option<&str> {
    let (thread, hash) = pin.split_once('@')?;
    address_parts(thread).ok()?;
    valid_key(hash).then_some(thread)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    project: String,
    binding: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bindings {
    // Unlike the WAL checkpoint, this identity survives every save.
    origin: Uuid,
    projects: Vec<Mapping>,
}

impl Bindings {
    pub(crate) fn new() -> Self {
        Self {
            origin: Uuid::new_v4(),
            projects: Vec::new(),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(!self.origin.is_nil(), "missing binding origin");
        // Preserve duplicates on decode so ambiguity cannot silently choose
        // a different target by JSON map order.
        let mut keys = BTreeSet::new();
        for mapping in &self.projects {
            ensure!(
                valid_key(&mapping.project)
                    && pinned_thread(&mapping.binding).is_some()
                    && keys.insert(&mapping.project),
                "invalid or ambiguous project binding"
            );
        }
        Ok(())
    }

    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.projects
            .iter()
            .find(|row| row.project == key)
            .map(|row| row.binding.as_str())
    }

    pub(crate) fn update(&mut self, project: String, pin: Option<String>) {
        self.projects.retain(|row| row.project != project);
        if let Some(binding) = pin {
            self.projects.push(Mapping { project, binding });
        }
    }

    pub(crate) fn pin(
        &self,
        config: &Config,
        thread: &str,
        session: &str,
        remote: Option<Uuid>,
    ) -> String {
        let identity = serde_json::to_vec(&(
            "orbmux.binding.v1",
            self.origin,
            config.host(),
            config.mesh.as_ref().map(|m| m.id),
            thread,
            session,
            remote,
        ))
        .expect("serializable target");
        format!("{thread}@{:x}", Sha256::digest(identity))
    }
}
