//! Headless execution and orchestration. The terminal runs in a separate process.
mod a2a;
mod catalog;
mod daemon_config;
mod events;
mod hosts;
mod mesh;
mod offline;
use orbmux_core as model;
use orbmux_protocol::{bindings, config, integrations, protocol as api, questions};
mod plugins {
    pub mod review;
}
mod provider;
mod runtime;
mod server;
mod sessions {
    pub mod archive;
    pub mod delete;
    pub mod directory;
}
mod store;
mod worker;
mod worktrees {
    pub mod feature;
    pub mod git;
}

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::net::SocketAddr;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "orbmuxd", about = "Run the Orbmux execution daemon", version = env!("ORBMUX_VERSION"))]
struct Cli {
    #[arg(short, long, value_name = "FILE", global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    action: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// Create a private Lua configuration without changing existing files.
    Init {
        #[arg(long, default_value = "local")]
        host: String,
        #[arg(long, default_value = "127.0.0.1:7441")]
        listen: SocketAddr,
    },
    /// Write a private profile for an operator terminal, optionally using an SSH forward.
    Profile {
        #[arg(value_name = "FILE")]
        output: PathBuf,
        #[arg(long)]
        address: Option<SocketAddr>,
    },
    /// Run in the foreground.
    Serve,
    /// Validate the configuration without starting a listener or worker.
    Check,
    /// Manage scoped credentials on this execution host.
    #[command(subcommand)]
    Integration(integrations::Command),
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let path = match cli.config {
        Some(path) => path,
        None => daemon_config::default_path()?,
    };
    let action = cli.action.unwrap_or(Action::Serve);
    if let Action::Init { host, listen } = action {
        return daemon_config::init(&path, &host, listen);
    }
    let (config, policy) = daemon_config::load(&path)?;
    match action {
        Action::Init { .. } => unreachable!(),
        Action::Profile { output, address } => daemon_config::export(config, &output, address),
        Action::Serve => server::serve(config.prepare()?, policy).await,
        Action::Check => {
            let config = config.prepare()?;
            println!("{} listening address {}", config.thread, config.listen);
            Ok(())
        }
        Action::Integration(action) => integrations::run(&config, action),
    }
}
