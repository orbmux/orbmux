//! Operator policy and durable outbound queue records. Prompt bodies
//! stay in the private catalog until delivery, cancellation or expiry.
use crate::{
    config::{address_parts, valid_id},
    model::check_text,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Policy {
    #[default]
    Review,
    Auto,
    Reject,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Settings {
    default: Policy,
    #[serde(deserialize_with = "host_policies")]
    hosts: BTreeMap<String, Policy>,
}

fn host_policies<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, Policy>, D::Error> {
    let hosts = BTreeMap::<String, Policy>::deserialize(d)?;
    if !hosts.keys().all(|host| valid_id(host)) {
        return Err(serde::de::Error::custom("invalid offline policy host"));
    }
    Ok(hosts)
}

impl Settings {
    pub(crate) fn policy(&self, host: &str) -> Policy {
        self.hosts.get(host).copied().unwrap_or(self.default)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
    Held,
    Pending,
    Sending,
    Uncertain,
    Blocked,
    Delivered,
    Cancelled,
    Expired,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    pub(crate) thread: String,
    pub(crate) session: String,
    pub(crate) destination_id: Uuid,
    pub(crate) origin_id: Uuid,
    // A missing owner field must not deserialize as an operator request.
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) owner: Option<String>,
    pub(crate) text: Option<String>,
    pub(crate) fingerprint: [u8; 32],
    pub(crate) policy: Policy,
    pub(crate) state: State,
    pub(crate) created_at: u64,
    pub(crate) expires_at: u64,
}

impl Entry {
    pub(crate) fn validate(&self, id: Uuid) -> Result<&str> {
        let (destination, _) = address_parts(&self.thread)?;
        address_parts(&self.session)?;
        ensure!(
            !id.is_nil()
                && !self.destination_id.is_nil()
                && !self.origin_id.is_nil()
                && self.destination_id != self.origin_id,
            "invalid queue identity"
        );
        if let Some(owner) = &self.owner {
            ensure!(
                owner.len() == 64 && owner.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid queue owner"
            );
        }
        ensure!(self.expires_at > self.created_at, "invalid queue lifetime");
        ensure!(
            self.policy != Policy::Reject
                && (self.state != State::Pending || self.policy == Policy::Auto),
            "invalid queue policy"
        );
        match self.state {
            State::Delivered | State::Cancelled | State::Expired => {
                ensure!(self.text.is_none(), "terminal queue entry retains text");
            }
            // An unconfirmed item can outlive its input's expiry.
            State::Uncertain if self.text.is_none() => {}
            _ => check_text(self.text.as_deref().unwrap_or_default())?,
        }
        Ok(destination)
    }

    pub(crate) fn recover(&mut self, id: Uuid, settings: &Settings) -> Result<bool> {
        let policy = settings.policy(self.validate(id)?);
        self.state = match self.state {
            // The execution orb may already have accepted the submission.
            State::Sending => State::Uncertain,
            State::Pending if policy != Policy::Auto => State::Held,
            _ => return Ok(false),
        };
        Ok(true)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn offline_hosts_override_the_default_and_invalid_policies_fail_closed() {
        let policy = Settings::default();
        assert_eq!(policy.policy("dev"), Policy::Review);
        let policy: Settings = serde_json::from_value(json!({
            "default":"auto","hosts":{"reviewer":"review","private":"reject"},
        }))
        .unwrap();
        assert_eq!(policy.policy("dev"), Policy::Auto);
        assert_eq!(policy.policy("reviewer"), Policy::Review);
        assert_eq!(policy.policy("private"), Policy::Reject);
        for bad in [
            json!({"hosts":{"dev/task":"auto"}}),
            json!({"default":"allow"}),
            json!({"hosts":{"dev":"automatic"}}),
            json!({"unknown":true}),
        ] {
            assert!(serde_json::from_value::<Settings>(bad).is_err());
        }
    }

    pub(crate) fn example() -> Entry {
        Entry {
            thread: "devbox/work".into(),
            session: "owner/project".into(),
            destination_id: Uuid::new_v4(),
            origin_id: Uuid::new_v4(),
            owner: Some("a".repeat(64)),
            text: Some("PRIVATE".into()),
            fingerprint: [5; 32],
            policy: Policy::Auto,
            state: State::Pending,
            created_at: 1,
            expires_at: 100,
        }
    }

    #[test]
    fn policy_changes_can_hold_pending_work_but_never_release_held_work() {
        let mut entry = example();
        let id = Uuid::new_v4();
        let auto = serde_json::from_value(json!({"default":"auto"})).unwrap();
        let reject = serde_json::from_value(json!({"hosts":{"devbox":"reject"}})).unwrap();
        assert!(!entry.recover(id, &auto).unwrap());
        assert_eq!(entry.state, State::Pending);
        assert!(entry.recover(id, &reject).unwrap());
        assert_eq!(entry.state, State::Held);
        assert!(!entry.recover(id, &auto).unwrap());
        assert_eq!(entry.state, State::Held);
    }

    #[test]
    fn malformed_queue_records_and_retained_terminal_prompts_are_rejected() {
        let id = Uuid::new_v4();
        let entry = example();
        let saved = serde_json::to_value(&entry).unwrap();
        for (field, invalid) in [
            ("thread", json!("invalid")),
            ("session", json!("missing/owner/id")),
            ("origin_id", json!(Uuid::nil())),
            ("destination_id", json!(entry.origin_id)),
            ("owner", json!("PRIVATE_TOKEN")),
            ("text", json!(null)),
            ("text", json!("   ")),
            ("expires_at", json!(entry.created_at)),
            ("state", json!("cancelled")),
            ("policy", json!("reject")),
        ] {
            let mut corrupted = saved.clone();
            corrupted[field] = invalid;
            let record: Entry = serde_json::from_value(corrupted).unwrap();
            assert!(record.validate(id).is_err(), "{field}");
        }
        assert!(entry.validate(Uuid::nil()).is_err());
        assert!(entry.validate(id).is_ok());
        let mut missing = saved;
        missing.as_object_mut().unwrap().remove("owner");
        assert!(serde_json::from_value::<Entry>(missing).is_err());
        let mut cleared = entry;
        cleared.text = None;
        for state in [
            State::Delivered,
            State::Cancelled,
            State::Expired,
            State::Uncertain,
        ] {
            cleared.state = state;
            assert!(cleared.validate(id).is_ok());
        }
    }
}
