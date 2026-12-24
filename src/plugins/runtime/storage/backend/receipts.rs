//! Evidence lives in the same checksummed publication as the new value.
//! Only a fingerprint survives a later deletion, never the old value.
use crate::integrations::plugin_data::Binding;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use uuid::Uuid;

const WINDOW: u64 = 7 * 86400;
const SKEW: u64 = 300;
const CAPACITY: usize = 4096;

pub(crate) struct Attempt<'a> {
    pub binding: &'a Binding,
    pub operation_id: Uuid,
    pub issued_at: u64,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Failure {
    Expired,
    Mismatch,
    Rejected(&'static str),
    Unavailable(&'static str),
}

impl From<&'static str> for Failure {
    fn from(error: &'static str) -> Self {
        match error {
            super::QUOTA => Self::Rejected(error),
            _ => Self::Unavailable(error),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    issued_at: u64,
    fingerprint: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ledger {
    // Even if the clock moves backwards we cannot admit a request whose
    // proof might have been pruned on an earlier publication.
    retired_through: u64,
    live: BTreeMap<Uuid, Receipt>,
}

impl Ledger {
    pub fn valid(&self) -> bool {
        !self.live.is_empty()
            && self.live.len() <= CAPACITY
            && self.live.iter().all(|(id, r)| {
                !id.is_nil()
                    && r.issued_at > self.retired_through
                    && r.fingerprint.len() == 64
                    && r.fingerprint.bytes().all(|b| b.is_ascii_hexdigit())
            })
    }

    pub fn empty(&self) -> bool {
        self.live.is_empty()
    }

    // Work on an unpublished ledger. A failed CAS or failed staging write
    // drops all changes, including the candidate receipt, with this object.
    pub fn replay(
        &mut self,
        attempt: &Attempt<'_>,
        key: &str,
        expected: u64,
        value: Option<&Value>,
        now: u64,
    ) -> Result<bool, Failure> {
        let issued_at = attempt.issued_at;
        let cutoff = now.saturating_sub(WINDOW).max(self.retired_through);
        if issued_at <= cutoff || issued_at > now.saturating_add(SKEW) {
            return Err(Failure::Expired);
        }
        let bytes = serde_json::to_vec(&(
            attempt.binding,
            attempt.operation_id,
            issued_at,
            key,
            expected,
            value,
        ))
        .map_err(|_| Failure::Rejected("Cannot encode plugin operation"))?;
        let fingerprint = format!("{:x}", Sha256::digest(bytes));
        if let Some(receipt) = self.live.get(&attempt.operation_id) {
            return if receipt.issued_at == issued_at && receipt.fingerprint == fingerprint {
                Ok(true)
            } else {
                Err(Failure::Mismatch)
            };
        }
        self.live.retain(|_, r| r.issued_at > cutoff);
        self.retired_through = cutoff;
        if self.live.len() >= CAPACITY {
            return Err(Failure::Rejected("Storage receipt limit reached"));
        }
        self.live.insert(
            attempt.operation_id,
            Receipt {
                issued_at,
                fingerprint,
            },
        );
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Backend, CORRUPT, Commit, EXPIRED, FILE, STAGING, UNCERTAIN, tests::fail_sync_for,
    };
    use super::*;
    use crate::model::now;
    use serde_json::json;
    use std::fs::{self, File};

    fn binding() -> Binding {
        Binding {
            daemon_id: Uuid::new_v4(),
            scope: "daemon".into(),
            workspace_id: None,
            source: format!("local:{}", Uuid::new_v4()),
            namespace: "board".into(),
            epoch: Uuid::new_v4(),
            expires_at: now() + WINDOW * 2,
        }
    }

    #[test]
    fn lost_authority_or_failed_sync_cannot_publish_half_a_receipt() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("shared-plugin-data/source");
        let store = Backend::disk(dir.clone());
        let target = binding();
        let operation_id = Uuid::new_v4();
        let issued_at = now();
        let request = || Attempt {
            binding: &target,
            operation_id,
            issued_at,
        };
        store.commit("item", Some(json!(false)), 0).unwrap();
        let file = dir.join(FILE);
        let before = fs::read(&file).unwrap();
        // Both candidate value and receipt exist in the synced staging
        // file. Revocation still has to abort publication of both.
        let result = store.commit_inner(
            "item",
            Some(json!("private")),
            1,
            Some(request()),
            File::sync_all,
            || {
                let staging = fs::read_to_string(dir.join(STAGING)).unwrap();
                assert!(staging.contains("private") && staging.contains(&operation_id.to_string()));
                false
            },
        );
        assert_eq!(result, Err(Failure::Unavailable(EXPIRED)));
        assert_eq!(fs::read(&file).unwrap(), before);
        // Lose the directory sync after rename, first on the actual write
        // and then on a duplicate. Neither response promises durability.
        for _ in 0..2 {
            let result = Backend::disk(dir.clone()).commit_inner(
                "item",
                Some(json!("private")),
                1,
                Some(request()),
                fail_sync_for(&dir),
                || true,
            );
            assert_eq!(result, Err(Failure::Unavailable(UNCERTAIN)));
            assert_eq!(store.snapshot().unwrap()["item"].revision, 2);
        }
        let current = fs::read(&file).unwrap();
        let ack = store.apply_checked("item", Some(json!("private")), 1, request(), || true);
        assert!(matches!(ack,Ok(Commit::Committed(record)) if record.revision==2));
        assert_eq!(fs::read(&file).unwrap(), current);
        store.commit("item", None, 2).unwrap();
        let saved = fs::read_to_string(&file).unwrap();
        assert!(saved.contains(&operation_id.to_string()));
        assert!(!saved.contains("private"));
        // Receipt evidence shares the checksum on the published data.
        let corrupt = saved.replace(&operation_id.to_string(), &Uuid::new_v4().to_string());
        fs::write(&file, &corrupt).unwrap();
        assert_eq!(store.snapshot(), Err(CORRUPT));
        assert_eq!(
            store.apply_checked("item", Some(json!("private")), 1, request(), || true),
            Err(Failure::Unavailable(CORRUPT))
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), corrupt);
    }

    #[test]
    fn a_full_ledger_keeps_live_receipts_and_expiry_survives_clock_rollback() {
        let target = binding();
        let time = now();
        let first = Attempt {
            binding: &target,
            operation_id: Uuid::new_v4(),
            issued_at: time,
        };
        let second = Attempt {
            binding: &target,
            operation_id: Uuid::new_v4(),
            issued_at: time + 1,
        };
        let mut ledger = Ledger::default();
        assert_eq!(ledger.replay(&first, "a", 0, None, time), Ok(false));
        for _ in 1..CAPACITY {
            ledger.live.insert(
                Uuid::new_v4(),
                Receipt {
                    issued_at: time + 1,
                    fingerprint: "0".repeat(64),
                },
            );
        }
        assert!(ledger.valid());
        assert!(matches!(
            ledger.replay(&second, "b", 0, None, time + 1),
            Err(Failure::Rejected(_))
        ));
        assert_eq!(
            ledger.replay(&first, "a", 0, None, time + WINDOW - 1),
            Ok(true)
        );
        assert_eq!(
            ledger.replay(&first, "a", 0, None, time + WINDOW),
            Err(Failure::Expired)
        );
        assert_eq!(
            ledger.replay(&second, "b", 0, None, time + WINDOW),
            Ok(false)
        );
        assert_eq!(ledger.live.len(), CAPACITY);
        assert!(!ledger.live.contains_key(&first.operation_id));
        assert_eq!(
            ledger.replay(&first, "a", 0, None, time + 1),
            Err(Failure::Expired)
        );
        assert_eq!(ledger.replay(&second, "b", 0, None, time + 1), Ok(true));
    }
}
