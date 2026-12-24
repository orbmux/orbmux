use super::*;
use serde_json::json;
use tempfile::tempdir;

fn fixture(directory: &std::path::Path) -> Result<Config> {
    let mut config: Config = serde_json::from_value(json!({
        "thread": "dev/default", "listen": "127.0.0.1:8080", "control_token": "unused"
    }))?;
    config.directory = directory.to_owned();
    Ok(config)
}

fn review(config: &Config, name: &str) -> Result<uuid::Uuid> {
    let lock = config.lock_navigation()?;
    workspace_id_locked(config, name, &lock)
}

#[test]
fn review_upgrades_only_the_requested_workspace_and_keeps_membership() -> Result<()> {
    let dir = tempdir()?;
    let config = fixture(dir.path())?;
    let path = dir.path().join("workspaces.json");
    let original = r#"{"Studio":["dev/default"],"Other":["dev/second"]}"#;
    fs::write(&path, original)?;
    assert!(current_workspace_id(&config, "Studio").is_err());
    assert_eq!(fs::read_to_string(&path)?, original);
    let id = review(&config, "Studio")?;
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
    assert_eq!(saved["Studio"], json!({"id":id,"sessions":["dev/default"]}));
    assert_eq!(saved["Other"], json!(["dev/second"]));
    assert_ne!(id, review(&config, "Other")?);
    Projects::add(&config, "dev/third", "Studio")?;
    let restarted = fixture(dir.path())?;
    assert_eq!(current_workspace_id(&restarted, "Studio")?, id);
    assert_eq!(review(&restarted, "Studio")?, id);
    let projects = Projects::load(&restarted)?;
    assert_eq!(projects.owner("dev/default"), "Studio");
    assert_eq!(projects.owner("dev/second"), "Other");
    assert_eq!(
        projects.granted_sessions("Studio")?,
        Some(BTreeSet::from(["dev/default".into(), "dev/third".into()]))
    );
    Ok(())
}

#[test]
fn names_cannot_rebind_removed_renamed_or_foreign_workspaces() -> Result<()> {
    let one = tempdir()?;
    let two = tempdir()?;
    let config = fixture(one.path())?;
    let other = fixture(two.path())?;
    let path = one.path().join("workspaces.json");
    let original = r#"{"Studio":["dev/default"]}"#;
    fs::write(&path, original)?;
    fs::write(two.path().join("workspaces.json"), original)?;
    let id = review(&config, "Studio")?;
    assert_ne!(id, review(&other, "Studio")?);
    Projects::rename(&config, "Studio", "New")?;
    assert!(current_workspace_id(&config, "Studio").is_err());
    assert_eq!(current_workspace_id(&config, "New")?, id);
    fs::write(&path, "{}")?;
    assert!(current_workspace_id(&config, "New").is_err());
    fs::write(&path, original)?;
    assert!(current_workspace_id(&config, "Studio").is_err());
    assert_ne!(id, review(&config, "Studio")?);
    Ok(())
}

#[test]
fn ambiguous_or_lost_identities_cannot_authorize_or_be_silently_reissued() -> Result<()> {
    let dir = tempdir()?;
    let config = fixture(dir.path())?;
    let path = dir.path().join("workspaces.json");
    let id = uuid::Uuid::new_v4();
    for data in [
        r#"{"Studio":[],"Studio":[]}"#.to_owned(),
        r#"{"Studio":["dev/default"],"Other":["dev/default"]}"#.to_owned(),
        r#"{"Studio":{"id":null,"sessions":[]}}"#.to_owned(),
        json!({"Studio":[id,[]]}).to_string(),
        json!({"Studio":{"id":id,"sessions":[],"name":"Other"}}).to_string(),
        json!({"Studio":{"id":uuid::Uuid::nil(),"sessions":[]}}).to_string(),
        json!({"Studio":{"id":id,"sessions":[]},"Other":{"id":id,"sessions":[]}}).to_string(),
    ] {
        fs::write(&path, &data)?;
        assert!(current_workspace_id(&config, "Studio").is_err());
        assert!(review(&config, "Studio").is_err());
        assert_eq!(fs::read_to_string(&path)?, data);
    }
    for label in ["", "All sessions", "Unassigned", "bad\nname"] {
        fs::write(&path, json!({label:[]}).to_string())?;
        assert!(review(&config, label).is_err());
    }
    Ok(())
}

#[test]
fn concurrent_reviews_and_membership_edits_preserve_the_same_identity() -> Result<()> {
    let dir = tempdir()?;
    let config = fixture(dir.path())?;
    fs::write(dir.path().join("workspaces.json"), r#"{"Studio":[]}"#)?;
    let gate = std::sync::Barrier::new(3);
    std::thread::scope(|scope| -> Result<()> {
        let issue = || {
            gate.wait();
            review(&config, "Studio")
        };
        let first = scope.spawn(issue);
        let second = scope.spawn(issue);
        gate.wait();
        Projects::add(&config, "dev/default", "Studio")?;
        let id = first.join().unwrap()?;
        assert_eq!(id, second.join().unwrap()?);
        assert_eq!(id, current_workspace_id(&config, "Studio")?);
        Ok(())
    })?;
    assert_eq!(Projects::load(&config)?.owner("dev/default"), "Studio");
    Ok(())
}
