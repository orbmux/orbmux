//! A prior observation can pin an explicitly queued target while offline.
//! These bindings never publish routes or authorize delivery.
use super::{Node, Table};
use crate::{
    config::{Config, address_parts},
    store::write_snapshot,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::Read,
    path::Path,
};
use uuid::Uuid;

const FILE: &str = "mesh-targets.json";
const MAX_TARGETS: usize = 4096;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Target {
    id: Uuid,
    session: String,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Targets {
    origin: Node,
    threads: BTreeMap<String, Target>,
}

impl Targets {
    fn load(directory: &Path, local: &Node) -> Option<Self> {
        // A pair of valid addresses and one UUID fit in 512 bytes.
        const LIMIT: u64 = MAX_TARGETS as u64 * 512;
        let mut bytes = Vec::new();
        File::open(directory.join(FILE))
            .ok()?
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        if bytes.len() as u64 > LIMIT {
            return None;
        }
        let data: Self = serde_json::from_slice(&bytes).ok()?;
        if &data.origin != local || data.threads.len() > MAX_TARGETS {
            return None;
        }
        let mut names = HashMap::new();
        let mut ids = HashMap::new();
        for (thread, target) in &data.threads {
            let (host, _) = address_parts(thread).ok()?;
            address_parts(&target.session).ok()?;
            if host == local.host
                || target.id == local.id
                || target.id.is_nil()
                || names
                    .insert(host, target.id)
                    .is_some_and(|id| id != target.id)
                || ids.insert(target.id, host).is_some_and(|name| name != host)
            {
                return None;
            }
        }
        Some(data)
    }

    pub(super) async fn open(cfg: &Config) -> Self {
        let local = Node::new(cfg.host(), cfg.mesh.as_ref().expect("configured mesh").id);
        let directory = cfg.directory.clone();
        let identity = local.clone();
        tokio::task::spawn_blocking(move || Self::load(&directory, &identity))
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| Self {
                origin: local,
                threads: BTreeMap::new(),
            })
    }

    pub(super) async fn observe(&mut self, directory: &Path, table: &Table) {
        // Replace the whole selected view of a live destination, including
        // an empty view. A missing route alone tells us nothing about whether
        // its threads still exist. Prefer current bindings over historical ones.
        let mut online = HashSet::new();
        let mut names = HashSet::new();
        let mut threads = BTreeMap::new();
        for choice in table
            .routes
            .values()
            .filter_map(|paths| paths.first())
            .filter(|c| c.online)
        {
            let dest = &choice.destination;
            let target = dest.path.last().expect("validated mesh route");
            online.insert(target.id);
            names.insert(target.host.as_str());
            for row in &dest.rows {
                if threads.len() == MAX_TARGETS {
                    break;
                }
                threads.insert(
                    row.thread.clone(),
                    Target {
                        id: target.id,
                        session: row.session.clone(),
                    },
                );
            }
        }
        if online.is_empty() {
            return;
        }
        for (thread, old) in &self.threads {
            if threads.len() == MAX_TARGETS {
                break;
            }
            let (host, _) = thread.split_once('/').expect("validated thread");
            if !online.contains(&old.id) && !names.contains(host) {
                threads.insert(thread.clone(), old.clone());
            }
        }
        if threads == self.threads {
            return;
        }
        let next = Self {
            origin: self.origin.clone(),
            threads,
        };
        let directory = directory.to_owned();
        // Keep live discovery available on a cache I/O failure. Retaining
        // the prior value in memory makes the next poll retry the write.
        let saved = tokio::task::spawn_blocking(move || {
            write_snapshot(&directory.join(FILE), &File::open(&directory)?, &next)?;
            Ok::<_, anyhow::Error>(next)
        })
        .await;
        if let Ok(Ok(next)) = saved {
            *self = next;
        }
    }
}

pub(crate) fn last_target(config: &Config, thread: &str) -> Option<(Uuid, String)> {
    let (host, _) = address_parts(thread).ok()?;
    let mesh = config.mesh.as_ref()?;
    let mut previous = Targets::load(&config.directory, &Node::new(config.host(), mesh.id))?;
    let target = previous.threads.remove(thread)?;
    if mesh
        .links
        .iter()
        .any(|link| (link.host == host) != (link.id == target.id))
    {
        return None;
    }
    Some((target.id, target.session))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Thread;
    use serde_json::json;
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
    };

    fn fixture() -> (tempfile::TempDir, Config) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("orb.json");
        let config = json!({
            "thread":"root/main",
            "listen":"127.0.0.1:8801",
            "control_token":"PRIVATE_OPERATOR_TOKEN",
            "mesh":{"id":Uuid::new_v4()},
        });
        fs::write(&file, config.to_string()).unwrap();
        (dir, Config::load_identity(&file).unwrap())
    }

    fn row(key: &str) -> Thread {
        Thread {
            thread: key.into(),
            session: "owner/session".into(),
            status: "PRIVATE_STATUS".into(),
            online: true,
            provider: Some("PRIVATE_PROVIDER".into()),
            thread_name: "PRIVATE_TITLE".into(),
            pending_request: None,
        }
    }

    #[tokio::test]
    async fn persist_only_target_identity_and_forget_rows_when_an_online_orb_withdraws_them() {
        let (_dir, cfg) = fixture();
        let id = Uuid::new_v4();
        let mut history = Targets::open(&cfg).await;
        assert!(last_target(&cfg, "dev/main").is_none());
        let published = Table::fixture("dev", id, vec![row("dev/main"), row("dev/other")]);
        history.observe(&cfg.directory, &published).await;
        let file = cfg.directory.join(FILE);
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!fs::read_to_string(&file).unwrap().contains("PRIVATE"));
        let inode = fs::metadata(&file).unwrap().ino();
        let mut restarted = Targets::open(&cfg).await;
        restarted.observe(&cfg.directory, &published).await;
        restarted.observe(&cfg.directory, &Table::default()).await;
        assert_eq!(fs::metadata(&file).unwrap().ino(), inode);
        assert_eq!(
            last_target(&cfg, "dev/main"),
            Some((id, "owner/session".into()))
        );
        restarted
            .observe(
                &cfg.directory,
                &Table::fixture("dev", id, vec![row("dev/other")]),
            )
            .await;
        assert!(last_target(&cfg, "dev/main").is_none());
        assert_eq!(
            last_target(&cfg, "dev/other"),
            Some((id, "owner/session".into()))
        );
    }

    #[tokio::test]
    async fn limited_history_keeps_live_targets_ahead_of_missing_destinations() {
        let (_dir, cfg) = fixture();
        let mut history = Targets::open(&cfg).await;
        let rows = (0..=MAX_TARGETS)
            .map(|index| row(&format!("dev/{index}")))
            .collect();
        history
            .observe(&cfg.directory, &Table::fixture("dev", Uuid::new_v4(), rows))
            .await;
        assert_eq!(history.threads.len(), MAX_TARGETS);
        let id = Uuid::new_v4();
        history
            .observe(
                &cfg.directory,
                &Table::fixture("next", id, vec![row("next/main")]),
            )
            .await;
        assert_eq!(history.threads.len(), MAX_TARGETS);
        assert_eq!(
            last_target(&cfg, "next/main"),
            Some((id, "owner/session".into()))
        );
        assert!(last_target(&cfg, "dev/0").is_some());
    }

    #[tokio::test]
    async fn corrupt_or_foreign_targets_do_not_authorize_an_offline_binding() {
        let (_dir, mut cfg) = fixture();
        let id = Uuid::new_v4();
        let mut history = Targets::open(&cfg).await;
        history
            .observe(
                &cfg.directory,
                &Table::fixture("dev", id, vec![row("dev/main")]),
            )
            .await;
        let mesh = cfg.mesh.as_mut().unwrap();
        let local = mesh.id;
        mesh.id = Uuid::new_v4();
        assert!(last_target(&cfg, "dev/main").is_none());
        cfg.mesh.as_mut().unwrap().id = local;
        cfg.mesh.as_mut().unwrap().links.push(super::super::Link {
            host: "dev".into(),
            id: Uuid::new_v4(),
            address: "127.0.0.1:8802".parse().unwrap(),
            grant_file: "grant.json".into(),
        });
        assert!(last_target(&cfg, "dev/main").is_none());
        cfg.mesh.as_mut().unwrap().links.clear();
        assert!(last_target(&cfg, "dev/main").is_some());
        let file = cfg.directory.join(FILE);
        let text = fs::read_to_string(&file).unwrap();
        for bad in [
            text.replace("owner/session", "invalid"),
            text.replace(&id.to_string(), &Uuid::nil().to_string()),
            "{".into(),
        ] {
            fs::write(&file, bad).unwrap();
            assert!(last_target(&cfg, "dev/main").is_none());
        }
    }
}
