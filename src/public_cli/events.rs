//! Streaming transport for the public events command.
use super::{
    Connection, ConnectionOptions, Failure, Result, decode_response, envelope, valid_thread,
};
use crate::config::address_parts;
use clap::{Args, Subcommand};
use reqwest::{Client, StatusCode, header};
use serde_json::Value;
use std::{
    io::{self, Write},
    time::Duration,
};

const MAX_RECORD_BYTES: usize = 64 * 1024 * 1024;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Subscribe to public thread changes. Save each cursor after processing the record.
    Subscribe(Subscribe),
}

#[derive(Args)]
pub(crate) struct Subscribe {
    #[command(flatten)]
    pub(super) connection: ConnectionOptions,
    #[command(flatten)]
    mode: Mode,
    #[arg(long, default_value="jsonl", value_parser=["jsonl"])]
    format: String,
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct Mode {
    /// Follow changes from now on.
    #[arg(long)]
    live: bool,
    /// Start with the visible threads and their continuation cursor.
    #[arg(long)]
    snapshot: bool,
    /// Replay changes after this opaque cursor, then continue live.
    #[arg(long, value_name="CURSOR", value_parser=clap::builder::NonEmptyStringValueParser::new())]
    after: Option<String>,
}

pub(super) async fn subscribe(base: &str, connection: &Connection, args: Subscribe) -> Result<()> {
    let query = match &args.mode.after {
        Some(cursor) => ("after", cursor.as_str()),
        None if args.mode.snapshot => ("mode", "snapshot"),
        None => ("mode", "live"),
    };
    // A total request timeout would disconnect healthy, long-running streams.
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| Failure::Transport)?;
    let mut reply = connection
        .authorize(client.get(format!("{base}/events")))
        .query(&[query])
        .send()
        .await
        .map_err(|_| Failure::Transport)?;
    if reply.status() != StatusCode::OK {
        decode_response(reply).await?;
        return Err(Failure::Protocol);
    }
    if !reply
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.split(';').next() == Some("application/x-ndjson"))
    {
        return Err(Failure::Protocol);
    }

    // Chunks may split a Unicode code point or contain several records.
    let mut line = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|_| Failure::StreamEnded)? {
        for piece in chunk.split_inclusive(|&byte| byte == b'\n') {
            if line.len() + piece.len() > MAX_RECORD_BYTES {
                return Err(Failure::Protocol);
            }
            line.extend_from_slice(piece);
            if !line.ends_with(b"\n") {
                continue;
            }
            if !line.trim_ascii().is_empty() {
                let body = envelope(None, &line)?;
                if !valid_record(&body["data"]) {
                    return Err(Failure::Protocol);
                }
                let mut out = io::stdout().lock();
                if let Err(e) = writeln!(out, "{body}").and_then(|_| out.flush()) {
                    if e.kind() == io::ErrorKind::BrokenPipe {
                        return Ok(());
                    }
                    return Err(Failure::Transport);
                }
            }
            line.clear();
        }
    }
    // A subscription has no normal end. Never publish an unterminated record.
    Err(Failure::StreamEnded)
}

fn valid_record(data: &Value) -> bool {
    let nonempty = |key: &str| data[key].as_str().is_some_and(|s| !s.is_empty());
    if !nonempty("cursor") || !nonempty("kind") {
        return false;
    }
    match data["kind"].as_str() {
        Some("ready") => true,
        Some("snapshot") => data["threads"]
            .as_array()
            .is_some_and(|rows| rows.iter().all(valid_thread)),
        _ => {
            // Change kinds can grow within v1. Validate their common identity
            // and any supplied row without filtering unfamiliar fields.
            nonempty("id")
                && data["thread"]
                    .as_str()
                    .is_some_and(|key| address_parts(key).is_ok())
                && data
                    .get("row")
                    .is_none_or(|row| valid_thread(row) && row["thread"] == data["thread"])
        }
    }
}
