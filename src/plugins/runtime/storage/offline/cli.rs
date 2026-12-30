//! Operator controls never load a Lua VM. Listing and discarding need no
//! grant and reveal neither keys nor values, even after a revocation.
use super::super::{
    direct::{OFFLINE, READ_ONLY, UNSUPPORTED},
    identity,
    resolver::Decision,
};
use super::*;
use serde_json::json;
use std::{io::Read, path::PathBuf};

#[derive(Clone, Copy, clap::ValueEnum)]
pub(crate) enum Choice {
    Local,
    Remote,
    Delete,
    /// Read one non-null JSON value from standard input.
    Merge,
}

fn merge_input() -> Result<Value> {
    const INVALID: &str =
        "Supply one bounded, non-null JSON value on stdin · use delete to remove the key";
    let mut input = Vec::new();
    std::io::stdin()
        .take(65537)
        .read_to_end(&mut input)
        .map_err(|_| INVALID)?;
    if input.len() > 65536 {
        return Err(INVALID);
    }
    let value = serde_json::from_slice(&input).map_err(|_| INVALID)?;
    backend::bounded_value(&value).ok_or(INVALID)?;
    Ok(value)
}

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// List pending sequences and their last confirmed revisions as JSON.
    List,
    /// Inspect conflicting versions with live access, without loading the plugin.
    Review { id: Uuid, profile: PathBuf },
    /// Resolve the entire sequence using the review token. Merge reads JSON on stdin.
    Resolve {
        id: Uuid,
        profile: PathBuf,
        review: String,
        choice: Choice,
    },
    /// Forget the entire local sequence, including any unacknowledged attempt.
    Discard { id: Uuid },
    /// Review and enable delivery to the same destination under live access.
    Release {
        id: Uuid,
        name: String,
        profile: PathBuf,
    },
}

impl Command {
    pub(crate) fn run(self, roots: Roots) -> anyhow::Result<()> {
        // The direct client owns a private Tokio driver outside the CLI runtime.
        std::thread::spawn(move || self.execute(roots))
            .join()
            .map_err(|_| anyhow::anyhow!("Storage review failed"))?
            .map_err(anyhow::Error::msg)
    }

    fn execute(self, roots: Roots) -> Result<()> {
        let disk = Disk::new(&roots);
        let id = match &self {
            Self::List => {
                let entries = disk.edit(|ledger| {
                    let mut entries = Vec::new();
                    for saved in ledger.grants.values() {
                        for row in saved.rows.values() {
                            if let Some(id) = row.id() {
                                entries.push(json!({
                                    "id": id,
                                    "binding": saved.binding,
                                    "pending": row.pending(),
                                    "revision": row.revision(),
                                    "blocked": row.blocked,
                                    "attempted": row.edits[0].issued_at.is_some(),
                                }));
                            }
                        }
                    }
                    Ok(entries)
                })?;
                println!("{}", Value::Array(entries));
                return Ok(());
            }
            Self::Discard { id }
            | Self::Release { id, .. }
            | Self::Review { id, .. }
            | Self::Resolve { id, .. } => *id,
        };
        // Never hold a delivery lock while waiting for operator input.
        let merged = matches!(
            self,
            Self::Resolve {
                choice: Choice::Merge,
                ..
            }
        )
        .then(merge_input)
        .transpose()?;
        let (stamp, key) = disk.edit(|ledger| ledger.find(id))?;
        let _guard = disk
            .delivery(&stamp)?
            .ok_or("Delivery in progress · retry after synchronization")?;
        if let Self::Review { profile, .. } | Self::Resolve { profile, .. } = &self {
            let profile = roots.config.join(profile);
            let journal = operator_journal(disk, stamp, &profile)?;
            let result = journal.with_access(&profile, &key, |journal, client| {
                let Self::Resolve { review, choice, .. } = self else {
                    return Ok(journal.review(client, &key, id)?.json());
                };
                if !client.writable() {
                    return Err(READ_ONLY);
                }
                let current = journal.reviewed(client, &key, id, &review)?;
                let decision = match choice {
                    Choice::Local => {
                        Decision::Replace(current.row.edits.back().ok_or(STALE)?.value.clone())
                    }
                    Choice::Remote => Decision::Remote,
                    Choice::Delete => Decision::Replace(None),
                    Choice::Merge => Decision::Replace(Some(merged.ok_or(STALE)?)),
                };
                Ok(json!(journal.resolve(client, &current, decision)?))
            })?;
            println!("{}", result);
        } else if let Self::Release { name, profile, .. } = self {
            release(
                &roots,
                &disk,
                stamp,
                key,
                id,
                &name,
                &roots.config.join(profile),
            )?;
        } else {
            disk.edit(|ledger| ledger.take(&stamp, &key, id).map(|_| ()))?;
        }
        Ok(())
    }
}

fn operator_journal(disk: Disk, stamp: String, profile: &Path) -> Result<Journal> {
    let original = disk.load()?.grants.remove(&stamp).ok_or(STALE)?;
    let path = disk::digest(&profile.canonicalize().unwrap_or_else(|_| profile.into()));
    if path != original.profile {
        return Err(DENIED);
    }
    Ok(Journal {
        disk,
        stamp,
        binding: original.binding,
        profile: path,
        operator_key: None,
    })
}

impl Journal {
    // Authenticate the stored source directly. A missing plugin cannot
    // prevent host review, and no operator approval is lent to a plugin.
    fn with_access(
        mut self,
        profile: &Path,
        key: &str,
        action: impl FnOnce(&Self, &Client) -> Result<Value>,
    ) -> Result<Value> {
        let client = match Client::load(profile, &self.binding.source) {
            Ok(client) if client.stamp() == self.stamp && client.binding() == &self.binding => {
                client
            }
            _ => {
                self.deny()?;
                return Err(DENIED);
            }
        };
        let writable = match client.check() {
            Ok(write) if client.receipts() => write,
            Err(OFFLINE) => return Err(OFFLINE),
            _ => {
                self.deny()?;
                return Err(DENIED);
            }
        };
        if !writable {
            self.inspect(Some(false))?;
        }
        self.operator_key = Some(key.to_owned());
        let result = action(&self, &client);
        if client.validate_local().is_err()
            || !client.receipts()
            || matches!(result, Err(UNSUPPORTED))
        {
            self.deny()?;
            return Err(DENIED);
        }
        if writable && !client.writable() {
            self.inspect(Some(false))?;
            return Err(READ_ONLY);
        }
        result
    }
}

fn release(
    roots: &Roots,
    disk: &Disk,
    stamp: String,
    key: String,
    id: Uuid,
    name: &str,
    profile: &Path,
) -> Result<()> {
    let source =
        identity::lookup(roots, name).map_err(|_| "Approve the original plugin before release")?;
    let client = Client::load(profile, &source)?;
    if !client.check()? || !client.receipts() {
        return Err("A live read/write grant with receipts is required");
    }
    let target = Journal::new(roots, profile, &client);
    let mut state = disk.load()?;
    state.expire();
    let original = state.grants.get(&stamp).ok_or(STALE)?;
    let sequence = original
        .rows
        .get(&key)
        .filter(|r| r.id() == Some(id))
        .ok_or(STALE)?;
    review(&original.binding, sequence, &target.binding)?;
    // A confirmed conflict has no outstanding receipt. A renewed
    // grant can restore review access, never replay the old edits.
    let conflict = sequence.blocked == Some(Block::Conflict)
        || sequence.edits[0].issued_at.is_none()
            && (sequence.replacing.is_some() || client.get(&key)? != sequence.base);
    if !client.check()?
        || !client.receipts()
        || identity::lookup(roots, name).ok().as_ref() != Some(&source)
    {
        return Err(DENIED);
    }
    disk.edit(|ledger| {
        let mut row = ledger.take(&stamp, &key, id)?;
        if &row != sequence {
            return Err(STALE);
        }
        target.accept(ledger, true, true)?;
        let dest = target.grant(ledger)?;
        if dest.rows.get(&key).is_some_and(|r| r.pending() > 0) {
            return Err("Another pending sequence already exists");
        }
        if !dest.rows.contains_key(&key) && dest.rows.len() >= MAX_KEYS {
            return Err(QUOTA);
        }
        if conflict {
            if row.replacing.is_some() {
                row.restore_conflict();
            } else {
                row.blocked = Some(Block::Conflict);
                row.review = Some(Uuid::new_v4());
            }
        } else {
            row.blocked = None;
        }
        client.validate_local()?;
        dest.rows.insert(key, row);
        Ok(())
    })
}

impl Ledger {
    fn find(&self, id: Uuid) -> Result<(String, String)> {
        for (stamp, saved) in &self.grants {
            for (key, row) in &saved.rows {
                if row.id() == Some(id) {
                    return Ok((stamp.clone(), key.clone()));
                }
            }
        }
        Err(STALE)
    }
    fn take(&mut self, stamp: &str, key: &str, id: Uuid) -> Result<Row> {
        let saved = self.grants.get_mut(stamp).ok_or(STALE)?;
        let row = saved
            .rows
            .remove(key)
            .filter(|row| row.id() == Some(id))
            .ok_or(STALE)?;
        if !saved.denied {
            saved.rows.insert(
                key.into(),
                Row {
                    base: row.base.clone(),
                    ..Row::default()
                },
            );
        }
        Ok(row)
    }
}

fn review(original: &Binding, row: &Row, target: &Binding) -> Result<()> {
    if !matches!(
        row.blocked,
        Some(Block::Access | Block::Rejected | Block::Conflict)
    ) {
        return Err(
            "Only blocked access, conflicts or rejected edits can be released · verify uncertain receipts separately",
        );
    }
    if original.daemon_id != target.daemon_id
        || original.source != target.source
        || original.scope != target.scope
        || original.workspace_id != target.workspace_id
        || original.namespace != target.namespace
    {
        return Err("Review the original source and destination");
    }
    if row.blocked != Some(Block::Conflict)
        && row.edits[0]
            .issued_at
            .is_some_and(|t| original != target || now() >= t.saturating_add(WINDOW))
    {
        return Err(
            "An attempted edit needs its original unexpired receipt · verify the destination before discard",
        );
    }
    Ok(())
}
