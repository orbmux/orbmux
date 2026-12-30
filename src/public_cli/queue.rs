//! Queue operations always address the originating daemon.
use super::{
    Connection, ConnectionOptions, Failure, Options, Result, parse_id, response, stdin_text,
};
use crate::{config::address_parts, model::check_text};
use clap::{Args, Subcommand};
use reqwest::Client;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Queue a new submission from stdin for an explicit remote --thread.
    Add {
        #[command(flatten)]
        item: Item,
        /// Read up to 16384 bytes of UTF-8, preserving line endings.
        #[arg(long, required = true)]
        stdin: bool,
        /// Expire after this many seconds, up to 30 days.
        #[arg(long, value_name="SECONDS", default_value_t=86400, value_parser=clap::value_parser!(u64).range(1..=2592000))]
        ttl: u64,
    },
    /// List visible queue items without prompt text.
    List(Options),
    /// Review one item including any retained text as the local operator.
    Show(Item),
    /// Attempt delivery using the original submission ID.
    Release(Item),
    /// Cancel an unsent submission.
    Cancel(Item),
}

#[derive(Args)]
pub(crate) struct Item {
    /// Stable non-nil UUID for this submission.
    #[arg(long, value_name = "UUID")]
    operation_id: String,
    #[command(flatten)]
    options: Options,
}

impl Command {
    pub(super) fn operation_id(&self) -> Option<&str> {
        match self {
            Self::Add { item, .. }
            | Self::Show(item)
            | Self::Release(item)
            | Self::Cancel(item) => Some(&item.operation_id),
            Self::List(_) => None,
        }
    }

    pub(super) fn connection(&self, thread: Option<&str>) -> Result<&ConnectionOptions> {
        if matches!(self, Self::Add { .. }) {
            let key = thread.ok_or(Failure::Usage("Specify --thread HOST/ID"))?;
            address_parts(key).map_err(|_| Failure::Usage("Expected --thread HOST/ID"))?;
        } else if thread.is_some() {
            return Err(Failure::Usage("--thread applies only to queue add"));
        }
        let options = match self {
            Self::List(options) => options,
            Self::Add { item, .. }
            | Self::Show(item)
            | Self::Release(item)
            | Self::Cancel(item) => &item.options,
        };
        if matches!(self, Self::Show(_))
            && (options.connection.profile.is_some() || options.connection.grant_file.is_some())
        {
            return Err(Failure::Permission);
        }
        Ok(&options.connection)
    }

    pub(super) async fn run(
        self,
        http: &Client,
        base: &str,
        connection: &Connection,
        operations: &[Value],
        target: Option<&str>,
        id: Option<Uuid>,
    ) -> Result<Value> {
        if matches!(self, Self::Add { .. } | Self::Release(_))
            && !operations.iter().any(|op| op == "prompts.submit")
        {
            return Err(Failure::Permission);
        }
        let path = format!("{base}/queue");
        let request = match self {
            Self::List(_) => http.get(path),
            Self::Add { ttl, .. } => http.post(path).json(&json!({
                "thread":target, "operation_id":id, "ttl_seconds":ttl, "text":stdin_text()?
            })),
            Self::Show(_) | Self::Release(_) | Self::Cancel(_) => {
                let action = match self {
                    Self::Show(_) => "show",
                    Self::Release(_) => "release",
                    _ => "cancel",
                };
                http.post(format!("{path}/{action}"))
                    .json(&json!({"operation_id":id}))
            }
        };
        let reply = response(connection.authorize(request)).await?;
        let data = &reply["data"];
        let valid = match self {
            Self::List(_) => data["items"]
                .as_array()
                .is_some_and(|rows| rows.iter().all(|row| valid_item(row, false))),
            _ => {
                valid_item(data, matches!(self, Self::Show(_)))
                    && parse_id(&data["operation_id"]) == id
                    && target.is_none_or(|key| data["thread"] == key)
            }
        };
        if !valid {
            return Err(Failure::Protocol);
        }
        Ok(reply)
    }
}

fn valid_item(row: &Value, show: bool) -> bool {
    let (Some(created), Some(expires)) = (row["created_at"].as_u64(), row["expires_at"].as_u64())
    else {
        return false;
    };
    let address = |name: &str| {
        row[name]
            .as_str()
            .is_some_and(|key| address_parts(key).is_ok())
    };
    let uuid = |name: &str| parse_id(&row[name]).is_some_and(|id| !id.is_nil());
    let text = row.get("text");
    let text_ok = match row["state"].as_str() {
        Some("held" | "pending" | "blocked") => text.is_some() == show,
        // Expiry can remove the input before a delivery outcome is known.
        Some("sending" | "uncertain") => true,
        Some("delivered" | "cancelled" | "expired") => text.is_none(),
        _ => false,
    };
    expires > created
        && uuid("operation_id")
        && uuid("destination_id")
        && address("thread")
        && address("session")
        && matches!(row["policy"].as_str(), Some("auto" | "review"))
        && text_ok
        && text.is_none_or(|value| show && value.as_str().is_some_and(|s| check_text(s).is_ok()))
}
