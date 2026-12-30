//! Lua can read only the owner's sources and those of declared dependencies.
use super::{Identity, Node, Roots, Source, lua, store};
use anyhow::{Context, Result, ensure};
use mlua::{Function, Lua, Value};
use rustix::{
    fs::{AtFlags, Dir, FileType, Mode, OFlags, open, openat, statat},
    io::Errno,
};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::BTreeMap,
    ffi::OsStr,
    fs,
    io::ErrorKind,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

const MAX_ENTRIES: usize = 4096;
const MAX_FILE: u64 = 16 * 1024 * 1024;
type Sources = BTreeMap<PathBuf, Vec<u8>>;

#[cfg(test)]
mod tests;

// Unlike the read log shared by a library and its dependents, a Lua chunk's
// origin belongs to exactly one VM. Never look up a module again by search
// order when the operator jumps to the code that registered a mapping.
#[derive(Default)]
struct Origins(BTreeMap<PathBuf, Option<Origin>>);

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Origin {
    pub root: PathBuf,
    pub immutable: bool,
    hash: [u8; 32],
}

impl Origin {
    fn record(lua: &Lua, root: &SourceRoot, path: &Path, hash: [u8; 32]) {
        let Some(mut origins) = lua.app_data_mut::<Origins>() else {
            return; // Syntax-only validation has no running instance.
        };
        // Lua chunk labels use Path::display. If two names render alike,
        // neither registration may select a different file for editing.
        if path.to_str().is_none() {
            let label = PathBuf::from(path.to_string_lossy().as_ref());
            if origins.0.len() < MAX_ENTRIES || origins.0.contains_key(&label) {
                origins.0.insert(label, None);
            }
            return;
        }
        let origin = Self {
            root: root.path.clone(),
            immutable: root.commit.is_some() || !root.path.is_absolute(),
            hash,
        };
        if let Some(old) = origins.0.get_mut(path) {
            if old.as_ref() != Some(&origin) {
                *old = None;
            }
        } else if origins.0.len() < MAX_ENTRIES {
            origins.0.insert(path.into(), Some(origin));
        }
    }

    pub(super) fn lookup(lua: &Lua, path: &Path) -> Option<Self> {
        lua.app_data_ref::<Origins>()?.0.get(path)?.clone()
    }

    /// Walk the approved root one component at a time without following
    /// symlinks. Check the actual bytes and the line before returning a path.
    pub(super) fn verify(&self, path: &Path, line: usize) -> Result<PathBuf> {
        ensure!(!self.immutable, "no editor source");
        let absolute = self.root.join(path);
        ensure!(
            absolute
                .to_str()
                .is_some_and(|s| !s.contains(char::is_control)),
            "invalid source filename"
        );
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let directory = flags | OFlags::DIRECTORY;
        let mut fd = open(&self.root, directory, Mode::empty())?;
        let mut parts = path.components().peekable();
        while let Some(part) = parts.next() {
            let std::path::Component::Normal(name) = part else {
                anyhow::bail!("invalid source path");
            };
            let flags = if parts.peek().is_some() {
                directory
            } else {
                flags | OFlags::NONBLOCK
            };
            fd = openat(&fd, name, flags, Mode::empty())?;
        }
        let file = fs::File::from(fd);
        let opened = file.metadata()?;
        ensure!(opened.is_file() && opened.nlink() == 1, "invalid source");
        let bytes = store::bounded(file, MAX_FILE)?;
        ensure!(
            Sha256::digest(&bytes).as_slice() == self.hash,
            "source changed"
        );
        ensure!(
            line > 0
                && bytes
                    .split_inclusive(|&byte| byte == b'\n')
                    .nth(line - 1)
                    .is_some(),
            "invalid source line"
        );
        ensure!(absolute.canonicalize()? == absolute, "source moved");
        let current = absolute.symlink_metadata()?;
        ensure!(
            current.dev() == opened.dev() && current.ino() == opened.ino() && current.nlink() == 1,
            "source replaced"
        );
        Ok(absolute)
    }
}

// Only remember files actually opened by the normal loader. Discovering
// and freezing modules that could be required later is opt-in at review or watch.
#[derive(Default)]
struct Loaded {
    hashes: BTreeMap<PathBuf, [u8; 32]>,
    changed: bool,
}

impl Loaded {
    fn record(&mut self, name: PathBuf, hash: [u8; 32]) {
        if self.hashes.len() >= MAX_ENTRIES
            || self
                .hashes
                .insert(name, hash)
                .is_some_and(|old| old != hash)
        {
            self.changed = true;
        }
    }
}

/// Keep exactly the bytes that were hashed when the generation was approved.
/// A later require(), even inside a callback, must not reopen managed files.
#[derive(Clone)]
pub(super) struct SourceRoot {
    pub path: PathBuf,
    pub commit: Option<String>,
    distribution: Option<Identity>,
    verified: Option<Arc<Sources>>,
    watched: Option<(u64, u64)>,
    loaded: Rc<RefCell<Loaded>>,
    pending: Option<Rc<RefCell<Option<Loaded>>>>,
}

// Only immutable, reviewed bytes cross into a storage view's worker. Its
// Lua state and module read log are private to that grant and pane.
pub(super) struct Frozen {
    path: PathBuf,
    commit: Option<String>,
    distribution: Option<Identity>,
    files: Arc<Sources>,
}

impl Frozen {
    pub fn open(self) -> SourceRoot {
        SourceRoot {
            commit: self.commit,
            distribution: self.distribution,
            verified: Some(self.files),
            ..SourceRoot::local(self.path)
        }
    }
}

impl SourceRoot {
    pub fn freeze(self) -> Result<Frozen> {
        Ok(Frozen {
            path: self.path,
            commit: self.commit,
            distribution: self.distribution,
            files: self.verified.context("unreviewed plugin source")?,
        })
    }

    /// Use the same frozen source loader as a reviewed snapshot. No path in
    /// the user's config directory is consulted for a bundled module.
    pub fn bundled(id: &str) -> Result<Self> {
        use crate::plugins::{
            BUNDLED_COMPOSER, BUNDLED_COMPOSER_ID, BUNDLED_DASHBOARD, BUNDLED_DASHBOARD_ID,
            BUNDLED_READER, BUNDLED_READER_ID,
        };
        let (file, source) = match id {
            BUNDLED_DASHBOARD_ID => ("plugin/dashboard.lua", BUNDLED_DASHBOARD),
            BUNDLED_READER_ID => ("plugin/reader.lua", BUNDLED_READER),
            BUNDLED_COMPOSER_ID => ("plugin/composer.lua", BUNDLED_COMPOSER),
            _ => anyhow::bail!("unknown bundled provider"),
        };
        Ok(Self {
            path: id.into(),
            commit: None,
            distribution: None,
            verified: Some(Arc::new(BTreeMap::from([(
                file.into(),
                source.as_bytes().to_vec(),
            )]))),
            watched: None,
            loaded: Rc::default(),
            pending: None,
        })
    }

    pub fn local(path: PathBuf) -> Self {
        Self {
            path,
            commit: None,
            distribution: None,
            verified: None,
            watched: None,
            loaded: Rc::default(),
            pending: None,
        }
    }

    pub fn snapshot(roots: &Roots, entry: &store::Entry) -> Result<Self> {
        Self::managed(roots, entry, false)
    }

    pub(super) fn distribution_identity(&self) -> Option<&Identity> {
        self.distribution.as_ref()
    }

    pub(super) fn distribution(roots: &Roots, entry: &store::Entry) -> Result<Self> {
        Self::managed(roots, entry, true)
    }

    fn managed(roots: &Roots, entry: &store::Entry, distribution: bool) -> Result<Self> {
        let (path, sources, hash) = store::verified_sources(roots, entry)?;
        Ok(Self {
            path,
            distribution: distribution.then(|| Identity::Distribution {
                source: entry.source.clone(),
                commit: entry.commit.clone(),
                hash,
            }),
            commit: Some(entry.commit.clone()),
            verified: Some(Arc::new(sources)),
            watched: None,
            loaded: Rc::default(),
            pending: None,
        })
    }

    /// Always scan disk, even when the last successful reload froze this
    /// root. A speculative read must never enter the live VM's draft log.
    pub(super) fn watch_snapshot(&self, directory: (u64, u64)) -> Result<(Self, [u8; 32])> {
        self.watch_entry(directory, None)
    }

    pub(super) fn watch_entry(
        &self,
        directory: (u64, u64),
        script: Option<&Path>,
    ) -> Result<(Self, [u8; 32])> {
        ensure!(
            self.commit.is_none() && self.path.is_absolute(),
            "watch needs a local directory"
        );
        let mut candidate = Self::local(self.path.clone());
        candidate.watched = Some(directory);
        let mut remaining = crate::plugins::git::MAX_TREE;
        let files = candidate.source_files(script, &mut remaining)?;
        let version = digest(&files).into();
        candidate.verified = Some(Arc::new(files));
        Ok((candidate, version))
    }

    /// Candidate VMs can require modules from a library still used by live
    /// plugins. A failed stage must leave that library's draft review intact.
    pub(super) fn stage_dependency(&self) -> Self {
        Self {
            pending: self
                .verified
                .is_none()
                .then(|| Rc::new(RefCell::new(Some(Loaded::default())))),
            ..self.clone()
        }
    }

    pub(super) fn publish_reads(&self) {
        // Taking the shared log also switches later lazy require() calls
        // in every candidate closure to the live library's record.
        if let Some(log) = &self.pending
            && let Some(pending) = log.borrow_mut().take()
        {
            let mut loaded = self.loaded.borrow_mut();
            loaded.changed |= pending.changed;
            for (name, hash) in pending.hashes {
                loaded.record(name, hash);
            }
        }
    }

    fn read(&self, lua: &Lua, path: &Path) -> Result<Option<Cow<'_, [u8]>>> {
        if let Some(sources) = &self.verified {
            let name = path.strip_prefix(&self.path)?;
            let Some(bytes) = sources.get(name) else {
                return Ok(None);
            };
            Origin::record(lua, self, name, Sha256::digest(bytes).into());
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        let Some(path) = confined(&self.path, path)? else {
            return Ok(None);
        };
        let bytes = store::read_bounded(&path, MAX_FILE)
            .with_context(|| format!("invalid Lua file {}", path.display()))?;
        let name = path.strip_prefix(&self.path)?.to_owned();
        let hash = Sha256::digest(&bytes).into();
        Origin::record(lua, self, &name, hash);
        if let Some(log) = &self.pending
            && let Some(pending) = log.borrow_mut().as_mut()
        {
            pending.record(name, hash);
        } else {
            self.loaded.borrow_mut().record(name, hash);
        }
        Ok(Some(Cow::Owned(bytes)))
    }

    /// A restricted callback may lazily require a module. Give it only the
    /// bytes named in the review, even if a file is replaced during execution.
    pub(super) fn draft_snapshot(
        &self,
        node: &Node,
        remaining: &mut usize,
    ) -> Result<(Self, String)> {
        let (source, personal) = match &node.source {
            Source::Bundled => anyhow::bail!("bundled providers cannot request draft access"),
            Source::Git(url) => {
                let revision = self.commit.as_ref().context("missing verified revision")?;
                ensure!(self.verified.is_some(), "unverified snapshot");
                return Ok((self.clone(), format!("{url} · {revision}")));
            }
            Source::Script { source, path } => {
                let revision = self.commit.as_ref().context("missing verified revision")?;
                ensure!(
                    self.distribution.is_some(),
                    "unverified distribution script"
                );
                return Ok((
                    self.clone(),
                    format!("{source}/{} · {revision}", path.display()),
                ));
            }
            Source::Local(_) => (self.path.clone(), false),
            Source::Personal(script) => {
                let expected = self.path.join(node.personal_entry());
                ensure!(
                    script.canonicalize()? == expected,
                    "personal script changed"
                );
                (expected, true)
            }
        };
        let loaded = self.loaded.borrow();
        ensure!(!loaded.changed, "loaded sources changed");
        let files = self.source_files(personal.then_some(&source), remaining)?;
        if self.watched.is_some() {
            // Frozen VMs bypass the normal read log, including lazy require().
            ensure!(
                self.verified.as_deref() == Some(&files),
                "draft source changed"
            );
        } else {
            for (path, bytes) in &files {
                if let Some(expected) = loaded.hashes.get(path) {
                    ensure!(
                        Sha256::digest(bytes).as_slice() == expected,
                        "draft source changed"
                    );
                } else {
                    ensure!(path.starts_with("lua"), "new plugin entry point");
                }
            }
            ensure!(
                loaded.hashes.keys().all(|p| files.contains_key(p)),
                "loaded draft source missing"
            );
        }
        let label = format!("{} · sha256 {:x}", source.display(), digest(&files));
        Ok((
            Self {
                verified: Some(Arc::new(files)),
                ..self.clone()
            },
            label,
        ))
    }

    /// Walk from the opened checkout one component at a time. A rename can
    /// invalidate a scan, but cannot redirect a subsequent open through a link.
    fn source_files(&self, script: Option<&Path>, remaining: &mut usize) -> Result<Sources> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let directory = flags | OFlags::DIRECTORY;
        let file = flags | OFlags::NONBLOCK;
        let watched = self.watched.is_some();
        let root = fs::File::from(open(&self.path, directory, Mode::empty())?);
        if let Some(expected) = self.watched {
            let metadata = root.metadata()?;
            ensure!(
                (metadata.dev(), metadata.ino()) == expected,
                "checkout changed since approval"
            );
        }
        let mut files = Sources::new();
        let mut pending = Vec::new();
        for dir in ["plugin", "lua"] {
            if dir == "plugin"
                && let Some(path) = script
            {
                // A profile entry under lua/config is already captured by
                // the module walk. Omit unrelated plugin/ scripts.
                if path.starts_with(self.path.join("lua/config")) {
                    continue;
                }
                // A standalone playground file gets one virtual plugin/
                // entry. Never enumerate its siblings or follow a link.
                let name = path.file_name().context("missing script name")?;
                let script = if path == self.path.join(name) {
                    openat(&root, name, file, Mode::empty())?
                } else {
                    ensure!(
                        path == self.path.join(dir).join(name),
                        "invalid script path"
                    );
                    let fd = openat(&root, dir, directory, Mode::empty())?;
                    openat(fd, name, file, Mode::empty())?
                };
                files.insert(
                    Path::new(dir).join(name),
                    source_file(script.into(), remaining, watched)?,
                );
            } else {
                match openat(&root, dir, directory, Mode::empty()) {
                    Ok(fd) => pending.push((PathBuf::from(dir), Dir::new(fd)?)),
                    Err(Errno::NOENT) => continue,
                    Err(error) => return Err(error).with_context(|| format!("opening {dir}")),
                }
            }
        }
        let mut budget = MAX_ENTRIES;
        while let Some((dir, entries)) = pending.last_mut() {
            let Some(entry) = entries.read() else {
                pending.pop();
                continue;
            };
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "." || name == ".." {
                continue;
            }
            budget = budget
                .checked_sub(1)
                .context("too many Lua source entries")?;
            let module = dir.starts_with("lua");
            let lua = Path::new(name).extension().is_some_and(|e| e == "lua");
            if watched && (editor_artifact(name) || (!module && !lua)) {
                continue;
            }
            let path = dir.join(name);
            ensure!(
                path.as_os_str().len() <= libc::PATH_MAX as usize,
                "Lua source path too long"
            );
            let parent = entries.fd()?;
            let kind = match entry.file_type() {
                FileType::Unknown => match statat(parent, name, AtFlags::SYMLINK_NOFOLLOW) {
                    Ok(stat) => FileType::from_raw_mode(stat.st_mode),
                    Err(Errno::NOENT) if watched => continue,
                    Err(error) => return Err(error.into()),
                },
                kind => kind,
            };
            ensure!(
                kind != FileType::Symlink,
                "linked Lua source {}",
                path.display()
            );
            let descend = module && kind == FileType::Directory;
            if !descend && !lua {
                continue;
            }
            ensure!(
                descend || kind == FileType::RegularFile,
                "invalid Lua source {}",
                path.display()
            );
            let flags = if descend { directory } else { file };
            let fd = match openat(parent, name, flags, Mode::empty()) {
                Ok(fd) => fd,
                // A delete between readdir and open is still a deletion.
                Err(Errno::NOENT) if watched => continue,
                Err(error) => {
                    return Err(error).with_context(|| format!("opening {}", path.display()));
                }
            };
            if descend {
                pending.push((path, Dir::new(fd)?));
            } else {
                let bytes = source_file(fd.into(), remaining, watched)
                    .with_context(|| format!("reading {}", path.display()))?;
                files.insert(path, bytes);
            }
        }
        Ok(files)
    }

    pub fn scripts(&self, lua: &Lua, node: &Node, syntax_only: bool) -> Result<()> {
        let mut paths = vec![];
        if let Source::Script { source, path } = &node.source {
            ensure!(
                matches!(&self.distribution, Some(Identity::Distribution { source: owner, .. }) if owner == source)
                    && path == &Path::new("plugin").join(&node.name)
                    && self.verified.is_some(),
                "unverified distribution entry point"
            );
            // Siblings share immutable bytes, never a VM or a module cache.
            paths.push(self.path.join(path));
        } else if matches!(node.source, Source::Personal(_))
            && node.personal_entry().starts_with("lua")
        {
            // Frozen personal snapshots contain all modules, but this one
            // file is the only entry point for its isolated VM.
            paths.push(self.path.join(node.personal_entry()));
        } else if let Some(sources) = &self.verified {
            for path in sources.keys() {
                if path.parent() == Some(Path::new("plugin"))
                    || (syntax_only && path.starts_with("lua"))
                {
                    paths.push(self.path.join(path));
                }
            }
        } else if let Source::Personal(path) = &node.source {
            paths.push(path.clone());
        } else {
            files(&self.path, &self.path.join("plugin"), false, &mut paths)?;
            if syntax_only {
                files(&self.path, &self.path.join("lua"), true, &mut paths)?;
            }
        }
        paths.sort();
        for path in paths {
            let bytes = self
                .read(lua, &path)?
                .with_context(|| format!("missing {}", path.display()))?;
            // Lua 5.1 shortens long chunk names in tracebacks. Keep the path
            // relative even when the config directory is a symlink.
            let name = if self.watched.is_some() {
                path.strip_prefix(&self.path)?.to_owned()
            } else if syntax_only {
                path
            } else if matches!(node.source, Source::Personal(_))
                && path.starts_with(self.path.join("lua/config"))
            {
                node.personal_entry()
            } else if matches!(node.source, Source::Personal(_))
                && !path.parent().is_some_and(|p| p.ends_with("plugin"))
            {
                PathBuf::from(path.file_name().context("missing script name")?)
            } else {
                Path::new("plugin").join(path.file_name().context("missing script name")?)
            };
            let script = lua::load(lua, &bytes, &name).into_function()?;
            if !syntax_only {
                script.call::<()>(())?;
                lua::check_budget(lua)?;
            }
        }
        Ok(())
    }
}

fn editor_artifact(name: &OsStr) -> bool {
    let bytes = name.as_bytes();
    matches!(bytes.first(), Some(b'.' | b'#' | b'~'))
        || matches!(bytes.last(), Some(b'~' | b'#'))
        || matches!(
            Path::new(name).extension().map(OsStr::as_bytes),
            Some(b"tmp" | b"bak" | b"swp" | b"swo")
        )
}

fn source_file(file: fs::File, remaining: &mut usize, watched: bool) -> Result<Vec<u8>> {
    let metadata = file.metadata()?;
    ensure!(metadata.is_file(), "invalid Lua source");
    // An atomic save can already have unlinked the file we just opened.
    ensure!(!watched || metadata.nlink() <= 1, "linked Lua source");
    let bytes = store::bounded(file, *remaining as u64)?;
    *remaining -= bytes.len();
    Ok(bytes)
}

fn digest(files: &Sources) -> sha2::digest::Output<Sha256> {
    let mut digest = Sha256::new();
    for (path, bytes) in files {
        digest.update(path.as_os_str().as_encoded_bytes());
        digest.update([0]);
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    digest.finalize()
}

fn confined(root: &Path, path: &Path) -> Result<Option<PathBuf>> {
    let path = match path.canonicalize() {
        Ok(path) => path,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        path.starts_with(root),
        "{} escapes plugin root",
        path.display()
    );
    Ok(Some(path))
}

fn files(root: &Path, dir: &Path, recurse: bool, out: &mut Vec<PathBuf>) -> Result<()> {
    let Some(canonical) = confined(root, dir)? else {
        return Ok(());
    };
    for entry in fs::read_dir(canonical)? {
        let entry = entry?;
        let path = entry.path();
        if recurse && entry.file_type()?.is_dir() {
            files(root, &path, true, out)?;
        } else if path.extension().is_some_and(|e| e == "lua") {
            out.push(path);
        }
    }
    Ok(())
}

fn compile_module(lua: &Lua, roots: &[SourceRoot], name: &str) -> Result<Function> {
    ensure!(name.len() <= 256, "module name too long");
    let mut module = PathBuf::from("lua");
    for part in name.split('.') {
        ensure!(
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')),
            "invalid module {name}"
        );
        module.push(part);
    }
    let mut found = None;
    for root in roots {
        for candidate in [module.with_extension("lua"), module.join("init.lua")] {
            let path = root.path.join(&candidate);
            if let Some(bytes) = root.read(lua, &path)? {
                ensure!(found.is_none(), "ambiguous module {name}");
                found = Some((candidate, bytes));
            }
        }
    }
    let (path, bytes) = found.with_context(|| format!("module {name} not found"))?;
    Ok(lua::load(lua, &bytes, &path).into_function()?)
}

pub(super) fn require(lua: &Lua, roots: Vec<SourceRoot>) -> Result<Function> {
    lua.set_app_data(Origins::default());
    let cache = lua.create_table()?;
    let loading = lua.create_table()?;
    Ok(lua.create_function(move |lua, name: String| {
        super::deny_debug(lua)?;
        let cached: Value = cache.raw_get(name.as_str())?;
        if !cached.is_nil() {
            return Ok(cached);
        }
        if loading.raw_get::<bool>(name.as_str())? {
            return Err(mlua::Error::runtime(format!("module cycle at {name}")));
        }
        let chunk = compile_module(lua, &roots, &name).map_err(mlua::Error::external)?;
        loading.raw_set(name.as_str(), true)?;
        let result = chunk.call::<Value>(name.as_str());
        loading.raw_set(name.as_str(), Value::Nil)?;
        let result = match result? {
            Value::Nil => Value::Boolean(true),
            other => other,
        };
        cache.raw_set(name, result.clone())?;
        Ok(result)
    })?)
}
