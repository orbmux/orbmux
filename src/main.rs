mod api;
mod connection;
use connection as config;
mod daemon;
mod editor;
use orbmux_core as model;
use orbmux_protocol::{
    bindings, catalog, hosts, integrations, mesh, protocol, provider, questions, sessions,
    snapshot as store,
};
mod a2a {
    pub use orbmux_protocol::protocol::pairs;
}
mod workspaces {
    pub use crate::ui::workspaces::{Browser, Choice};
    pub use orbmux_protocol::workspaces::Projects;
}
mod plugins {
    pub const API_VERSION: u32 = 1;
    pub const BUNDLED_DASHBOARD_ID: &str = "bundled/dashboard";
    pub const BUNDLED_DASHBOARD: &str = include_str!("plugins/bundled/dashboard.lua");
    pub const BUNDLED_READER_ID: &str = "bundled/reader";
    pub const BUNDLED_READER: &str = include_str!("plugins/bundled/reader.lua");
    pub const BUNDLED_COMPOSER_ID: &str = "bundled/composer";
    pub const BUNDLED_COMPOSER: &str = include_str!("plugins/bundled/composer.lua");

    pub mod cli;
    pub mod config;
    pub(crate) mod console;
    mod distribution;
    pub mod events;
    pub mod git;
    pub mod graph;
    pub mod leases;
    pub use orbmux_protocol::lua;
    pub mod manager;
    pub mod paths;

    pub mod runtime;
    pub mod store;
    pub mod trust;
}
mod public_cli;
mod tmux;
mod ui;
mod worktrees {
    pub use orbmux_protocol::checkout as git;
}

use anyhow::{Result, ensure};
use clap::{Parser, Subcommand};
use config::Config;
use model::{Control, lifecycle::RequestId};
use provider::{Decision, RequestReply};
use std::path::PathBuf;
use uuid::Uuid;

const CLIENT_LABEL: &str = concat!("Orbmux v", env!("ORBMUX_VERSION"));

#[derive(Parser)]
#[command(about = "Manage agent threads on their execution orb", version = env!("ORBMUX_VERSION"))]
struct Cli {
    /// Start a dashboard without loading client Lua or plugins.
    #[arg(long, global = true)]
    clean: bool,
    /// Use a connection profile or a legacy local orb.json.
    #[arg(short, long, value_name = "FILE")]
    config: Option<PathBuf>,
    /// Attach to a running daemon using a private operator profile. Never start a local orb.
    #[arg(long, value_name = "PROFILE", conflicts_with = "config")]
    connect: Option<PathBuf>,
    /// Select a thread by its stable address, overriding buffer and project bindings.
    #[arg(long, global = true, value_name = "ORB/ID")]
    thread: Option<String>,
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(clap::Args)]
struct RequestTarget {
    /// Orbmux turn ID from status.
    turn_id: String,
    /// Original request ID. Use JSON quotes for a numeric-looking string.
    #[arg(allow_hyphen_values = true)]
    id: RequestId,
}

impl RequestTarget {
    fn reply(self, decision: Decision) -> RequestReply {
        RequestReply {
            turn_id: self.turn_id,
            id: self.id,
            decision,
        }
    }
}

#[derive(Subcommand)]
enum Action {
    #[command(flatten)]
    Public(public_cli::Command),
    /// Manage local Orbmux client plugins.
    Plug(plugins::cli::PlugArgs),
    /// Manage scoped credentials for the public API on this machine.
    #[command(subcommand)]
    Integration(integrations::Command),
    #[command(hide = true)]
    Tmux {
        #[command(subcommand)]
        action: tmux::Action,
    },
    /// Run the sibling orbmuxd with a legacy local orb.json.
    Serve,
    /// Start or reuse the local orbmuxd for a legacy orb.json.
    Start,
    /// Browse live threads, park a draft, reply, and review results in the terminal.
    #[command(visible_alias = "attach")]
    Dashboard {
        /// Starting pane directory on the execution host for new feature threads.
        #[arg(long)]
        directory: Option<PathBuf>,
    },
    /// Show the live thread, peer deliveries, Autopilot and turn history as JSON.
    Status,
    /// List thread summaries on this orb and its descendants.
    List,
    /// List reachable execution hosts in picker order.
    Hosts {
        /// Include offline hosts, their last contact and cached summaries.
        #[arg(long)]
        all: bool,
    },
    /// List active feature sessions known to this execution orb.
    ListSessions {
        /// Include archived sessions.
        #[arg(long)]
        all: bool,
    },
    /// Look up a feature session by its stable host/id.
    Session { session: String },
    /// Create a feature session under a stable host/id.
    CreateSession(catalog::SessionName),
    /// Save a new unsent idea and print its stable thread identity.
    Park {
        #[command(flatten)]
        draft: catalog::ParkDraft,
        /// Choose the execution orb. Defaults to this orb.
        #[arg(long)]
        host: Option<String>,
        /// Reuse this ID to retry a placement after a lost reply.
        #[arg(long)]
        request_id: Option<Uuid>,
    },
    #[command(flatten)]
    Checkout(protocol::checkout::CheckoutCommand),
    /// Send this thread's saved draft to the worker.
    Send,
    /// Choose the provider and optional model for a thread before its first turn.
    ConfigureProvider(model::ProviderSettings),
    /// Hide the selected thread without stopping its work.
    ArchiveThread,
    /// Return the selected thread to its active list.
    RestoreThread,
    /// Change the selected thread's display name.
    RenameThread { name: String },
    /// Change the display name of a feature session by its stable host/id.
    RenameSession(catalog::SessionName),
    /// Move a feature session on its owning orb to Archived.
    ArchiveSession { session: String },
    /// Return an archived feature session to Active.
    RestoreSession { session: String },
    /// Preview session deletion, or act on a specific confirmation.
    DeleteSession {
        session: String,
        #[arg(long, conflicts_with = "cancel")]
        confirm: Option<Uuid>,
        #[arg(long)]
        cancel: Option<Uuid>,
    },
    /// Send a human message. This can answer a pending human stop.
    Say { text: String },
    /// Accept the submitted result with this UUID from status.
    Accept { result_id: Uuid },
    /// Answer a provider question. For grouped Codex questions pass a JSON object keyed by question ID.
    Answer {
        #[command(flatten)]
        target: RequestTarget,
        text: String,
    },
    /// Approve the specified provider request once.
    Approve(RequestTarget),
    /// Decline the specified provider request.
    Decline(RequestTarget),
    /// Start a bounded Autopilot goal for the thread.
    Autopilot {
        goal: String,
        #[arg(long, default_value_t = 30)]
        every: u64,
        #[arg(long, default_value_t = 8)]
        turns: u32,
        #[arg(long, default_value = "")]
        directive: String,
    },
    /// Stop this active turn, using its ID from status.
    Stop { turn_id: String },
    /// Take manual control. Peer messages stay queued and the current turn can finish.
    Pause,
    /// Allow automatic turns again. A pending human question still needs a reply.
    Resume,
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let command = cli.command.unwrap_or(Action::Dashboard { directory: None });
    let connect_only = cli.connect.is_some();
    let selected = cli.connect.or(cli.config);
    if connect_only {
        ensure!(
            !matches!(
                command,
                Action::Serve | Action::Start | Action::Integration(_) | Action::Plug(_)
            ),
            "--connect is for operator commands and the dashboard"
        );
    }
    if let Action::Public(action) = command {
        return match public_cli::run(action, selected, cli.thread, connect_only).await {
            Ok(()) => Ok(()),
            Err(error) => error.exit(),
        };
    }
    if let Action::Plug(args) = command {
        ensure!(cli.thread.is_none(), "--thread does not apply to plug");
        return plugins::cli::run(args);
    }
    let path = match selected {
        Some(path) => path,
        None => config::default_path()?,
    };
    if cli.thread.is_some() {
        ensure!(
            !matches!(
                command,
                Action::Serve
                    | Action::Start
                    | Action::Integration(_)
                    | Action::Tmux { .. }
                    | Action::List
                    | Action::Hosts { .. }
                    | Action::Park { .. }
                    | Action::ListSessions { .. }
                    | Action::Session { .. }
                    | Action::CreateSession(_)
                    | Action::RenameSession(_)
                    | Action::ArchiveSession { .. }
                    | Action::RestoreSession { .. }
                    | Action::DeleteSession { .. }
            ),
            "--thread applies to actions on an existing thread"
        );
    }
    if matches!(
        command,
        Action::Serve | Action::Start | Action::Integration(_)
    ) {
        ensure!(
            config::profile(&path)?.is_none(),
            "a connection profile only attaches to a running daemon. Use orbmuxd on the execution host"
        );
    }
    if let Action::Integration(action) = command {
        return integrations::run(
            &orbmux_protocol::config::Config::load_identity(&path)?,
            action,
        );
    }
    if matches!(command, Action::Serve) {
        return daemon::serve(&path);
    }
    let config = Config::load(&path, connect_only).await?;
    let api = api::Api::new(&config)?;
    let request = match command {
        Action::Public(_) | Action::Plug(_) | Action::Integration(_) => unreachable!(),
        Action::Tmux { action } => return tmux::run(action, &api, &config, &path).await,
        Action::Start => return daemon::start(&path, &config, &api).await,
        Action::Dashboard { directory } => {
            daemon::start(&path, &config, &api).await?;
            return ui::client::run(&api, &config, cli.thread, directory, cli.clean).await;
        }
        Action::Status => api.get("/status"),
        Action::List => api.get("/threads"),
        Action::Hosts { all } => api.get("/hosts").query(&[("online_only", !all)]),
        Action::Park {
            draft,
            host,
            request_id,
        } => api
            .post("/threads")
            .query(&hosts::Placement {
                host,
                request_id,
                empty_thread_id: None,
                for_command: false,
                public_name: true, // Explicit park --name.
            })
            .json(&draft),
        Action::Checkout(command) => api
            .post("/checkout")
            .json(&command)
            .timeout(std::time::Duration::from_secs(300)),
        Action::ListSessions { all } => {
            let mut sessions: Vec<catalog::Session> = api::json(api.get("/sessions")).await?;
            if !all {
                sessions.retain(|s| !s.archived);
            }
            println!("{}", serde_json::to_string_pretty(&sessions)?);
            return Ok(());
        }
        Action::Session { session } => api.get("/sessions/lookup").query(&[("session", session)]),
        Action::CreateSession(session) => api.post("/sessions").json(&session),
        Action::RenameSession(session) => api.post("/sessions/rename").json(&session),
        Action::ArchiveSession { session } => api.set_archived(session, true),
        Action::RestoreSession { session } => api.set_archived(session, false),
        Action::DeleteSession {
            session,
            confirm,
            cancel,
        } => {
            use sessions::delete::Decision;
            let decision = match (confirm, cancel) {
                (Some(confirmation), _) => Decision::Confirm { confirmation },
                (_, Some(confirmation)) => Decision::Cancel { confirmation },
                _ => Decision::Preview,
            };
            api.delete_session(session, decision)
        }
        Action::Answer { target, text } => api.respond(target.reply(Decision::Answer { text })),
        Action::Approve(target) => api.respond(target.reply(Decision::Approve)),
        Action::Decline(target) => api.respond(target.reply(Decision::Decline)),
        Action::Say { text } => api.control(Control::Say { text }),
        Action::Accept { result_id } => api.control(Control::Accept { result_id }),
        Action::Send => api.control(Control::Send),
        Action::ConfigureProvider(settings) => api.control(Control::ConfigureProvider { settings }),
        Action::ArchiveThread => api.control(Control::ArchiveThread { archived: true }),
        Action::RestoreThread => api.control(Control::ArchiveThread { archived: false }),
        Action::RenameThread { name } => api.control(Control::RenameThread { name }),
        Action::Autopilot {
            goal,
            every,
            turns,
            directive,
        } => api.control(Control::Autopilot {
            goal,
            directive,
            every_seconds: every,
            turns,
        }),
        Action::Stop { turn_id } => api.control(Control::Stop { turn_id }),
        Action::Pause => api.control(Control::Pause),
        Action::Resume => api.control(Control::Resume),
        Action::Serve => unreachable!(),
    };
    let request = match cli.thread {
        Some(thread) => request.query(&[("thread", thread)]),
        None => request,
    };
    let body = api::body(request).await?;
    if !body.is_empty() {
        let json: serde_json::Value = serde_json::from_str(&body)?;
        println!("{}", serde_json::to_string_pretty(&json)?);
    }
    Ok(())
}
