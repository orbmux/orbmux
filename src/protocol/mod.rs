//! Shared types for operator RPCs, separate from the scoped public API.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod catalog;
pub mod checkout;
pub mod commands;
pub mod excerpts;
pub mod hosts;
pub mod provider {
    pub use super::commands;
    pub use crate::model::lifecycle::ReplyAction as Decision;
    use crate::model::lifecycle::RequestId;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize)]
    pub struct RequestReply {
        pub turn_id: String,
        pub id: RequestId,
        #[serde(flatten)]
        pub decision: Decision,
    }
}

pub const EXPECTED: &str = "x-orbmux-expected-id";
pub const MAX_HOPS: usize = 8;

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
pub struct Node {
    pub host: String,
    pub id: Uuid,
}

impl Node {
    pub fn new(host: &str, id: Uuid) -> Self {
        Self {
            host: host.into(),
            id,
        }
    }
}

pub mod pairs {
    use serde::{Deserialize, Serialize};
    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct Change {
        pub first: String,
        pub second: String,
        pub paired: bool,
    }
}
pub mod sessions {
    pub mod archive {
        use serde::{Deserialize, Serialize};
        pub const PATH: &str = "/sessions/archive";

        #[derive(Deserialize, Serialize)]
        #[serde(deny_unknown_fields)]
        pub struct Change {
            pub session: String,
            pub archived: bool,
        }
    }
    pub mod directory {
        use serde::{Deserialize, Serialize};
        use std::path::PathBuf;
        pub const PATH: &str = "/sessions/directory";

        #[derive(Deserialize, Serialize)]
        #[serde(deny_unknown_fields)]
        pub struct Change {
            pub session: String,
            pub previous: Option<PathBuf>,
            pub directory: String,
        }
    }
    pub mod delete {
        use serde::{Deserialize, Serialize};
        use std::collections::{BTreeMap, BTreeSet};
        use uuid::Uuid;
        pub const PATH: &str = "/sessions/delete/v2";
        pub const STEP_PATH: &str = "/sessions/delete/members";

        #[derive(Serialize, Deserialize)]
        #[serde(tag = "action", rename_all = "snake_case")]
        pub enum Decision {
            Preview,
            Confirm { confirmation: Uuid },
            Cancel { confirmation: Uuid },
        }

        #[derive(Serialize, Deserialize)]
        pub struct Request {
            pub session: String,
            #[serde(flatten)]
            pub decision: Decision,
        }

        #[derive(Serialize, Deserialize)]
        pub struct Progress {
            pub session: String,
            pub name: String,
            pub members: BTreeMap<String, Vec<String>>,
            pub acknowledged: BTreeSet<String>,
            pub pending_hosts: Vec<String>,
            pub complete: bool,
            pub confirmation: Option<Uuid>,
            pub error: Option<String>,
            pub impact: String,
        }
    }
}

pub fn http_client() -> anyhow::Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(5))
        .build()?)
}

/// An explicit rejection can be corrected. A gateway or transport failure
/// can also mean the operation succeeded and only its response was lost.
#[derive(Debug)]
pub struct Rejected(String);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Rejected {}

pub async fn body(request: reqwest::RequestBuilder) -> anyhow::Result<String> {
    let response = request.send().await?;
    let status = response.status();
    let body = response.text().await?;
    if !status.is_success() {
        let message = format!("orb returned {status}: {body}");
        if status.is_client_error() && status != reqwest::StatusCode::REQUEST_TIMEOUT {
            return Err(Rejected(message).into());
        }
        anyhow::bail!(message);
    }
    Ok(body)
}

pub async fn json<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> anyhow::Result<T> {
    Ok(serde_json::from_str(&body(request).await?)?)
}

/// Operator traffic uses its own namespace. Scoped public API grants cannot
/// open an operator session.
pub const OPERATOR: &str = "/operator/v1";
pub const INFO: &str = "/info";
pub const OPERATOR_VERSION: u8 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub address: std::net::SocketAddr,
    pub thread: String,
    pub control_token: String,
}

impl Connection {
    pub fn validate(&self) -> anyhow::Result<()> {
        crate::config::address_parts(&self.thread)?;
        anyhow::ensure!(
            self.address.ip().is_loopback() && self.address.port() != 0,
            "use a fixed loopback endpoint and an SSH tunnel between machines"
        );
        anyhow::ensure!(
            !crate::integrations::is_token(&self.control_token)
                && self.control_token.len() >= 16
                && self.control_token.bytes().all(|c| c.is_ascii_graphic()),
            "invalid operator token"
        );
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
pub struct OperatorInfo {
    pub version: u8,
    pub thread: String,
    pub provider: crate::model::Provider,
    pub workspace: std::path::PathBuf,
    pub has_children: bool,
    pub ancestors: Vec<String>,
}
