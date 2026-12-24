//! A local path is meaningful only on its own machine. Allocate an opaque
//! identity per installation instead of sending that path to a remote daemon.
use super::{Identity, Roots, Source, trust};
use crate::plugins::{config, graph, store};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{ErrorKind, Write},
    os::unix::fs::MetadataExt,
};
use uuid::Uuid;

pub(crate) fn lookup(roots: &Roots, name: &str) -> Result<String> {
    let graph = graph::resolve(&config::read(roots)?);
    let node = graph.get(name).context("Unknown plugin")?;
    ensure!(
        node.enabled && node.error.is_none(),
        "Plugin disabled or invalid"
    );
    let source = match &node.source {
        Source::Git(url) => {
            let lock = store::read(roots)?;
            let entry = lock.plugins.get(name).context("Install the plugin first")?;
            ensure!(
                entry.source == *url
                    && entry.requested == node.requested
                    && trust::approved(
                        roots,
                        &Identity::Git {
                            source: url.clone(),
                            commit: entry.commit.clone()
                        }
                    )?,
                "Review this plugin with :Plug install"
            );
            node.source.clone()
        }
        Source::Local(path) => {
            let path = trust::local(roots, path)?;
            ensure!(
                trust::approved(roots, &Identity::Local(path.clone()))?,
                "Review this plugin with :Plug install"
            );
            Source::Local(path)
        }
        Source::Personal(path) => {
            let path = path.canonicalize()?;
            ensure!(
                path == roots.config.canonicalize()?.join("plugin").join(name),
                "Unexpected personal script"
            );
            Source::Personal(path)
        }
        Source::Bundled => anyhow::bail!("Bundled providers cannot request storage grants"),
    };
    identifier(roots, &source, true)
}

pub(in crate::plugins::runtime) fn identifier(
    roots: &Roots,
    source: &Source,
    create: bool,
) -> Result<String> {
    let (kind, path, dir) = match source {
        Source::Git(url) => return Ok(format!("git:{url}")),
        Source::Local(path) => ("local", path, path.as_path()),
        Source::Personal(path) => (
            "personal",
            path,
            path.parent().context("missing plugin directory")?,
        ),
        Source::Bundled => anyhow::bail!("Bundled plugin"),
    };
    let metadata = dir.metadata()?;
    ensure!(metadata.is_dir(), "Missing plugin directory");
    let mut hash = Sha256::new();
    for part in [&roots.config, path] {
        hash.update(part.as_os_str().as_encoded_bytes());
        hash.update([0]);
    }
    hash.update(metadata.dev().to_be_bytes());
    hash.update(metadata.ino().to_be_bytes());
    let base = roots.state.join("plugin-sources");
    let file = base.join(format!("{kind}-{:x}", hash.finalize()));
    if create && !file.try_exists()? {
        fs::create_dir_all(&base)?;
        let mut staged = tempfile::NamedTempFile::new_in(&base)?;
        staged.write_all(Uuid::new_v4().as_bytes())?;
        staged.as_file().sync_all()?;
        if let Err(e) = staged.persist_noclobber(&file)
            && e.error.kind() != ErrorKind::AlreadyExists
        {
            return Err(e.error.into());
        }
        fs::File::open(&base)?.sync_all()?;
    }
    let bytes = store::read_bounded(&file, 16).context("Run orbmux plug storage-id NAME first")?;
    let id = Uuid::from_slice(&bytes)?;
    ensure!(!id.is_nil(), "Invalid storage identity");
    Ok(format!("{kind}:{id}"))
}
