//! The dashboard worker receives only public summaries. Title slots resolve
//! against the original execution and session addresses in the terminal.
use super::{List, Projects, address, session_key};
use crate::plugins::runtime::dashboard::{Host, Session, Snapshot, Workspace};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, HashSet};

impl List {
    pub(in crate::ui::client) fn dashboard(
        &self,
        projects: &Projects,
        workspace: Option<&str>,
        selected: Option<&str>,
    ) -> Result<Snapshot> {
        let mut data = Snapshot {
            workspace: workspace.map(str::to_owned),
            workspaces: projects
                .dashboard_names(workspace)?
                .into_iter()
                .map(|name| Workspace { name })
                .collect(),
            ..Snapshot::default()
        };
        let mut hosts = BTreeMap::new();
        for panel in &self.hosts {
            ensure!(
                hosts.insert(panel.host.as_str(), panel.online).is_none(),
                "Ambiguous dashboard host"
            );
            data.hosts.push(Host {
                host: panel.host.clone(),
                online: panel.online,
            });
        }

        // A child can own a local reference to a session outside its tree.
        // Never replace an owner's record or resurrect a removed session
        // from the execution host's older copy.
        let mut sessions = BTreeMap::new();
        for session in self.records.values().chain(
            self.local
                .iter()
                .filter(|s| !hosts.contains_key(s.session_host.as_str())),
        ) {
            let key = session.key();
            let owner = projects.owner(&key);
            if workspace.is_some_and(|scope| scope != owner) {
                continue;
            }
            if selected == Some(&key) {
                data.selected_session = Some(key.clone());
            }
            let target = Session {
                session_host: session.session_host.clone(),
                session_id: session.session_id.clone(),
                session_name: session.session_name.clone(),
                workspace_name: owner.into(),
                online: hosts.get(session.session_host.as_str()) == Some(&true),
                archived: session.archived,
                deletion_pending: session.deletion_pending.is_some(),
            };
            ensure!(
                sessions.insert(key, target).is_none(),
                "Ambiguous dashboard session"
            );
        }

        let mut seen = HashSet::new();
        for row in &self.rows {
            let Some(session) = sessions.get(&session_key(row)) else {
                continue;
            };
            let rows = if row.archived {
                &mut data.archived_threads
            } else if session.archived {
                // Restoring this member requires restoring its session.
                continue;
            } else {
                &mut data.threads
            };
            let key = address(row);
            let mut summary = super::super::plug::summary(
                row,
                hosts.get(row.execution_host.as_str()) == Some(&true),
                &session.workspace_name,
                self.public_thread_names.get(&key),
            );
            ensure!(seen.insert(key), "Ambiguous dashboard thread");
            summary.session_name.clone_from(&session.session_name);
            rows.push(summary);
        }
        Self::public_order(&mut data.threads);
        Self::public_order(&mut data.archived_threads);
        (data.archived_sessions, data.sessions) = sessions.into_values().partition(|s| s.archived);
        Ok(data)
    }

    pub(in crate::ui::client) fn dashboard_titles(
        &self,
        snapshot: &Snapshot,
    ) -> BTreeMap<String, String> {
        let bindings: HashSet<_> = snapshot
            .threads
            .iter()
            .chain(&snapshot.archived_threads)
            .map(|t| {
                (
                    &t.execution_host,
                    &t.thread_id,
                    &t.session_host,
                    &t.session_id,
                )
            })
            .collect();
        self.rows
            .iter()
            .filter(|t| {
                bindings.contains(&(
                    &t.execution_host,
                    &t.thread_id,
                    &t.session_host,
                    &t.session_id,
                ))
            })
            .map(|t| (address(t), t.thread_name.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{List, Projects};
    use serde_json::json;

    fn fixture() -> (List, Projects) {
        let session = |host, id, label, archived| json!({"session_host":host, "session_id":id, "session_name":label, "archived":archived});
        let thread = |host, id, owner, session, title, archived| {
            json!({"execution_host":host, "thread_id":id, "thread_name":title,
                   "session_host":owner, "session_id":session, "session_name":"cached",
                   "status":"parked", "archived":archived})
        };
        let panels = serde_json::from_value(json!([
            {"host":"local", "online":true,
             "sessions":[session("local","s","Project",false),
                         session("local","empty","Empty",false),
                         session("local","old","Old",true),
                         session("local","hidden","HIDDEN",false)],
             "public_thread_names":{"local/same":"Public", "local/b":"Previous",
                                    "remote/same":"DRAFT remote"},
             "threads":[thread("local","same","local","s","Public",false),
                        thread("local","b","local","s","DRAFT a",false),
                        thread("local","a","local","s","DRAFT z",false),
                        thread("local","old","local","old","DRAFT old",false),
                        thread("local","inactive","local","s","DRAFT archived",true),
                        thread("local","other","local","hidden","HIDDEN",true)]},
            {"host":"remote","online":false,
             "sessions":[session("remote","s","Remote",false)],
             "threads":[thread("remote","same","local","s","DRAFT remote",false)]},
            {"host":"spare","online":true,"threads":[]}
        ]))
        .unwrap();
        let local = serde_json::from_value(json!([
            session("remote", "s", "Stale remote", true),
            session("parent", "outside", "Reference", false)
        ]))
        .unwrap();
        let projects = serde_json::from_value(json!({
            "Work":["local/s","local/empty","remote/s","local/old"],
            "HIDDEN":["local/hidden"], "Unused":[]
        }))
        .unwrap();
        (List::from_panels(panels, local), projects)
    }

    #[test]
    fn sessions_keep_owner_identity_and_online_state_independent_of_members() {
        let (list, projects) = fixture();
        let data = list
            .dashboard(&projects, Some("Work"), Some("local/empty"))
            .unwrap();
        assert_eq!(data.selected_session.as_deref(), Some("local/empty"));
        assert_eq!(data.workspaces.len(), 1);
        assert_eq!(data.workspaces[0].name, "Work");
        assert_eq!(data.hosts.len(), 3);
        assert_eq!(data.hosts[2].host, "spare");
        assert_eq!(
            data.sessions
                .iter()
                .map(|s| (s.address(), s.session_name.as_str(), s.online))
                .collect::<Vec<_>>(),
            [
                ("local/empty".into(), "Empty", true),
                ("local/s".into(), "Project", true),
                ("remote/s".into(), "Remote", false)
            ]
        );
        assert_eq!(data.archived_sessions.len(), 1);
        assert_eq!(data.archived_sessions[0].address(), "local/old");
        assert_eq!(data.archived_threads.len(), 1);
        assert_eq!(data.archived_threads[0].address(), "local/inactive");
        let member = data
            .threads
            .iter()
            .find(|t| t.execution_host == "remote")
            .unwrap();
        assert_eq!(member.session_host, "local");
        assert_eq!(member.session_name, "Project");
        assert!(!member.online);
    }

    #[test]
    fn only_the_operator_receives_private_titles_and_public_order_ignores_them() {
        let (mut list, projects) = fixture();
        let data = list
            .dashboard(&projects, Some("Work"), Some("local/hidden"))
            .unwrap();
        assert!(data.selected_session.is_none());
        assert_eq!(
            data.threads
                .iter()
                .map(|t| (t.address(), t.thread_name.as_str()))
                .collect::<Vec<_>>(),
            [
                ("local/same".into(), "Public"),
                ("local/a".into(), "Thread a"),
                ("local/b".into(), "Thread b"),
                ("remote/same".into(), "Thread same")
            ]
        );
        let serialized = serde_json::to_string(&data).unwrap();
        assert!(!serialized.contains("DRAFT") && !serialized.contains("HIDDEN"));
        let titles = list.dashboard_titles(&data);
        assert_eq!(titles["remote/same"], "DRAFT remote");
        assert_eq!(titles["local/inactive"], "DRAFT archived");
        assert!(!titles.contains_key("local/other"));
        list.rows
            .iter_mut()
            .find(|r| r.thread_id == "a")
            .unwrap()
            .session_id = "hidden".into();
        assert!(!list.dashboard_titles(&data).contains_key("local/a"));
    }

    #[test]
    fn includes_local_references_and_rechecks_workspace_membership_and_selection() {
        let (list, projects) = fixture();
        let all = list.dashboard(&projects, None, None).unwrap();
        assert_eq!(
            all.workspaces
                .iter()
                .map(|w| w.name.as_str())
                .collect::<Vec<_>>(),
            ["", "HIDDEN", "Unused", "Work"]
        );
        let unassigned = list.dashboard(&projects, Some(""), None).unwrap();
        assert_eq!(unassigned.sessions.len(), 1);
        assert_eq!(unassigned.sessions[0].address(), "parent/outside");
        assert!(list.dashboard(&projects, Some("gone"), None).is_err());
        let moved = serde_json::from_value(json!({"Work":[], "Other":["local/s"]})).unwrap();
        let fresh = list
            .dashboard(&moved, Some("Work"), Some("local/s"))
            .unwrap();
        assert!(
            fresh.selected_session.is_none()
                && fresh.sessions.is_empty()
                && fresh.threads.is_empty()
        );
        let ambiguous =
            serde_json::from_value(json!({"Work":["local/s"],"Other":["local/s"]})).unwrap();
        assert!(list.dashboard(&ambiguous, Some("Work"), None).is_err());
    }

    #[test]
    fn no_saved_project_can_impersonate_the_unassigned_scope() {
        let (list, _) = fixture();
        let malformed = serde_json::from_value(json!({"":["local/hidden"]})).unwrap();
        assert!(list.dashboard(&malformed, Some(""), None).is_err());
    }
}
