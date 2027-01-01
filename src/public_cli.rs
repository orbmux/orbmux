//! A client of the public v1 contract. Scoped commands need neither a local
//! operator config nor a working checkout. No privileged fallback or redirects.
mod bindings;
mod checkout;
mod events;
mod queue;

use crate::{
    config::{self, address_parts},
    integrations::{self, Operation},
    mesh::{EXPECTED, Link, MAX_HOPS},
    model::check_text,
    protocol::http_client,
};
use clap::{Args, Subcommand, ValueEnum};
use reqwest::{RequestBuilder, StatusCode};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read},
    net::SocketAddr,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Discover public v1 operations available to this credential.
    Capabilities(Options),
    /// Query public thread summaries.
    #[command(subcommand)]
    Threads(Threads),
    /// Inspect the selected route and observed paths to each visible host.
    Routes {
        /// Display only this execution host.
        #[arg(long)]
        host: Option<String>,
        #[command(flatten)]
        options: Options,
    },
    /// Follow scoped public thread events as JSON Lines.
    #[command(subcommand)]
    Events(events::Command),
    /// Manage explicitly queued remote submissions on this orb.
    #[command(subcommand)]
    Queue(queue::Command),
    /// Manage project bindings and resolve editor targets.
    #[command(subcommand)]
    Bindings(bindings::Command),
    /// Read submitted messages and results on the selected execution thread.
    Conversation(bindings::Selection),
    /// Save stdin as a private unsent draft for review.
    Compose(Prompt),
    /// Submit new text from stdin to a selected thread or binding.
    Submit(Prompt),
}

#[derive(Subcommand)]
pub(crate) enum Threads {
    /// List visible threads, including last-known remote rows.
    List {
        #[arg(long, value_parser = ["parked","working","waiting_for_you","turn_finished","failed","interrupted","ready_for_review","done"])]
        status: Option<String>,
        #[command(flatten)]
        options: Options,
    },
}

#[derive(Args)]
pub(crate) struct Options {
    #[command(flatten)]
    connection: ConnectionOptions,
    #[arg(long, default_value="json", value_parser=["json"])]
    format: String,
}

#[derive(Args)]
struct ConnectionOptions {
    /// Direct loopback profile with a pinned host, orb ID and grant file.
    #[arg(long, value_name = "FILE", conflicts_with_all = ["grant_file", "address"])]
    profile: Option<PathBuf>,
    /// Private JSON from integration grant. Omit connection options for operator access.
    #[arg(long, value_name = "FILE", requires = "address")]
    grant_file: Option<PathBuf>,
    /// Granting orb's loopback listener.
    #[arg(long, value_name = "IP:PORT", requires = "grant_file")]
    address: Option<SocketAddr>,
}

#[derive(Args)]
pub(crate) struct Prompt {
    /// Read up to 16384 bytes of UTF-8, preserving line endings.
    #[arg(long, required = true)]
    stdin: bool,
    /// Reuse this UUID only when retrying the same action, thread and text.
    #[arg(long, value_name = "UUID")]
    operation_id: Option<String>,
    #[command(flatten)]
    selection: bindings::Selection,
}

pub(crate) enum Failure {
    Usage(&'static str),
    Authentication,
    Permission,
    Unavailable,
    Conflict,
    OperationConflict,
    QueueRejected,
    QueueUnavailable,
    QueueConflict,
    BindingUnavailable,
    BindingConflict,
    UnsupportedOperationId,
    WrongOrb,
    Transport,
    StreamEnded,
    Protocol,
    CursorExpired,
}

impl Failure {
    pub(crate) fn exit(self) -> ! {
        let (code, message) = match self {
            Self::Usage(reason) => (2, reason),
            Self::Authentication => (3, "Missing, invalid or revoked credentials"),
            Self::Permission => (4, "Operation unavailable to this credential"),
            Self::Unavailable => (5, "Thread unavailable on this orb"),
            Self::Conflict => (6, "Resolve the thread or host conflict before retrying"),
            Self::QueueRejected => (4, "This host rejects queued work"),
            Self::QueueUnavailable => (5, "Queue item unavailable"),
            Self::QueueConflict => (6, "Review the queue item before retrying"),
            Self::BindingUnavailable => (5, "Binding unavailable. Choose a thread with --thread"),
            Self::BindingConflict => (6, "Binding changed. Choose a thread with --thread"),
            Self::OperationConflict => (6, "Operation ID already used for a different request"),
            Self::UnsupportedOperationId => (8, "This orb does not advertise prompt operation IDs"),
            Self::WrongOrb => (6, "The orb identity does not match the selected profile"),
            Self::Transport => (
                7,
                "Connection failed. Check the thread before retrying a write",
            ),
            Self::StreamEnded => (
                7,
                "Event stream disconnected. Resume with --after and your last processed cursor",
            ),
            Self::Protocol => (8, "Unexpected public API response or server failure"),
            Self::CursorExpired => (9, "Event cursor expired. Restart with --snapshot"),
        };
        eprintln!("{message}");
        std::process::exit(code)
    }
}

type Result<T> = std::result::Result<T, Failure>;

struct Connection {
    address: SocketAddr,
    token: String,
    default_thread: Option<String>,
    expected: Option<(String, Uuid)>,
}

impl Connection {
    fn scoped(address: SocketAddr, path: &Path, expected: Option<(String, Uuid)>) -> Result<Self> {
        Ok(Self {
            address,
            token: integrations::read_token(path).map_err(|_| Failure::Authentication)?,
            default_thread: None,
            expected,
        })
    }

    async fn open(
        options: &ConnectionOptions,
        config: Option<PathBuf>,
        connect_only: bool,
    ) -> Result<Self> {
        if connect_only && (options.profile.is_some() || options.grant_file.is_some()) {
            return Err(Failure::Usage("Choose --connect or a scoped credential"));
        }
        if let Some(path) = &options.profile {
            let invalid = || Failure::Usage("Expected a valid direct loopback profile");
            let bytes = fs::read(path).map_err(|_| invalid())?;
            let link: Link = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
            link.validate().map_err(|_| invalid())?;
            let grant = path.parent().ok_or_else(invalid)?.join(link.grant_file);
            return Self::scoped(link.address, &grant, Some((link.host, link.id)));
        }
        match (options.address, &options.grant_file) {
            (Some(address), Some(path)) if address.ip().is_loopback() && address.port() != 0 => {
                Self::scoped(address, path, None)
            }
            (None, None) => {
                let path = match config {
                    Some(path) => path,
                    None => config::default_path()
                        .map_err(|_| Failure::Usage("Specify the orb configuration with -c"))?,
                };
                if let Some(profile) = config::profile(&path)
                    .map_err(|_| Failure::Usage("Could not load the operator configuration"))?
                {
                    config::verify(&profile).await.map_err(|error| {
                        if error.is::<config::WrongOrb>() {
                            return Failure::WrongOrb;
                        }
                        match error.downcast_ref::<reqwest::Error>() {
                            Some(e) if e.status() == Some(StatusCode::UNAUTHORIZED) => {
                                Failure::Authentication
                            }
                            Some(e) if e.is_connect() || e.is_timeout() => Failure::Transport,
                            _ => Failure::Protocol,
                        }
                    })?;
                    return Ok(Self {
                        address: profile.address,
                        token: profile.control_token,
                        default_thread: Some(profile.thread),
                        expected: None,
                    });
                }
                if connect_only {
                    return Err(Failure::Usage("--connect requires an operator profile"));
                }
                let config = orbmux_protocol::config::Config::load_identity(&path)
                    .map_err(|_| Failure::Usage("Could not load the operator configuration"))?;
                Ok(Self {
                    address: config.listen,
                    token: config.control_token,
                    default_thread: Some(config.thread),
                    expected: None,
                })
            }
            _ => Err(Failure::Usage(
                "Use --grant-file together with a loopback --address IP:PORT",
            )),
        }
    }

    fn authorize(&self, request: RequestBuilder) -> RequestBuilder {
        let request = request.bearer_auth(&self.token);
        match &self.expected {
            Some((_, id)) => request.header(EXPECTED, id.to_string()),
            None => request,
        }
    }

    fn check_orb(&self, orb: &Value) -> Result<()> {
        if let Some((host, id)) = &self.expected
            && (orb["host"].as_str() != Some(host.as_str()) || parse_id(&orb["id"]) != Some(*id))
        {
            return Err(Failure::WrongOrb);
        }
        Ok(())
    }

    fn check_target(&self, key: &str) -> Result<()> {
        let (host, _) =
            address_parts(key).map_err(|_| Failure::Usage("Expected --thread HOST/ID"))?;
        if self.expected.as_ref().is_some_and(|(name, _)| host != name) {
            return Err(Failure::Usage(
                "Select a thread on the direct profile's host",
            ));
        }
        Ok(())
    }
}

fn stdin_text() -> Result<String> {
    let invalid = || Failure::Usage("Expected nonblank UTF-8 input of at most 16384 bytes");
    let mut text = String::new();
    io::stdin()
        .lock()
        .take(16385)
        .read_to_string(&mut text)
        .map_err(|_| invalid())?;
    check_text(&text).map_err(|_| invalid())?;
    Ok(text)
}

async fn response(request: RequestBuilder) -> Result<Value> {
    let reply = request.send().await.map_err(|_| Failure::Transport)?;
    decode_response(reply).await
}

async fn decode_response(reply: reqwest::Response) -> Result<Value> {
    let status = reply.status();
    let bytes = reply.bytes().await.map_err(|_| Failure::Transport)?;
    envelope(Some(status), &bytes)
}

// An established event stream carries terminal errors inside the envelope.
fn envelope(status: Option<StatusCode>, bytes: &[u8]) -> Result<Value> {
    let body: Value = serde_json::from_slice(bytes).map_err(|_| Failure::Protocol)?;
    if body["version"] != 1 || body.get("data").is_some() == body.get("error").is_some() {
        return Err(Failure::Protocol);
    }
    if matches!(status, None | Some(StatusCode::OK)) && body["data"].is_object() {
        return Ok(body);
    }
    // Never echo a server-supplied diagnostic, even from a loopback listener.
    Err(match (status, body["error"]["code"].as_str()) {
        (Some(StatusCode::BAD_REQUEST) | None, Some("invalid_request")) => {
            Failure::Usage("Invalid request")
        }
        (Some(StatusCode::UNAUTHORIZED) | None, Some("unauthorized")) => Failure::Authentication,
        (Some(StatusCode::FORBIDDEN) | None, Some("forbidden")) => Failure::Permission,
        (Some(StatusCode::FORBIDDEN), Some("queue_rejected")) => Failure::QueueRejected,
        (Some(StatusCode::NOT_FOUND), Some("queue_unavailable")) => Failure::QueueUnavailable,
        (Some(StatusCode::CONFLICT), Some("queue_conflict")) => Failure::QueueConflict,
        (Some(StatusCode::NOT_FOUND), Some("binding_unavailable")) => Failure::BindingUnavailable,
        (Some(StatusCode::CONFLICT), Some("binding_conflict")) => Failure::BindingConflict,
        (Some(StatusCode::NOT_FOUND) | None, Some("thread_unavailable")) => Failure::Unavailable,
        (Some(StatusCode::CONFLICT) | None, Some("thread_conflict" | "ambiguous_host")) => {
            Failure::Conflict
        }
        (Some(StatusCode::CONFLICT) | None, Some("operation_conflict")) => {
            Failure::OperationConflict
        }
        (Some(StatusCode::GONE) | None, Some("cursor_expired")) => Failure::CursorExpired,
        (Some(StatusCode::SERVICE_UNAVAILABLE) | None, Some("route_unavailable")) => {
            Failure::Transport
        }
        _ => Failure::Protocol,
    })
}

fn valid_thread(row: &Value) -> bool {
    row["thread"].is_string() && row["status"].is_string()
}

fn parse_id(value: &Value) -> Option<Uuid> {
    Uuid::parse_str(value.as_str()?).ok()
}

fn valid_route(row: &Value, source: &Value) -> bool {
    let (Some(id), Some(online), Some(selected), Some(paths)) = (
        parse_id(&row["id"]),
        row["online"].as_bool(),
        row.get("selected"),
        row["paths"].as_array(),
    ) else {
        return false;
    };
    if id.is_nil() || paths.is_empty() {
        return false;
    }

    let mut any_online = false;
    let mut selected_online = false;
    for candidate in paths {
        let (Some(hops), Some(live)) =
            (candidate["path"].as_array(), candidate["online"].as_bool())
        else {
            return false;
        };
        if hops.len() > MAX_HOPS + 1
            || hops.first() != Some(source)
            || hops.last() != Some(&row["host"])
            || hops.iter().enumerate().any(|(i, name)| {
                !name.as_str().is_some_and(config::valid_id) || hops[..i].contains(name)
            })
        {
            return false;
        }
        if live {
            any_online = true;
            selected_online |= &candidate["path"] == selected;
        }
    }
    if online {
        selected_online
    } else {
        !any_online && selected.is_null()
    }
}

pub(crate) async fn run(
    command: Command,
    config: Option<PathBuf>,
    thread: Option<String>,
    connect_only: bool,
) -> Result<()> {
    let operation_id = match &command {
        Command::Compose(prompt) | Command::Submit(prompt) => prompt.operation_id.as_deref(),
        Command::Queue(queue) => queue.operation_id(),
        _ => None,
    }
    .map(|raw| {
        Uuid::parse_str(raw)
            .ok()
            .filter(|id| !id.is_nil())
            .ok_or(Failure::Usage("Expected a non-nil UUID for --operation-id"))
    })
    .transpose()?;
    let (operation, options) = match &command {
        Command::Capabilities(options) => (Operation::Discovery, &options.connection),
        Command::Threads(Threads::List { options, .. }) => {
            (Operation::Threads, &options.connection)
        }
        Command::Routes { options, host } => {
            if host.as_deref().is_some_and(|name| !config::valid_id(name)) {
                return Err(Failure::Usage("Expected --host HOST"));
            }
            (Operation::Routes, &options.connection)
        }
        Command::Events(events::Command::Subscribe(args)) => (Operation::Events, &args.connection),
        Command::Queue(queue) => (Operation::Queue, queue.connection(thread.as_deref())?),
        Command::Bindings(args) => (Operation::Bindings, args.connection()?),
        Command::Conversation(selection) => (Operation::Conversation, selection.connection()),
        Command::Compose(prompt) => (Operation::Compose, prompt.selection.connection()),
        Command::Submit(prompt) => (Operation::Submit, prompt.selection.connection()),
    };
    let connection = Connection::open(options, config, connect_only).await?;
    let http = http_client().map_err(|_| Failure::Transport)?;
    let base = format!("http://{}/api/v1", connection.address);
    let get = |path: &str| connection.authorize(http.get(format!("{base}/{path}")));
    let binding = match &command {
        Command::Bindings(args) => Some(args.request(thread.as_deref(), &connection)?),
        Command::Conversation(selection)
        | Command::Compose(Prompt { selection, .. })
        | Command::Submit(Prompt { selection, .. })
            if thread.is_none() =>
        {
            selection.request(&connection)?
        }
        _ => None,
    };
    let target = match operation {
        _ if binding.is_some() => None,
        // A queue profile pins the origin. Its target runs on another orb.
        Operation::Queue => thread.as_deref(),
        Operation::Discovery | Operation::Threads | Operation::Events | Operation::Routes => {
            if thread.is_some() {
                return Err(Failure::Usage("--thread applies to a single thread"));
            }
            None
        }
        _ => {
            let key = match operation {
                Operation::Submit => thread.as_deref(),
                _ => thread.as_deref().or(connection.default_thread.as_deref()),
            }
            .ok_or(Failure::Usage("Specify --thread HOST/ID"))?;
            connection.check_target(key)?;
            Some(key)
        }
    };

    let caps = response(get("capabilities")).await?;
    connection.check_orb(&caps["data"]["orb"])?;
    let operations = caps["data"]["operations"]
        .as_array()
        .ok_or(Failure::Protocol)?;
    if !operations.iter().all(Value::is_string)
        || !operations.iter().any(|op| op == "capabilities.read")
    {
        return Err(Failure::Protocol);
    }
    let name = operation.to_possible_value().expect("public operation");
    if !operations.iter().any(|op| op == name.get_name()) {
        return Err(Failure::Permission);
    }
    let resolved = match binding {
        Some(request) => {
            if !operations.iter().any(|op| op == "bindings.resolve") {
                return Err(Failure::Permission);
            }
            Some(
                request
                    .send(&http, &base, &connection, &caps["data"])
                    .await?,
            )
        }
        None => None,
    };
    let output = match command {
        Command::Capabilities(_) => caps,
        Command::Bindings(_) => resolved.expect("binding request"),
        Command::Queue(queue) => {
            queue
                .run(&http, &base, &connection, operations, target, operation_id)
                .await?
        }
        Command::Events(events::Command::Subscribe(args)) => {
            return events::subscribe(&base, &connection, args).await;
        }
        Command::Routes { host, .. } => {
            let mut list = response(get("routes")).await?;
            let rows = list["data"]["routes"]
                .as_array_mut()
                .ok_or(Failure::Protocol)?;
            let source = &caps["data"]["orb"]["host"];
            if !rows.iter().all(|row| valid_route(row, source)) {
                return Err(Failure::Protocol);
            }
            if let Some(host) = host {
                rows.retain(|row| row["host"] == host);
            }
            list
        }
        Command::Threads(Threads::List { status, .. }) => {
            let mut list = response(get("threads")).await?;
            let rows = list["data"]["threads"]
                .as_array_mut()
                .ok_or(Failure::Protocol)?;
            if !rows.iter().all(valid_thread) {
                return Err(Failure::Protocol);
            }
            if let Some(status) = status {
                rows.retain(|row| row["status"] == status);
            }
            list
        }
        Command::Conversation(_) => {
            let query = bindings::guard(target, resolved);
            let reply = response(get("conversation").query(&query)).await?;
            if reply["data"]["thread"] != query["thread"] || !reply["data"]["messages"].is_array() {
                return Err(Failure::Protocol);
            }
            reply
        }
        Command::Compose(_) | Command::Submit(_) => {
            if operation_id.is_some() && caps["data"]["prompt_operation_ids"] != true {
                return Err(Failure::UnsupportedOperationId);
            }
            let (path, state) = if operation == Operation::Compose {
                ("compose", "draft")
            } else {
                ("submit", "queued")
            };
            let mut body = bindings::guard(target, resolved);
            body["text"] = json!(stdin_text()?);
            if let Some(id) = operation_id {
                body["operation_id"] = json!(id);
            }
            let request = connection
                .authorize(http.post(format!("{base}/{path}")))
                .json(&body);
            let receipt = response(request).await?;
            if receipt["data"]["thread"] != body["thread"]
                || receipt["data"]["state"] != state
                || operation_id
                    .is_some_and(|id| parse_id(&receipt["data"]["operation_id"]) != Some(id))
            {
                return Err(Failure::Protocol);
            }
            receipt
        }
    };
    println!("{output}");
    Ok(())
}
