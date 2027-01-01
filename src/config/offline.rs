use crate::config::valid_id;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Policy {
    #[default]
    Review,
    Auto,
    Reject,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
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
    pub fn policy(&self, host: &str) -> Policy {
        self.hosts.get(host).copied().unwrap_or(self.default)
    }
}
