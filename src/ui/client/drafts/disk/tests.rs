use super::super::{State, Target};
use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};
use tempfile::tempdir;

fn config(dir: &std::path::Path) -> Result<Config> {
    let mut config: Config = serde_json::from_str(
        r#"{"thread":"home/default","listen":"127.0.0.1:1234","control_token":"fixture"}"#,
    )?;
    config.directory = dir.to_owned();
    Ok(config)
}

fn reply(text: &str) -> Record {
    Record {
        id: Uuid::new_v4(),
        revision: None,
        target: Target::Reply {
            session: "team/work".into(),
            thread: "runner/a".into(),
        },
        text: text.into(),
        caret: text.len(),
        conflict: false,
        state: State::Editing,
    }
}

#[test]
fn private_recovery_retains_the_orb_placement_and_caret() -> Result<()> {
    let dir = tempdir()?;
    let mut cfg = config(dir.path())?;
    let disk = Disk::new(&cfg);
    let path = dir.path().join("private-drafts/home+default.json");
    let mut draft = reply("a👋\nrecovered");
    draft.caret = "a👋".len();
    draft.target = Target::New {
        id: Uuid::new_v4(),
        session: "team/work".into(),
        name: "work".into(),
        directory: dir.path().to_owned(),
        provider: serde_json::from_str(r#"{"model":"fixture"}"#)?,
        host: Some("runner".into()),
    };
    let saved = disk.save(&draft)?;
    assert!(saved.revision.is_some() && !saved.conflict);
    assert_eq!(fs::metadata(path.parent().unwrap())?.mode() & 0o777, 0o700);
    assert_eq!(fs::metadata(&path)?.mode() & 0o777, 0o600);
    assert!(Disk::new(&cfg).load()? == [saved.clone()]);
    cfg.thread = "home/other".into();
    let other = Disk::new(&cfg);
    assert!(other.load()?.is_empty());
    other.save(&reply("unrelated"))?;
    assert!(disk.load()? == [saved]);
    Ok(())
}

#[test]
fn two_clients_preserve_both_edits_and_reject_a_stale_confirmation() -> Result<()> {
    let dir = tempdir()?;
    let cfg = config(dir.path())?;
    let a = Disk::new(&cfg);
    let b = Disk::new(&cfg);
    let mut base = a.save(&reply("common"))?;
    let mut left = base.clone();
    left.text.push('a');
    let latest = a.save(&left)?;
    let old = base.revision.unwrap();
    assert!(b.remove(base.id, old).err().unwrap().is::<Stale>());
    assert!(
        b.transition(&base, State::Uncertain)
            .err()
            .unwrap()
            .is::<Stale>()
    );
    base.text.push('b');
    let right = b.save(&base)?;
    assert!(right.conflict && right.id != base.id && latest.id == base.id);
    let records = a.load()?;
    assert!(records.len() == 2 && records.contains(&latest) && records.contains(&right));
    a.remove(latest.id, latest.revision.unwrap())?;
    assert!(b.save(&latest).err().unwrap().is::<Removed>());
    assert!(b.save(&base).err().unwrap().is::<Removed>());
    assert!(a.load()? == [right]);
    Ok(())
}

#[test]
fn a_late_ack_or_caret_save_cannot_clear_a_newer_edit() -> Result<()> {
    let dir = tempdir()?;
    let disk = Disk::new(&config(dir.path())?);
    let edited = disk.save(&reply("hello"))?;
    let pending = disk.transition(&edited, State::Uncertain)?;
    assert!(disk.load()? == [pending.clone()]);
    assert!(disk.save(&edited).err().unwrap().is::<Stale>());
    let mut next = pending.clone();
    next.text.push('!');
    next.state = State::Editing;
    let latest = disk.save(&next)?;
    assert!(
        disk.remove(pending.id, pending.revision.unwrap())
            .err()
            .unwrap()
            .is::<Stale>()
    );
    assert!(disk.load()? == [latest.clone()]);
    let failed = disk.transition(&latest, State::Failed)?;
    assert!(disk.load()? == [failed]);
    Ok(())
}

#[test]
fn simultaneous_first_writes_do_not_lose_either_version() -> Result<()> {
    let dir = tempdir()?;
    let cfg = config(dir.path())?;
    let a = Disk::new(&cfg);
    let b = Disk::new(&cfg);
    let (left, right) = std::thread::scope(|s| {
        let first = s.spawn(|| a.save(&reply("one")));
        let second = s.spawn(|| b.save(&reply("two")));
        (first.join().unwrap(), second.join().unwrap())
    });
    let (left, right) = (left?, right?);
    assert_ne!(left.conflict, right.conflict);
    let rows = b.load()?;
    assert!(rows.len() == 2 && rows.contains(&left) && rows.contains(&right));
    Ok(())
}

#[test]
fn interruption_and_corruption_never_replace_a_valid_checkpoint() -> Result<()> {
    let dir = tempdir()?;
    let cfg = config(dir.path())?;
    let disk = Disk::new(&cfg);
    let path = dir.path().join("private-drafts/home+default.json");
    let tmp = path.with_extension("json.tmp");
    let saved = disk.save(&reply("previous"))?;
    fs::write(&tmp, "interrupted")?;
    assert!(Disk::new(&cfg).load()? == [saved.clone()]);
    fs::remove_file(&tmp)?;
    fs::create_dir(&tmp)?;
    assert!(disk.remove(saved.id, saved.revision.unwrap()).is_err());
    assert!(Disk::new(&cfg).load()? == [saved.clone()]);
    fs::remove_dir(&tmp)?;
    let invalid = br#"{"secret-phrase":1}"#;
    fs::write(&path, invalid)?;
    let err = disk.save(&saved).err().unwrap();
    assert!(!format!("{err:#}").contains("secret-phrase"));
    assert_eq!(fs::read(path)?, invalid);
    Ok(())
}

#[test]
fn unsafe_links_and_permissions_fail_without_replacing_data() -> Result<()> {
    let dir = tempdir()?;
    let cfg = config(dir.path())?;
    let disk = Disk::new(&cfg);
    let folder = dir.path().join("private-drafts");
    symlink(dir.path(), &folder)?;
    assert!(disk.save(&reply("secret")).is_err());
    fs::remove_file(&folder)?;
    let saved = disk.save(&reply("private"))?;
    let path = folder.join("home+default.json");
    let before = fs::read(&path)?;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755))?;
    assert!(disk.load().is_err());
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    assert!(disk.save(&saved).is_err());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    assert!(disk.load()? == [saved.clone()]);
    let outside = dir.path().join("outside");
    fs::rename(&path, &outside)?;
    symlink(&outside, &path)?;
    assert!(disk.save(&saved).is_err());
    assert_eq!(fs::read(&outside)?, before);
    Ok(())
}

#[test]
fn post_send_edits_are_conflicts_but_discarded_text_cannot_return() -> Result<()> {
    let dir = tempdir()?;
    let disk = Disk::new(&config(dir.path())?);
    let initial = reply("before");
    let mut stale = disk.save(&initial)?;
    let sent = disk.transition(&stale, State::Uncertain)?;
    disk.consume(sent.id, sent.revision.unwrap())?;
    assert!(disk.load()?.is_empty());
    stale.text.push_str(" later");
    let copy = disk.save(&stale)?;
    assert!(copy.conflict && copy.id != sent.id && copy.text == stale.text);
    let fresh = reply("discard this one");
    let discard = disk.save(&fresh)?;
    disk.remove(discard.id, discard.revision.unwrap())?;
    assert!(disk.save(&discard).err().unwrap().is::<Removed>());
    assert!(disk.save(&fresh).err().unwrap().is::<Removed>());
    assert!(disk.load()? == [copy]);
    assert!(
        !fs::read_to_string(dir.path().join("private-drafts/home+default.json"))?
            .contains("discard this one")
    );
    Ok(())
}

#[test]
fn caret_updates_keep_revision_and_cannot_overwrite_changed_text() -> Result<()> {
    let dir = tempdir()?;
    let disk = Disk::new(&config(dir.path())?);
    let mut saved = disk.save(&reply("hello"))?;
    saved.caret = 1;
    disk.move_caret(&saved)?;
    assert!(disk.load()? == [saved.clone()]);
    let mut changed = saved.clone();
    changed.text.push('!');
    let latest = disk.save(&changed)?;
    saved.caret = 2;
    assert!(disk.move_caret(&saved).err().unwrap().is::<Stale>());
    assert!(disk.load()? == [latest]);
    Ok(())
}

#[test]
fn unavailable_directory_lock_allows_the_editor_to_return_and_retry() -> Result<()> {
    let dir = tempdir()?;
    let disk = Disk::new(&config(dir.path())?);
    let mut saved = disk.save(&reply("first"))?;
    saved.text.push('!');
    let held = File::open(dir.path().join("private-drafts"))?;
    held.lock()?;
    let (tx, rx) = std::sync::mpsc::channel();
    let busy = std::thread::scope(|s| {
        s.spawn(|| tx.send(disk.save(&saved)).unwrap());
        let response = rx.recv_timeout(std::time::Duration::from_secs(2));
        drop(held);
        response
    });
    assert!(matches!(busy, Ok(Err(_))));
    assert!(disk.save(&saved)?.text == "first!");
    Ok(())
}

#[test]
fn placement_retries_reuse_an_id_only_for_the_same_payload() -> Result<()> {
    let dir = tempdir()?;
    let disk = Disk::new(&config(dir.path())?);
    let mut draft = reply("first version");
    let original = Uuid::new_v4();
    draft.target = Target::New {
        id: original,
        session: "team/work".into(),
        name: "work".into(),
        directory: dir.path().to_owned(),
        provider: Default::default(),
        host: Some("runner".into()),
    };
    let placement = |r: &Record| match r.target {
        Target::New { id, .. } => id,
        _ => unreachable!(),
    };
    let saved = disk.save(&draft)?;
    let mut retry = disk.transition(&saved, State::Uncertain)?;
    assert_eq!(
        placement(&disk.transition(&retry, State::Uncertain)?),
        original
    );
    retry.text.push_str(" in a second client");
    let fork = disk.save(&retry)?;
    assert!(fork.conflict);
    assert_ne!(placement(&fork), original);
    let mut edited = disk.load()?.remove(0);
    edited.text.push_str(" after review");
    let changed = disk.save(&edited)?;
    assert_ne!(placement(&changed), original);
    assert_ne!(placement(&changed), placement(&fork));
    Ok(())
}
