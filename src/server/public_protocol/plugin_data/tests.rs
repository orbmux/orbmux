use super::*;
use crate::{
    config::Config,
    integrations::{self, Command, Preset, plugin_data::Options},
};
use std::fs;
use uuid::Uuid;

const SOURCE: &str = "local:24537c55-ef59-4c8a-a918-574ae5655864";
const OTHER: &str = "personal:80b03b6f-4332-4642-a160-20b25162de62";

fn authority() -> anyhow::Result<(tempfile::TempDir, Arc<Runtime>)> {
    let home = tempfile::tempdir()?;
    let mut config: Config = serde_json::from_value(json!({
        "thread":"root/a","listen":"127.0.0.1:8080","workspace":home.path(),
        "control_token":"local-operator-token","worker":["true"]
    }))?;
    config.directory = home.path().into();
    fs::write(
        home.path().join("workspaces.json"),
        br#"{"Release":["root/a"],"Other":[]}"#,
    )?;
    Ok((home, Arc::new(Runtime::open(config)?)))
}

fn grant(
    host: &Runtime,
    source: &str,
    operations: &[Operation],
    share: bool,
) -> anyhow::Result<(HeaderMap, Binding)> {
    let grant = integrations::apply(
        &host.config,
        Command::Grant {
            name: "board".into(),
            scope: "workspace:Release".into(),
            preset: Preset::Custom,
            allow: operations.to_vec(),
            plugin: Options {
                source: Some(source.into()),
                namespace: Some("board".into()),
                share,
                ttl: None,
            },
        },
    )?;
    let mut headers = HeaderMap::new();
    headers.insert(
        "authorization",
        format!("Bearer {}", grant["token"].as_str().unwrap()).parse()?,
    );
    Ok((
        headers,
        serde_json::from_value(grant["plugin_data"].clone())?,
    ))
}

#[tokio::test]
async fn shared_watch_and_mutation_do_not_advance_the_general_event_journal() -> anyhow::Result<()>
{
    let (_home, host) = authority()?;
    let (headers, binding) = grant(
        &host,
        SOURCE,
        &[Operation::PluginRead, Operation::PluginWrite],
        false,
    )?;
    let start = host.events.start(None).unwrap();
    let changed = set(
        State(host.clone()),
        headers.clone(),
        Ok(Json(Set {
            binding: binding.clone(),
            key: "card".into(),
            expected_revision: 0,
            value: json!("PRIVATE"),
        })),
    )
    .await
    .unwrap_or_else(|error| panic!("{}", error.response().1));
    assert_eq!(changed.data["status"], "committed");
    let observed = watch(
        State(host.clone()),
        headers.clone(),
        Ok(Json(Watch {
            binding: binding.clone(),
            cursors: vec![Cursor {
                key: "card".into(),
                after: Some(0),
            }],
        })),
    )
    .await
    .unwrap_or_else(|error| panic!("{}", error.response().1));
    assert_eq!(observed.data["updates"][0]["value"], "PRIVATE");
    let operation_id = Uuid::new_v4();
    let issued_at = crate::model::now();
    for _ in 0..2 {
        let receipt = apply(
            State(host.clone()),
            headers.clone(),
            Ok(Json(Apply {
                binding: binding.clone(),
                key: "card".into(),
                expected_revision: 1,
                operation_id,
                issued_at,
                value: None,
            })),
        )
        .await
        .unwrap_or_else(|error| panic!("{}", error.response().1));
        assert_eq!(receipt.data["status"], "committed");
        assert_eq!(receipt.data["revision"], 2);
    }
    assert_eq!(host.events.start(None).unwrap(), start);
    Ok(())
}

#[tokio::test]
async fn stale_or_forged_binding_never_reaches_the_data_operation() -> anyhow::Result<()> {
    let (_home, host) = authority()?;
    let (headers, binding) = grant(
        &host,
        SOURCE,
        &[Operation::PluginRead, Operation::PluginWrite],
        false,
    )?;
    for (field, wrong) in [
        ("daemon_id", json!(Uuid::new_v4())),
        ("epoch", json!(Uuid::new_v4())),
        ("workspace_id", json!(Uuid::new_v4())),
        ("source", json!(OTHER)),
        ("scope", json!("workspace:Other")),
        ("namespace", json!("PRIVATE")),
        ("expires_at", json!(binding.expires_at + 10)),
    ] {
        let mut changed = json!(binding);
        changed[field] = wrong;
        let result = execute(
            host.clone(),
            headers.clone(),
            serde_json::from_value(changed)?,
            Operation::PluginWrite,
            move |_, _| panic!("reached the backend with the wrong {field}"),
        )
        .await;
        assert!(matches!(result, Err(Error::Forbidden)));
    }
    for op in [Operation::PluginRead, Operation::PluginWrite] {
        assert!(matches!(
            check_access(&host, &host.config.control_token, op),
            Err(Error::Forbidden)
        ));
    }
    Ok(())
}

#[test]
fn incomplete_or_mixed_permissions_and_invalid_sources_never_issue_credentials()
-> anyhow::Result<()> {
    use Operation::*;
    let (home, host) = authority()?;
    for ops in [
        &[PluginWrite][..],
        &[PluginRead, Threads],
        &[PluginRead, Routes],
        &[Discovery],
    ] {
        assert!(grant(&host, SOURCE, ops, false).is_err());
    }
    for source in [
        "local:/tmp/board",
        "git:org/board",
        "git:https://user:pass@host/path",
        "plugin",
        "",
    ] {
        assert!(grant(&host, source, &[PluginRead], false).is_err());
    }
    assert!(!home.path().join("plugin-authority.json").exists());
    let git = "git:https://github.com/alice/board.git";
    let (_, binding) = grant(&host, git, &[PluginRead], false)?;
    assert_eq!(binding.source, git);
    Ok(())
}

#[test]
fn revoked_grants_leave_namespace_ownership_intact() -> anyhow::Result<()> {
    let (_home, host) = authority()?;
    let (_, first) = grant(&host, SOURCE, &[Operation::PluginRead], false)?;
    integrations::apply(
        &host.config,
        Command::Revoke {
            name: "board".into(),
        },
    )?;
    assert!(grant(&host, OTHER, &[Operation::PluginRead], false).is_err());
    let (_, shared) = grant(&host, OTHER, &[Operation::PluginRead], true)?;
    assert_ne!(first.epoch, shared.epoch);
    assert_eq!(
        first.directory(&host.config),
        shared.directory(&host.config)
    );
    Ok(())
}

#[tokio::test]
async fn revocation_after_read_discards_the_value_before_reply() -> anyhow::Result<()> {
    let (_home, host) = authority()?;
    let (headers, binding) = grant(
        &host,
        SOURCE,
        &[Operation::PluginRead, Operation::PluginWrite],
        false,
    )?;
    let owner = host.clone();
    let store = Backend::disk(binding.directory(&host.config));
    store.commit("item", Some(json!("PRIVATE")), 0).unwrap();
    let result = execute(
        host,
        headers,
        binding,
        Operation::PluginRead,
        move |store, check| {
            let old = store.snapshot().unwrap();
            assert_eq!(old["item"].value, Some(json!("PRIVATE")));
            assert!(check());
            integrations::apply(
                &owner.config,
                Command::Revoke {
                    name: "board".into(),
                },
            )
            .unwrap();
            json!({"value":old["item"].value})
        },
    )
    .await;
    assert!(matches!(result, Err(Error::Unauthorized)));
    Ok(())
}
