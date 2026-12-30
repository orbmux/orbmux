//! Operator and automatic decisions share a single compare-and-swap path.
//! Hold the grant delivery lock across review and delivery, never the disk
//! transaction lock across a request or a Lua invocation.
use super::super::{
    direct::{OFFLINE, READ_ONLY, UNSUPPORTED},
    resolver::{self, Decision},
};
use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};

const CHANGED: &str = "Conflict changed · review the current sequence and daemon revision";
const NOT_CONFLICT: &str = "No confirmed conflict · check storage-queue list";

pub(super) struct Review {
    key: String,
    pub(super) row: Row,
    remote: Option<Record>,
    pub(super) token: String,
}

fn version(record: &Option<Record>) -> Value {
    let Some(record) = record else {
        return json!({"status":"missing", "revision":0, "deleted":false});
    };
    json!({
        "status": if record.value.is_some() { "present" } else { "deleted" },
        "revision": record.revision, "value": record.value, "deleted": record.value.is_none()
    })
}

impl Review {
    fn new(stamp: &str, key: &str, row: Row, remote: Option<Record>) -> Result<Self> {
        let bytes = serde_json::to_vec(&(stamp, key, &row, &remote)).map_err(|_| STALE)?;
        Ok(Self {
            key: key.to_owned(),
            row,
            remote,
            token: format!("{:x}", Sha256::digest(bytes)),
        })
    }

    pub(super) fn json(&self) -> Value {
        let edits = self
            .row
            .edits
            .iter()
            .map(|e| json!({"id":e.id, "value":e.value, "deleted":e.value.is_none()}))
            .collect::<Vec<_>>();
        json!({
            "id":self.row.id(), "key":self.key, "base":version(&self.row.base),
            "edits":edits, "remote":version(&self.remote), "review":self.token,
        })
    }
}

impl Row {
    pub(super) fn restore_conflict(&mut self) {
        let original = self.replacing.take().expect("replacement");
        self.base = original.base;
        self.edits = original.edits;
        self.blocked = Some(Block::Conflict);
        self.review = Some(Uuid::new_v4());
    }
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub(super) enum Outcome {
    Remote { revision: u64 },
    Committed { revision: u64 },
    Pending { revision: u64 },
}

impl Journal {
    fn sequence(&self, key: &str, id: Uuid) -> Result<Row> {
        self.cached()?
            .rows
            .remove(key)
            .filter(|r| r.id() == Some(id))
            .ok_or(STALE)
    }

    // Reading a conflict is explicit. A disconnected, unattempted edit
    // must not be sent merely because an operator asked to inspect it.
    pub(super) fn review(&self, client: &Client, key: &str, id: Uuid) -> Result<Review> {
        let mut row = self.sequence(key, id)?;
        let mut remote = client.get(key)?;
        if matches!(row.blocked, None | Some(Block::Access)) && row.edits[0].issued_at.is_some() {
            if remote.as_ref().is_none_or(|r| r.revision <= row.revision()) {
                return Err(NOT_CONFLICT);
            }
            // Only the head could have landed. Reuse its exact receipt
            // against the newer revision before deriving a merge base.
            let first = Flight {
                key: key.to_owned(),
                expected: row.revision(),
                edit: row.edits[0].clone(),
            };
            self.deliver(client, &first, false)?;
            row = self.sequence(key, id)?;
            remote = client.get(key)?;
        }
        let review = self.claim(key, &row, remote, false)?;
        client.validate_local()?;
        Ok(review)
    }

    pub(super) fn claim(
        &self,
        key: &str,
        observed: &Row,
        remote: Option<Record>,
        automatic: bool,
    ) -> Result<Review> {
        if remote
            .as_ref()
            .is_none_or(|r| r.revision <= observed.revision())
            || !(matches!(observed.blocked, None | Some(Block::Conflict))
                || observed.blocked == Some(Block::Access)
                    && self.operator_key.as_deref() == Some(key))
            || observed.edits.is_empty()
            || (observed.blocked != Some(Block::Conflict) && observed.edits[0].issued_at.is_some())
        {
            return Err(NOT_CONFLICT);
        }
        let row = self.disk.edit(|data| {
            let saved = self.grant(data)?;
            let row = saved.rows.get_mut(key).ok_or(STALE)?;
            if row != observed || (automatic && (!saved.writable || row.review.is_some())) {
                return Err(STALE);
            }
            // A crash between staging and first delivery leaves an unsent
            // replacement. Its reviewed base has now changed. Restore the
            // prior sequence exactly as for a failed conditional write.
            if row.replacing.is_some() {
                row.restore_conflict();
            }
            row.blocked = Some(Block::Conflict);
            row.review.get_or_insert_with(Uuid::new_v4);
            Ok(row.clone())
        })?;
        Review::new(&self.stamp, key, row, remote)
    }

    // Never start or unfreeze a sequence in response to a stale resolve.
    pub(super) fn reviewed(
        &self,
        client: &Client,
        key: &str,
        id: Uuid,
        token: &str,
    ) -> Result<Review> {
        let row = self.sequence(key, id)?;
        if row.review.is_none() || row.blocked != Some(Block::Conflict) {
            return Err(STALE);
        }
        let review = Review::new(&self.stamp, key, row, client.get(key)?)?;
        if review.token != token {
            return Err(CHANGED);
        }
        Ok(review)
    }

    // Original edits become recovery data, never heads eligible for replay.
    // Reserve their space until a definitive receipt makes rollback needless.
    pub(super) fn stage(
        &self,
        review: &Review,
        decision: Decision,
        validate: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        let replace = match decision {
            Decision::Remote => false,
            Decision::Replace(_) => true,
            Decision::Manual => return Err(BLOCKED),
        };
        let publish = |data: &mut Ledger| {
            let saved = self.grant(data)?;
            if !saved.writable && self.operator_key.as_deref() != Some(&review.key) {
                return Err(READ_ONLY);
            }
            let row = saved.rows.get_mut(&review.key).ok_or(STALE)?;
            if *row != review.row || row.review.is_none() || row.blocked != Some(Block::Conflict) {
                return Err(STALE);
            }
            let mut next = Row {
                base: review.remote.clone(),
                ..Row::default()
            };
            if let Decision::Replace(value) = decision {
                if next.revision() >= backend::MAX_REVISION {
                    return Err(QUOTA);
                }
                if value
                    .as_ref()
                    .is_some_and(|v| backend::bounded_value(v).is_none())
                {
                    return Err(super::super::INVALID_VALUE);
                }
                next.replacing = Some(Original {
                    base: row.base.take(),
                    edits: std::mem::take(&mut row.edits),
                });
                next.edits.push_back(Edit {
                    id: Uuid::new_v4(),
                    value,
                    issued_at: None,
                });
            }
            *row = next;
            Ok(())
        };
        self.disk.resolve(replace, publish, validate)
    }

    pub(super) fn resolve(
        &self,
        client: &Client,
        review: &Review,
        decision: Decision,
    ) -> Result<Outcome> {
        if client.get(&review.key)? != review.remote {
            return Err(CHANGED);
        }
        if !client.writable() {
            return Err(READ_ONLY);
        }
        if !client.receipts() {
            return Err(UNSUPPORTED);
        }
        let remote = matches!(decision, Decision::Remote);
        self.stage(review, decision, || client.validate_local())?;
        let revision = review.remote.as_ref().map_or(0, |r| r.revision);
        if remote {
            return Ok(Outcome::Remote { revision });
        }
        let first = self.begin(&review.key)?.ok_or(BLOCKED)?;
        match self.deliver(client, &first, false) {
            Ok(Change::Committed(record)) => Ok(Outcome::Committed {
                revision: record.revision,
            }),
            Ok(Change::Conflict(_)) => Err(CHANGED),
            Ok(Change::Rejected | Change::Uncertain) => Err(BLOCKED),
            Err(OFFLINE) => Ok(Outcome::Pending { revision }),
            Err(error) => Err(error),
        }
    }

    // One callback per polling turn. Claim before running Lua so a deferral,
    // a timeout or a crash cannot form a retry loop or starve another key.
    pub fn apply_policy(
        &self,
        client: &Client,
        saved: &Saved,
        lua: &mlua::Lua,
        workspace: bool,
    ) -> Result<()> {
        let Some((key, row)) = saved.rows.iter().find(|(key, row)| {
            row.blocked == Some(Block::Conflict)
                && row.review.is_none()
                && resolver::automatic(lua, workspace, key)
        }) else {
            return Ok(());
        };
        let Some(_guard) = self.disk.delivery(&self.stamp)? else {
            return Ok(());
        };
        let remote = client.get(key)?;
        if !client.writable() {
            return Err(READ_ONLY);
        }
        let review = match self.claim(key, row, remote, true) {
            Ok(review) => review,
            Err(STALE | NOT_CONFLICT) => return Ok(()),
            Err(error) => return Err(error),
        };
        let decision = resolver::decide(
            lua,
            workspace,
            key,
            row.base.as_ref(),
            row.edits.back().and_then(|e| e.value.as_ref()),
            review.remote.as_ref(),
            row.pending(),
        );
        if matches!(decision, Decision::Manual) {
            return Ok(());
        }
        match self.resolve(client, &review, decision) {
            Ok(Outcome::Pending { .. }) => Err(OFFLINE),
            Ok(_) | Err(CHANGED | STALE | BLOCKED | QUOTA | super::super::INVALID_VALUE) => Ok(()),
            Err(error) => Err(error),
        }
    }
}
