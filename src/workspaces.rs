//! Workspace membership is keyed by durable Orbmux session addresses.
use crate::{config::Config, snapshot::write_snapshot};
use anyhow::{Context, Result, ensure};

use serde::{Deserialize, Deserializer, Serialize, de};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::ErrorKind,
};
use uuid::Uuid;

pub const UNASSIGNED: &str = "";

#[cfg(test)]
mod tests;

#[derive(Default, Serialize)]
#[serde(transparent)]
pub struct Projects {
    members: BTreeMap<String, Workspace>,
}

// Keep the identity in the same atomic snapshot as its membership. A
// replacement array under an old name must not inherit that name's grants.
#[derive(Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
enum Workspace {
    Legacy(BTreeSet<String>),
    Identified {
        id: Uuid,
        sessions: BTreeSet<String>,
    },
}

impl Workspace {
    fn sessions(&self) -> &BTreeSet<String> {
        match self {
            Self::Legacy(sessions) | Self::Identified { sessions, .. } => sessions,
        }
    }

    fn sessions_mut(&mut self) -> &mut BTreeSet<String> {
        match self {
            Self::Legacy(sessions) | Self::Identified { sessions, .. } => sessions,
        }
    }
}

// A plain BTreeMap silently replaces earlier entries for a repeated name.
// Never turn such a file into a different set of workspace permissions.
impl<'de> Deserialize<'de> for Projects {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct WorkspaceMap;

        impl<'de> de::Visitor<'de> for WorkspaceMap {
            type Value = Projects;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("a map of workspace names to session addresses")
            }

            fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Projects, M::Error> {
                let mut projects = Projects::default();
                let mut ids = BTreeSet::new();
                while let Some((name, workspace)) = map.next_entry()? {
                    if let Workspace::Identified { id, .. } = &workspace
                        && (id.is_nil() || !ids.insert(*id))
                    {
                        return Err(de::Error::custom("invalid or duplicate workspace identity"));
                    }
                    if projects.members.insert(name, workspace).is_some() {
                        return Err(de::Error::custom("duplicate workspace name"));
                    }
                }
                Ok(projects)
            }
        }

        deserializer.deserialize_map(WorkspaceMap)
    }
}

/// Issue an identity only during explicit grant review. The caller holds
/// config.lock_navigation() across this migration and the grant update.
pub fn workspace_id_locked(config: &Config, name: &str, lock: &File) -> Result<Uuid> {
    let mut projects = Projects::load(config)?;
    let workspace = projects.storage_target(name)?;
    let sessions = match workspace {
        Workspace::Identified { id, .. } => return Ok(*id),
        Workspace::Legacy(sessions) => std::mem::take(sessions),
    };
    let id = Uuid::new_v4();
    *workspace = Workspace::Identified { id, sessions };
    projects.save(config, lock)?;
    Ok(id)
}

/// Revalidate against the current snapshot. Never mint an identity for a
/// request made with an existing grant, even if the old name exists again.
pub fn current_workspace_id(config: &Config, name: &str) -> Result<Uuid> {
    match Projects::load(config)?.storage_target(name)? {
        Workspace::Identified { id, .. } => Ok(*id),
        Workspace::Legacy(_) => anyhow::bail!("Workspace identity needs review"),
    }
}

/// Workspace records belong to the selected local state directory.
pub trait Location {
    fn directory(&self) -> &std::path::Path;
    fn lock(&self) -> Result<File> {
        let file = File::open(self.directory())?;
        file.lock()?;
        Ok(file)
    }
}
impl Location for Config {
    fn directory(&self) -> &std::path::Path {
        &self.directory
    }
}
impl Projects {
    pub fn names(&self) -> impl ExactSizeIterator<Item = &String> {
        self.members.keys()
    }
    pub fn load(config: &impl Location) -> Result<Self> {
        Self::load_from(config.directory())
    }

    pub fn load_from(directory: &std::path::Path) -> Result<Self> {
        match fs::read(directory.join("workspaces.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("reading saved workspaces"),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, config: &impl Location, lock: &File) -> Result<()> {
        write_snapshot(&config.directory().join("workspaces.json"), lock, self)
    }

    /// Authorization must never resolve ambiguous membership by map order.
    fn validate_membership(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        for session in self.members.values().flat_map(Workspace::sessions) {
            crate::config::address_parts(session)?;
            ensure!(seen.insert(session), "ambiguous workspace membership");
        }
        Ok(())
    }

    fn storage_target(&mut self, name: &str) -> Result<&mut Workspace> {
        self.validate_membership()?;
        ensure!(
            !name.trim().is_empty()
                && !name.chars().any(char::is_control)
                && !matches!(name, "Unassigned" | "All sessions"),
            "Select a named workspace for shared storage"
        );
        self.members
            .get_mut(name)
            .context("Workspace no longer exists")
    }

    pub fn granted_sessions(mut self, workspace: &str) -> Result<Option<BTreeSet<String>>> {
        self.validate_membership()?;
        Ok(self.members.remove(workspace).map(|row| match row {
            Workspace::Legacy(sessions) | Workspace::Identified { sessions, .. } => sessions,
        }))
    }

    /// Browsing a scoped pane never supplies the names of sibling workspaces to Lua.
    pub fn dashboard_names(&self, workspace: Option<&str>) -> Result<Vec<String>> {
        self.validate_membership()?;
        ensure!(
            !self.members.contains_key(UNASSIGNED),
            "Ambiguous unassigned workspace"
        );
        if let Some(name) = workspace {
            ensure!(
                name == UNASSIGNED || self.members.contains_key(name),
                "Workspace no longer exists"
            );
            return Ok(vec![name.to_owned()]);
        }
        Ok(std::iter::once(UNASSIGNED.to_owned())
            .chain(self.members.keys().cloned())
            .collect())
    }

    pub fn owner(&self, session: &str) -> &str {
        self.members
            .iter()
            .find(|(_, members)| members.sessions().contains(session))
            .map_or(UNASSIGNED, |(project, _)| project)
    }

    pub fn create(&mut self, name: &str) -> Result<()> {
        ensure!(
            !name.is_empty() && !name.chars().any(char::is_control),
            "Enter a workspace name"
        );
        ensure!(
            name != "Unassigned" && name != "All sessions" && !self.members.contains_key(name),
            "That workspace name is already in use"
        );
        self.members
            .insert(name.into(), Workspace::Legacy(BTreeSet::new()));
        Ok(())
    }

    pub fn rename(config: &impl Location, old: &str, name: &str) -> Result<()> {
        let lock = config.lock()?;
        let mut projects = Self::load(config)?;
        projects.validate_membership()?;
        ensure!(
            !old.is_empty() && projects.members.contains_key(old),
            "Workspace no longer exists"
        );
        if old != name {
            projects.create(name)?;
            let members = projects
                .members
                .remove(old)
                .context("Workspace no longer exists")?;
            projects.members.insert(name.to_owned(), members);
            projects.save(config, &lock)?;
        }
        Ok(())
    }

    pub fn add(config: &impl Location, session: &str, project: &str) -> Result<Self> {
        let lock = config.lock()?;
        let mut projects = Self::load(config)?;
        let current = projects.owner(session);
        ensure!(
            current == UNASSIGNED || current == project,
            "The current session already belongs to a project"
        );
        let members = projects
            .members
            .get_mut(project)
            .context("Workspace no longer exists")?;
        if members.sessions_mut().insert(session.into()) {
            projects.save(config, &lock)?;
        }
        Ok(projects)
    }
}
