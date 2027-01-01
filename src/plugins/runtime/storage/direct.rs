//! A reviewed profile points at a single authority. Requests never enter the
//! routing table and cannot borrow an operator credential. One worker owns
//! the connection, including its private, synchronous Tokio driver.
use super::{
    MAX_WATCH_KEYS,
    backend::{self, Record},
};
use crate::{
    integrations::{
        self, Operation,
        plugin_data::{Binding, plugin_only},
    },
    mesh::{EXPECTED, Link, Node},
    plugins::store,
    protocol::http_client,
};
use reqwest::{RequestBuilder, StatusCode};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    error::Error as _,
    fs::File,
    io,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, &'static str>;
const INVALID_PROFILE: &str =
    "Check your direct profile and private plugin grant (mode 0600 or 0400)";
const EXPIRED: &str = "Storage grant expired or revoked · review a new grant";
const MISMATCH: &str = "Storage source or destination changed · review the binding again";
pub(super) const UNSUPPORTED: &str =
    "Destination does not advertise the required plugin data operation";
pub(super) const OFFLINE: &str = "Shared storage disconnected";
pub(super) const READ_ONLY: &str = "Read-only plugin storage";
const UNAVAILABLE: &str = "Shared storage unavailable · check the destination";
const PROTOCOL: &str = "Invalid shared storage response";
const REJECTED: &str = "Shared storage rejected the write · check the value and quota";
const MAX_FILE: u64 = 16 * 1024;
const MAX_RESPONSE: usize = 64 * 1024;
// In addition to the binding and metadata, a poll can return one full
// 16 KiB record per cursor. Single-key responses keep their original cap.
const MAX_WATCH_RESPONSE: usize = MAX_RESPONSE + MAX_WATCH_KEYS * 16 * 1024;

// Only transport failures permit an already authorized cached view to
// continue. In particular a bad response, denied request or local failure
// must never be treated as evidence of a disconnected authority.
fn transport(error: reqwest::Error) -> &'static str {
    if error.is_timeout() {
        return OFFLINE;
    }
    let mut cause = error.source();
    while let Some(err) = cause {
        if let Some(io) = err.downcast_ref::<io::Error>() {
            use io::ErrorKind::*;
            return match io.kind() {
                ConnectionRefused | ConnectionReset | ConnectionAborted | NotConnected
                | BrokenPipe | UnexpectedEof | TimedOut => OFFLINE,
                _ => UNAVAILABLE,
            };
        }
        // EOF before the HTTP response headers may have no underlying
        // io::Error. Distinguish it from malformed HTTP and local errors.
        if err
            .downcast_ref::<hyper::Error>()
            .is_some_and(hyper::Error::is_incomplete_message)
        {
            return OFFLINE;
        }
        cause = err.source();
    }
    UNAVAILABLE
}

// Include file identity as well as contents. Even a rotation that republishes
// the same token invalidates an outstanding review and any pending callbacks.
type Stamp = (u64, u64, [u8; 32]);

fn read(path: &Path, private: bool) -> Result<(Vec<u8>, Stamp)> {
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| INVALID_PROFILE)?;
    let meta = file.metadata().map_err(|_| INVALID_PROFILE)?;
    // SAFETY: geteuid has no arguments or preconditions.
    let uid = unsafe { libc::geteuid() };
    if !meta.is_file()
        || meta.uid() != uid
        || meta.mode() & 0o022 != 0
        || private && !matches!(meta.mode() & 0o777, 0o400 | 0o600)
    {
        return Err(INVALID_PROFILE);
    }
    let bytes = store::bounded(file, MAX_FILE).map_err(|_| INVALID_PROFILE)?;
    let stamp = (meta.dev(), meta.ino(), Sha256::digest(&bytes).into());
    Ok((bytes, stamp))
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Review {
    pub host: String,
    pub daemon: Uuid,
    pub workspace: Option<String>,
    pub workspace_id: Option<Uuid>,
    pub source: String,
    pub namespace: String,
    pub epoch: Uuid,
    pub writable: bool,
    pub expires_at: u64,
    files: [Stamp; 2],
}

#[derive(Deserialize)]
struct Grant {
    token: String,
    operations: BTreeSet<Operation>,
    plugin_data: Binding,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    version: u8,
    data: T,
}

#[derive(Deserialize)]
struct Discovery {
    orb: Option<Node>,
    operations: BTreeSet<Operation>,
    plugin_data: Option<Binding>,
    #[serde(default)]
    plugin_operations: BTreeSet<Operation>,
    #[serde(default)]
    plugin_watch: bool,
    #[serde(default)]
    plugin_receipts: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    binding: Binding,
    operation_id: Uuid,
    issued_at: u64,
    status: String,
    revision: u64,
}

#[derive(Deserialize)]
struct Reply {
    binding: Binding,
    status: String,
    revision: Option<u64>,
    value: Option<Value>,
    updates: Option<Vec<Update>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update {
    key: String,
    status: String,
    revision: u64,
    value: Option<Value>,
}

#[derive(Debug, PartialEq)]
pub(super) enum WatchUpdate {
    Unchanged,
    Snapshot(Option<Record>),
    Gap,
}

fn record(status: &str, revision: Option<u64>, value: Option<Value>) -> Result<Option<Record>> {
    match (status, revision, value) {
        ("missing", Some(0), None) => Ok(None),
        ("deleted", Some(revision), None) if revision > 0 => Ok(Some(Record {
            revision,
            value: None,
        })),
        ("present", Some(revision), Some(value))
            if revision > 0 && backend::bounded_value(&value).is_some() =>
        {
            Ok(Some(Record {
                revision,
                value: Some(value),
            }))
        }
        ("unavailable", _, _) => Err(UNAVAILABLE),
        _ => Err(PROTOCOL),
    }
}

// Conflict reports the winning revision, never the competing value.
pub(crate) enum Change {
    Committed(Record),
    Conflict(u64),
    Uncertain,
    Rejected,
}

pub(crate) struct Client {
    profile: PathBuf,
    canonical: PathBuf,
    link: Link,
    grant: Grant,
    files: [Stamp; 2],
    writable: Cell<bool>,
    receipts: Cell<bool>,
    retired: Cell<bool>,
    live: Arc<AtomicBool>,
    approved: Option<Box<dyn Fn() -> bool + Send>>,
    http: reqwest::Client,
    runtime: tokio::runtime::Runtime,
}

impl Client {
    #[cfg(test)]
    fn open(profile: &Path, source: &str) -> Result<Self> {
        let client = Self::load(profile, source)?;
        client.check()?;
        Ok(client)
    }

    // Loading the reviewed files does not establish server permission. A
    // fresh queue can only be initialized after successful discovery.
    pub(super) fn load(profile: &Path, source: &str) -> Result<Self> {
        let profile = std::path::absolute(profile).map_err(|_| INVALID_PROFILE)?;
        let (bytes, connection) = read(&profile, false)?;
        let mut link: Link = serde_json::from_slice(&bytes).map_err(|_| INVALID_PROFILE)?;
        link.validate().map_err(|_| INVALID_PROFILE)?;
        link.grant_file = profile
            .parent()
            .ok_or(INVALID_PROFILE)?
            .join(link.grant_file);
        let (bytes, credential) = read(&link.grant_file, true)?;
        let grant: Grant = serde_json::from_slice(&bytes).map_err(|_| INVALID_PROFILE)?;
        grant.plugin_data.validate().map_err(|_| EXPIRED)?;
        if !integrations::is_token(&grant.token) || !plugin_only(&grant.operations) {
            return Err(INVALID_PROFILE);
        }
        if grant.plugin_data.source != source || grant.plugin_data.daemon_id != link.id {
            return Err(MISMATCH);
        }
        Ok(Self {
            canonical: profile.canonicalize().map_err(|_| INVALID_PROFILE)?,
            profile,
            link,
            writable: Cell::new(grant.operations.contains(&Operation::PluginWrite)),
            grant,
            files: [connection, credential],
            receipts: Cell::new(false),
            retired: Cell::new(false),
            live: Arc::new(AtomicBool::new(true)),
            approved: None,
            http: http_client().map_err(|_| UNAVAILABLE)?,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| UNAVAILABLE)?,
        })
    }

    pub(super) fn binding(&self) -> &Binding {
        &self.grant.plugin_data
    }

    pub(super) fn receipts(&self) -> bool {
        self.receipts.get()
    }

    // The postflight discovery on a successful get already refreshed this
    // permit. It can only narrow during the lifetime of the client.
    pub(super) fn writable(&self) -> bool {
        self.writable.get()
    }

    // Include both files' identities and digests, but persist neither
    // their contents nor the bearer credential in the queue.
    pub(super) fn stamp(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(b"orbmux-plugin-queue-v1\0");
        hash.update(self.canonical.as_os_str().as_encoded_bytes());
        for (dev, ino, digest) in self.files {
            hash.update(dev.to_be_bytes());
            hash.update(ino.to_be_bytes());
            hash.update(digest);
        }
        format!("{:x}", hash.finalize())
    }

    pub(crate) fn guard(&mut self, live: Arc<AtomicBool>) {
        self.live = live;
    }

    pub(crate) fn review_source(&mut self, verify: impl Fn() -> bool + Send + 'static) {
        self.approved = Some(Box::new(verify));
    }

    pub(crate) fn review(&self) -> Review {
        let binding = &self.grant.plugin_data;
        Review {
            host: self.link.host.clone(),
            daemon: self.link.id,
            workspace: binding.scope.strip_prefix("workspace:").map(str::to_owned),
            workspace_id: binding.workspace_id,
            source: binding.source.clone(),
            namespace: binding.namespace.clone(),
            epoch: binding.epoch,
            expires_at: binding.expires_at,
            writable: self.writable.get(),
            files: self.files,
        }
    }

    pub(super) fn validate_local(&self) -> Result<()> {
        if self.retired.get() {
            return Err(EXPIRED);
        }
        self.local_check().inspect_err(|_| self.retired.set(true))
    }

    fn local_check(&self) -> Result<()> {
        if self.profile.canonicalize().map_err(|_| INVALID_PROFILE)? != self.canonical
            || read(&self.profile, false)?.1 != self.files[0]
            || read(&self.link.grant_file, true)?.1 != self.files[1]
        {
            return Err(MISMATCH);
        }
        if self.approved.as_ref().is_some_and(|verify| !verify()) {
            return Err("Plugin approval changed · review the source again");
        }
        self.grant.plugin_data.validate().map_err(|_| EXPIRED)?;
        if !self.live.load(Ordering::Acquire) {
            return Err(EXPIRED);
        }
        Ok(())
    }

    fn request<T: DeserializeOwned>(&self, request: RequestBuilder, limit: usize) -> Result<T> {
        self.validate_local()?;
        let data = self.runtime.block_on(async {
            let mut response = request
                .bearer_auth(&self.grant.token)
                .header(EXPECTED, self.link.id.to_string())
                .timeout(Duration::from_secs(1))
                .send()
                .await
                .map_err(transport)?;
            match response.status() {
                StatusCode::OK => (),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Err(EXPIRED),
                StatusCode::NOT_FOUND => return Err(UNSUPPORTED),
                StatusCode::CONFLICT => return Err(MISMATCH),
                _ => return Err(UNAVAILABLE),
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(transport)? {
                if bytes.len() + chunk.len() > limit {
                    return Err(PROTOCOL);
                }
                bytes.extend_from_slice(&chunk);
            }
            let body: Envelope<T> = serde_json::from_slice(&bytes).map_err(|_| PROTOCOL)?;
            if body.version != 1 {
                return Err(UNSUPPORTED);
            }
            Ok(body.data)
        });
        // A timeout cannot override local revocation or expiry while we waited.
        self.validate_local()?;
        data
    }

    /// Every read permit is checked afresh. A downgraded or read-only review
    /// stays read-only even if the authority later advertises more rights.
    pub(crate) fn check(&self) -> Result<bool> {
        self.permit("capabilities")
    }

    fn permit(&self, action: &str) -> Result<bool> {
        let info = self.discover().inspect_err(|&err| {
            if err != OFFLINE {
                self.retired.set(true);
            }
        })?;
        self.receipts.set(info.plugin_receipts);
        if action == "watch" && !info.plugin_watch || action == "apply" && !info.plugin_receipts {
            return Err(UNSUPPORTED);
        }
        Ok(self.writable.get())
    }

    fn discover(&self) -> Result<Discovery> {
        let address = self.link.address;
        let info: Discovery = self.request(
            self.http
                .get(format!("http://{address}/api/v1/capabilities")),
            MAX_RESPONSE,
        )?;
        if !info.plugin_operations.contains(&Operation::PluginRead) {
            return Err(UNSUPPORTED);
        }
        if info.orb.as_ref() != Some(&Node::new(&self.link.host, self.link.id))
            || info.plugin_data.as_ref() != Some(&self.grant.plugin_data)
        {
            return Err(MISMATCH);
        }
        if !plugin_only(&info.operations) {
            return Err(EXPIRED);
        }
        let write = self.writable.get() && info.operations.contains(&Operation::PluginWrite);
        if write && !info.plugin_operations.contains(&Operation::PluginWrite) {
            return Err(UNSUPPORTED);
        }
        self.writable.set(write);
        Ok(info)
    }

    fn operation<T: DeserializeOwned, R>(
        &self,
        action: &str,
        payload: Value,
        decode: impl FnOnce(T) -> Result<R>,
    ) -> Result<R> {
        let mutation = matches!(action, "apply" | "set" | "delete");
        if !self.permit(action)? && mutation {
            return Err(READ_ONLY);
        }
        let address = self.link.address;
        let request = self
            .http
            .post(format!("http://{address}/api/v1/plugin-data/{action}"))
            .json(&payload);
        let limit = if action == "watch" {
            MAX_WATCH_RESPONSE
        } else {
            MAX_RESPONSE
        };
        // Validate the response before the second discovery, so a failed
        // postflight cannot hide a denied request or mismatched receipt.
        let result = self.request(request, limit).and_then(decode);
        if let Err(message) = result
            && message != OFFLINE
        {
            if message == EXPIRED && mutation && matches!(self.permit(action), Ok(false)) {
                return Err(READ_ONLY);
            }
            self.retired.set(true);
            return Err(message);
        }
        // A revocation racing even a lost reply must win. Retain the same
        // operation ID if the connection failed before reconciliation.
        if !self.permit(action)? && mutation {
            return Err(READ_ONLY);
        }
        result
    }

    fn ordinary<R>(
        &self,
        action: &str,
        payload: Value,
        decode: impl FnOnce(Reply) -> Result<R>,
    ) -> Result<R> {
        self.operation(action, payload, |response: Reply| {
            if response.binding != self.grant.plugin_data {
                return Err(MISMATCH);
            }
            if response.revision.is_some_and(|r| r > backend::MAX_REVISION) {
                return Err(PROTOCOL);
            }
            decode(response)
        })
    }

    pub(crate) fn get(&self, key: &str) -> Result<Option<Record>> {
        if !backend::valid_key(key) {
            return Err("Invalid shared storage key");
        }
        self.ordinary(
            "get",
            json!({"binding":self.grant.plugin_data,"key":key}),
            |response| record(&response.status, response.revision, response.value),
        )
    }

    pub(super) fn watch(
        &self,
        cursors: &BTreeMap<String, Option<u64>>,
    ) -> Result<BTreeMap<String, WatchUpdate>> {
        if !(1..=MAX_WATCH_KEYS).contains(&cursors.len())
            || cursors.iter().any(|(key, after)| {
                !backend::valid_key(key) || after.is_some_and(|n| n > backend::MAX_REVISION)
            })
        {
            return Err("Invalid shared watch cursors");
        }
        let input: Vec<_> = cursors
            .iter()
            .map(|(key, after)| json!({"key":key, "after":after}))
            .collect();
        self.ordinary(
            "watch",
            json!({"binding":self.grant.plugin_data,"cursors":input}),
            |reply| Self::watch_batch(reply, cursors),
        )
    }

    fn watch_batch(
        reply: Reply,
        cursors: &BTreeMap<String, Option<u64>>,
    ) -> Result<BTreeMap<String, WatchUpdate>> {
        if reply.status == "unavailable" {
            return Err(UNAVAILABLE);
        }
        let updates = reply.updates.ok_or(PROTOCOL)?;
        if reply.status != "ok" || updates.len() != cursors.len() {
            return Err(PROTOCOL);
        }
        // Validate the entire batch before making any one record observable.
        let mut batch = BTreeMap::new();
        for Update {
            key,
            status,
            revision,
            value,
        } in updates
        {
            let after = *cursors.get(&key).ok_or(PROTOCOL)?;
            if revision > backend::MAX_REVISION {
                return Err(PROTOCOL);
            }
            let update = match status.as_str() {
                "unchanged" if value.is_none() && after == Some(revision) => WatchUpdate::Unchanged,
                "gap" if value.is_none() && after.is_some() => WatchUpdate::Gap,
                _ => {
                    let row = record(&status, Some(revision), value)?;
                    if after.is_some_and(|n| revision > n + 1) {
                        WatchUpdate::Gap
                    } else {
                        WatchUpdate::Snapshot(row)
                    }
                }
            };
            if batch.insert(key, update).is_some() {
                return Err(PROTOCOL);
            }
        }
        Ok(batch)
    }

    fn mutation(&self, key: &str, value: &Option<Value>, expected: u64) -> Result<Value> {
        if !backend::valid_key(key) || expected > backend::MAX_REVISION {
            return Err(REJECTED);
        }
        let mut payload =
            json!({"binding":self.grant.plugin_data,"key":key,"expected_revision":expected});
        if let Some(value) = value {
            backend::bounded_value(value).ok_or(REJECTED)?;
            payload["value"] = value.clone();
        }
        Ok(payload)
    }

    pub(crate) fn commit(&self, key: &str, value: Option<Value>, expected: u64) -> Result<Change> {
        let payload = self.mutation(key, &value, expected)?;
        let action = if value.is_some() { "set" } else { "delete" };
        self.ordinary(action, payload, |response| {
            match (response.status.as_str(), response.revision) {
                ("committed", Some(revision)) if revision == expected + 1 => {
                    Ok(Change::Committed(Record { revision, value }))
                }
                ("conflict", Some(revision)) if revision != expected => {
                    Ok(Change::Conflict(revision))
                }
                ("rejected", _) => Ok(Change::Rejected),
                ("unavailable", _) => Err(UNAVAILABLE),
                _ => Err(PROTOCOL),
            }
        })
    }

    pub(super) fn apply(
        &self,
        key: &str,
        value: Option<Value>,
        expected: u64,
        operation_id: Uuid,
        issued_at: u64,
    ) -> Result<Change> {
        if operation_id.is_nil() {
            return Err(REJECTED);
        }
        let mut payload = self.mutation(key, &value, expected)?;
        payload["operation_id"] = json!(operation_id);
        payload["issued_at"] = json!(issued_at);
        let mut refused = false;
        let result = self.operation("apply", payload, |reply: Receipt| {
            if reply.binding != self.grant.plugin_data {
                return Err(MISMATCH);
            }
            if reply.operation_id != operation_id
                || reply.issued_at != issued_at
                || reply.revision > backend::MAX_REVISION
            {
                return Err(PROTOCOL);
            }
            refused = reply.status != "committed";
            match (reply.status.as_str(), reply.revision) {
                ("committed", revision) if revision == expected + 1 => {
                    Ok(Change::Committed(Record { revision, value }))
                }
                ("conflict", revision) if revision != expected => Ok(Change::Conflict(revision)),
                ("expired" | "mismatch", 0) => Ok(Change::Uncertain),
                ("rejected", 0) => Ok(Change::Rejected),
                ("unavailable", 0) => Err(UNAVAILABLE),
                _ => Err(PROTOCOL),
            }
        });
        // Never retry a known refusal automatically, even if the final
        // access check disconnected. Do not expose an unverified revision.
        match result {
            Err(OFFLINE) if refused => Ok(Change::Uncertain),
            other => other,
        }
    }
}

#[cfg(test)]
mod tests;
