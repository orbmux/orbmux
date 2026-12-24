use anyhow::{Context, Result};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Roots {
    pub config: PathBuf,
    pub data: PathBuf,
    pub state: PathBuf,
}

impl Roots {
    // Keep source data out of Plug's managed snapshot tree.
    pub(super) fn plugin_data(&self) -> PathBuf {
        self.data.with_file_name("plugin-data")
    }

    pub fn discover() -> Result<Self> {
        fn root(var: &str, default: &str) -> Result<PathBuf> {
            let path = |key: &str| {
                std::env::var_os(key)
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
            };
            let base = path(var)
                .or_else(|| path("HOME").map(|h| h.join(default)))
                .with_context(|| format!("Plug needs an absolute {var} or HOME"))?;
            Ok(base.join("orbmux"))
        }
        Ok(Self {
            config: root("XDG_CONFIG_HOME", ".config")?,
            data: root("XDG_DATA_HOME", ".local/share")?.join("plug"),
            state: root("XDG_STATE_HOME", ".local/state")?.join("plug"),
        })
    }
}
