//! Mesh connections are explicit loopback profiles. The grant belongs to
//! the receiving orb and is read at request time so operators can rotate it.
use crate::{config::valid_id, hosts::ChildLink, integrations};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::{
    collections::HashSet,
    net::SocketAddr,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MeshConfig {
    pub id: Uuid,
    #[serde(default)]
    pub links: Vec<Link>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Link {
    pub host: String,
    pub id: Uuid,
    pub address: SocketAddr,
    pub grant_file: PathBuf,
}

impl MeshConfig {
    pub(crate) fn prepare(
        &mut self,
        host: &str,
        listener: SocketAddr,
        children: &[ChildLink],
        directory: &Path,
    ) -> Result<()> {
        ensure!(!self.id.is_nil(), "a mesh orb requires a non-nil ID");
        ensure!(
            self.links.len() <= 32,
            "at most 32 mesh links are supported"
        );
        let mut names = HashSet::from([host]);
        let mut ids = HashSet::from([self.id]);
        let mut addresses = HashSet::from([listener]);
        for child in children {
            names.insert(child.host.as_str());
            addresses.insert(child.address);
        }
        for link in &mut self.links {
            link.validate()?;
            ensure!(names.insert(&link.host), "duplicate mesh host");
            ensure!(ids.insert(link.id), "duplicate mesh identity");
            ensure!(addresses.insert(link.address), "duplicate mesh listener");
            link.grant_file = directory.join(&link.grant_file);
        }
        Ok(())
    }
}

impl Link {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(valid_id(&self.host), "invalid mesh host");
        ensure!(!self.id.is_nil(), "a mesh link requires a non-nil ID");
        ensure!(
            self.address.ip().is_loopback() && self.address.port() != 0,
            "a mesh link requires a fixed loopback address"
        );
        ensure!(
            !self.grant_file.as_os_str().is_empty(),
            "a mesh link requires a grant file"
        );
        Ok(())
    }

    pub(crate) fn token(&self) -> Result<String> {
        integrations::read_token(&self.grant_file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use serde_json::json;
    use std::fs;

    #[test]
    fn relative_grants_are_reread_and_bad_credentials_remain_private() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("orb.json");
        fs::write(&path, json!({
            "thread":"host/main","listen":"127.0.0.1:8080","control_token":"PRIVATE_OPERATOR",
            "mesh":{"id":Uuid::new_v4(),"links":[{
                "host":"relay","id":Uuid::new_v4(),"address":"[::1]:8081","grant_file":"PRIVATE.json"
            }]}
        }).to_string())?;
        let mesh = Config::load_identity(&path)?.mesh.unwrap();
        let link = &mesh.links[0];
        let grant = root.path().join("PRIVATE.json");
        assert!(!link.token().unwrap_err().to_string().contains("PRIVATE"));
        for digit in ["a", "b"] {
            let token = format!("orbint_{}", digit.repeat(64));
            fs::write(&grant, json!({"name":"relay","token":token}).to_string())?;
            assert_eq!(link.token()?, token);
        }
        for invalid in [
            r#"{"token":"PRIVATE_OPERATOR"}"#,
            r#"{"token":{"PRIVATE":true}}"#,
        ] {
            fs::write(&grant, invalid)?;
            assert!(!format!("{:#}", link.token().unwrap_err()).contains("PRIVATE"));
        }
        Ok(())
    }
}
