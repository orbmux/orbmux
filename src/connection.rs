//! Only a legacy local launch needs a worker configuration. A connection
//! profile is data, so it also works during recovery with --clean.
use anyhow::{Context, Result, ensure};
use orbmux_protocol::{
    config::Config as LocalOrb,
    protocol::{Connection, INFO, OPERATOR, OPERATOR_VERSION, OperatorInfo, http_client},
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read},
    net::SocketAddr,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub use orbmux_protocol::config::{address_parts, valid_id};

#[derive(Deserialize)]
pub struct Config {
    pub thread: String,
    pub listen: SocketAddr,
    pub control_token: String,
    #[serde(default)]
    pub provider: crate::model::Provider,
    #[serde(default)]
    pub workspace: PathBuf,
    #[serde(skip)]
    pub directory: PathBuf,
    #[serde(skip)]
    pub via_profile: bool,
    #[serde(skip)]
    pub has_children: bool,
    #[serde(skip)]
    pub ancestors: Vec<String>,
}

impl orbmux_protocol::workspaces::Location for Config {
    fn directory(&self) -> &Path {
        &self.directory
    }
}

pub fn default_path() -> Result<PathBuf> {
    let legacy = orbmux_protocol::config::default_path()?;
    let profile = legacy.with_file_name("connection.json");
    // A broken profile symlink must not trigger a local daemon start.
    match profile.symlink_metadata() {
        Ok(_) => Ok(profile),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(legacy),
        Err(e) => Err(e.into()),
    }
}

pub fn profile(path: &Path) -> Result<Option<Connection>> {
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .with_context(|| format!("reading {}", path.display()))?;
    let metadata = file.metadata()?;
    ensure!(metadata.is_file(), "expected a regular configuration file");
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let data: serde_json::Value =
        serde_json::from_slice(&bytes).context("reading connection or orb config")?;
    if data.get("address").is_none() {
        return Ok(None);
    }
    ensure!(
        metadata.permissions().mode() & 0o077 == 0,
        "operator profile must be private (chmod 600 {})",
        path.display()
    );
    let profile: Connection = serde_json::from_slice(&bytes).context("reading operator profile")?;
    profile.validate()?;
    Ok(Some(profile))
}

#[derive(Debug)]
pub struct WrongOrb;

impl std::fmt::Display for WrongOrb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("operator profile points at a different orb")
    }
}

impl std::error::Error for WrongOrb {}

pub async fn verify(profile: &Connection) -> Result<OperatorInfo> {
    let info: OperatorInfo = http_client()?
        .get(format!("http://{}{OPERATOR}{INFO}", profile.address))
        .bearer_auth(&profile.control_token)
        .send()
        .await
        .with_context(|| format!("connecting to orbmuxd at {}", profile.address))?
        .error_for_status()?
        .json()
        .await?;
    ensure!(
        info.version == OPERATOR_VERSION,
        "incompatible orbmuxd operator protocol"
    );
    ensure!(info.thread == profile.thread, WrongOrb);
    Ok(info)
}

impl Config {
    pub fn host(&self) -> &str {
        self.thread.split_once('/').expect("validated thread").0
    }

    pub fn lock_navigation(&self) -> Result<File> {
        orbmux_protocol::workspaces::Location::lock(self)
    }

    pub async fn load(path: &Path, connect_only: bool) -> Result<Self> {
        let path = path
            .canonicalize()
            .with_context(|| format!("locating {}", path.display()))?;
        let Some(profile) = profile(&path)? else {
            ensure!(
                !connect_only,
                "--connect requires an operator connection profile"
            );
            let local = LocalOrb::load(&path)?;
            return Ok(Self {
                thread: local.thread,
                listen: local.listen,
                control_token: local.control_token,
                provider: local.provider,
                workspace: local.workspace,
                directory: local.directory,
                via_profile: false,
                ancestors: local.parent.map(|p| p.path).unwrap_or_default(),
                has_children: !local.children.is_empty(),
            });
        };
        let info = verify(&profile).await?;
        // Isolate private UI state by profile, including when multiple SSH
        // forwards reuse a port. A token refresh should not discard a draft.
        let mut hash = Sha256::new();
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update([0]);
        hash.update(profile.thread.as_bytes());
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
            .context("set XDG_STATE_HOME or HOME to locate client state")?;
        let directory = state
            .join("orbmux/clients")
            .join(format!("{:x}", hash.finalize()));
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&directory)?;
        Ok(Self {
            thread: profile.thread,
            listen: profile.address,
            control_token: profile.control_token,
            provider: info.provider,
            workspace: info.workspace,
            directory,
            via_profile: true,
            ancestors: info.ancestors,
            has_children: info.has_children,
        })
    }
}
