//! Shared operator contract and local persistence primitives. No terminal,
//! provider processes, HTTP listener or runtime supervisor lives here.
use orbmux_core as model;
pub mod bindings;
pub mod checkout;
pub mod config;
pub mod integrations;
#[path = "config/offline.rs"]
pub mod offline;
pub mod protocol;
pub mod questions;
pub mod workspaces;
pub use protocol::{catalog, hosts, provider, sessions};

pub mod mesh {
    mod config;
    pub use crate::protocol::{EXPECTED, MAX_HOPS, Node};
    pub use config::{Link, MeshConfig};
}
#[path = "plugins/runtime/storage/backend.rs"]
pub mod backend;
pub mod git_source;
#[path = "plugins/lua.rs"]
pub mod lua;
pub mod snapshot;
