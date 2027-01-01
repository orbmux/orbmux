use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(clap::Args, Serialize, Deserialize)]
pub struct PublishedRef {
    /// Fetch URL, repository path or a remote configured in the sender's checkout.
    pub repository: String,
    /// Published Git ref, e.g. refs/heads/review.
    #[serde(rename = "ref")]
    pub reference: String,
}

#[derive(clap::Args, Serialize, Deserialize)]
pub struct Revision {
    #[command(flatten)]
    #[serde(flatten)]
    pub source: PublishedRef,
    /// Full announced commit ID.
    pub commit: String,
}

#[derive(clap::Subcommand, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum CheckoutCommand {
    /// Return the selected thread's HEAD as a verified repository, ref and commit.
    Handoff(PublishedRef),
    /// Fetch an announced revision into a separate worktree on this execution host.
    VerifyRevision {
        #[command(flatten)]
        #[serde(flatten)]
        revision: Revision,
        /// Destination for a separate detached worktree on the receiving host.
        destination: PathBuf,
    },
    /// Create a worktree on a new branch from the selected thread's repository.
    CreateWorktree {
        /// Destination on the execution host, relative to this thread's directory or absolute.
        destination: PathBuf,
        #[arg(long)]
        branch: String,
        #[arg(long)]
        base: String,
    },
}
