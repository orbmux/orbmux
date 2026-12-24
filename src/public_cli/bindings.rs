//! Editor selection is opt-in. Choose the highest priority input once and
//! carry the resolved identity through the subsequent read or prompt.
use super::{Connection, ConnectionOptions, Failure, Options, Result, checkout, response};
use crate::{bindings::pinned_thread, config::address_parts};
use clap::{Args, Subcommand};
use reqwest::Client;
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Bind a Git checkout to --thread HOST/ID as the local operator.
    Set(Project),
    /// Remove the shared binding for a checkout as the local operator.
    Clear(Project),
    /// Resolve --thread, --buffer, or --project in that order.
    Resolve(Selection),
}

#[derive(Args)]
pub(crate) struct Project {
    /// Directory in a Git checkout.
    #[arg(long, value_name = "DIR")]
    project: PathBuf,
    #[command(flatten)]
    options: Options,
}

#[derive(Args)]
pub(crate) struct Selection {
    /// Use the editor's saved binding unless --thread is supplied.
    #[arg(long, value_name = "PIN")]
    buffer: Option<String>,
    /// Use this checkout's binding unless --thread or --buffer is supplied.
    #[arg(long, value_name = "DIR")]
    project: Option<PathBuf>,
    #[command(flatten)]
    options: Options,
}

pub(super) struct Request {
    action: &'static str,
    body: Value,
}

impl Selection {
    pub(super) fn connection(&self) -> &ConnectionOptions {
        &self.options.connection
    }

    pub(super) fn request(&self, connection: &Connection) -> Result<Option<Request>> {
        let body = if let Some(pin) = &self.buffer {
            let key = pinned_thread(pin).ok_or(Failure::Usage(
                "Use the PIN returned by orbmux bindings resolve",
            ))?;
            connection.check_target(key)?;
            json!({"binding":pin})
        } else if let Some(path) = &self.project {
            json!({"project":checkout::key(path)?})
        } else {
            return Ok(None);
        };
        Ok(Some(Request {
            action: "resolve",
            body,
        }))
    }
}

impl Command {
    pub(super) fn connection(&self) -> Result<&ConnectionOptions> {
        match self {
            Self::Resolve(selection) => Ok(selection.connection()),
            Self::Set(project) | Self::Clear(project) => {
                let options = &project.options.connection;
                if options.profile.is_some() || options.grant_file.is_some() {
                    return Err(Failure::Permission);
                }
                Ok(options)
            }
        }
    }

    pub(super) fn request(&self, thread: Option<&str>, connection: &Connection) -> Result<Request> {
        let (action, body) = match self {
            Self::Set(project) => {
                let thread = thread.ok_or(Failure::Usage("Specify --thread HOST/ID"))?;
                connection.check_target(thread)?;
                (
                    "set",
                    json!({"project":checkout::key(&project.project)?, "thread":thread}),
                )
            }
            Self::Clear(project) => {
                if thread.is_some() {
                    return Err(Failure::Usage(
                        "Omit --thread when clearing a project binding",
                    ));
                }
                ("clear", json!({"project":checkout::key(&project.project)?}))
            }
            Self::Resolve(selection) => {
                if let Some(thread) = thread {
                    connection.check_target(thread)?;
                    ("resolve", json!({"thread":thread}))
                } else {
                    return selection
                        .request(connection)?
                        .ok_or(Failure::Usage("Specify --thread, --buffer or --project"));
                }
            }
        };
        Ok(Request { action, body })
    }
}

impl Request {
    pub(super) async fn send(
        self,
        http: &Client,
        base: &str,
        connection: &Connection,
        caps: &Value,
    ) -> Result<Value> {
        if self.action != "resolve" && caps["binding_management"] != true {
            return Err(Failure::Permission);
        }
        let request = http
            .post(format!("{base}/bindings/{}", self.action))
            .json(&self.body);
        let reply = response(connection.authorize(request)).await?;
        let data = &reply["data"];
        if data.get("project") != self.body.get("project") {
            return Err(Failure::Protocol);
        }
        if self.action == "clear" {
            return if data["cleared"] == true {
                Ok(reply)
            } else {
                Err(Failure::Protocol)
            };
        }
        let source = if self.body.get("project").is_some() {
            "project"
        } else if self.body.get("binding").is_some() {
            "buffer"
        } else {
            "explicit"
        };
        let key = data["binding"]
            .as_str()
            .and_then(pinned_thread)
            .ok_or(Failure::Protocol)?;
        if data["source"] != source
            || data["thread"] != key
            || !data["session"]
                .as_str()
                .is_some_and(|s| address_parts(s).is_ok())
            || self.body.get("thread").is_some_and(|asked| asked != key)
            || self
                .body
                .get("binding")
                .is_some_and(|asked| asked != &data["binding"])
        {
            return Err(Failure::Protocol);
        }
        connection
            .check_target(key)
            .map_err(|_| Failure::WrongOrb)?;
        Ok(reply)
    }
}

// Forward only the fields used as preconditions. Never let a peer inject
// extra query parameters, a prompt, or an operation ID through resolution.
pub(super) fn guard(target: Option<&str>, resolved: Option<Value>) -> Value {
    let Some(reply) = resolved else {
        return json!({"thread":target.expect("validated target")});
    };
    let data = &reply["data"];
    let mut guard = json!({"thread":data["thread"], "binding":data["binding"]});
    if let Some(project) = data.get("project") {
        guard["project"] = project.clone();
    }
    guard
}
