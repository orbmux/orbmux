//! Evaluate each configuration root separately. Keep personal inputs for
//! review-time drift checks, including files that return an empty list.
mod attachment;
mod connections;
mod interfaces;
mod layout;
mod modules;
mod style;
mod tab;
mod window;

pub use attachment::Attachment;
pub use connections::Connections;
pub(super) use interfaces::compose_interfaces;
pub use layout::{
    Layout, LayoutKind, LayoutNode, MAX_SPLIT_DEPTH, MAX_WINDOWS, MIN_WINDOW_HEIGHT,
    MIN_WINDOW_WIDTH,
};
pub use style::{Segment, Styles, ViewStyle};
pub use tab::{TabAction, TabConfig};
pub use window::WindowAction;

use super::{
    graph::{Key, Source},
    lua,
    paths::Roots,
};
use anyhow::{Context, Result, bail, ensure};
use mlua::{Lua, Table, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Placement {
    #[default]
    Current,
    Split,
    Vsplit,
    Popup,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dashboard {
    pub plugin: String,
    pub view: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ProviderChoice {
    Plugin(Dashboard),
    Disabled,
}

impl ProviderChoice {
    fn read(lua: &Lua, role: &'static str) -> Result<Option<Self>> {
        match lua.named_registry_value::<Value>(role)? {
            Value::Table(spec) => {
                fields(&spec, &["plugin", "view"], 0)?;
                Ok(Some(Self::Plugin(Dashboard::parse(&spec, role)?)))
            }
            Value::Boolean(false) => Ok(Some(Self::Disabled)),
            Value::String(name) if name.as_bytes() == b"bundled" => {
                let plugin = match role {
                    "dashboard" => super::BUNDLED_DASHBOARD_ID,
                    "reader" => super::BUNDLED_READER_ID,
                    "composer" => super::BUNDLED_COMPOSER_ID,
                    _ => unreachable!(),
                };
                Ok(Some(Self::Plugin(Dashboard {
                    plugin: plugin.into(),
                    view: role.into(),
                })))
            }
            _ => Ok(None),
        }
    }
}

impl Dashboard {
    fn parse(spec: &Table, role: &str) -> Result<Self> {
        let plugin = field(spec, "plugin")?.with_context(|| format!("missing {role} plugin"))?;
        ensure!(valid_owner(&plugin), "invalid {role} plugin name");
        let view = field(spec, "view")?.with_context(|| format!("missing {role} view"))?;
        view_name(&view, role)?;
        Ok(Self { plugin, view })
    }
}

// Identify a failed home declaration in diagnostics even when init.lua
// fails before returning the configuration.
#[derive(Clone, Copy, Debug)]
pub(super) struct InvalidHome(pub &'static str);

impl std::fmt::Display for InvalidHome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "plug.{}", self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Distribution {
    pub source: String,
    pub requested: String,
    pub origin: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Declarations {
    pub(super) root: PathBuf,
    pub(super) distributions: Vec<Distribution>,
    pub(super) layers: Vec<Declarations>,
    pub(super) resolved_lock: Option<super::store::Lock>,
    pub(super) reviewed: BTreeMap<String, super::trust::Identity>,
    // One layer can be reachable through several reviewed configurations.
    pub(super) publishers: BTreeSet<String>,
    pub(super) published: BTreeMap<String, Vec<(PathBuf, super::store::Entry)>>,
    pub(super) specs: Vec<Spec>,
    pub(super) diagnostics: Vec<String>,
    pub(super) placements: BTreeMap<String, Placement>,
    pub(super) dashboard: Option<ProviderChoice>,
    pub(super) reader: Option<ProviderChoice>,
    pub(super) composer: Option<ProviderChoice>,
    pub(super) layout: Option<Layout>,
    pub(super) styles: Styles,
    pub(super) tabs: TabConfig,
    pub(super) connections: Option<Connections>,
    pub(super) attachment: Option<Attachment>,
    pub(super) connections_source: Option<String>,
    pub(super) attachment_source: Option<String>,
    pub(super) interface_files: BTreeMap<&'static str, PathBuf>,
    files: BTreeMap<PathBuf, (PathBuf, Vec<u8>)>,
    listings: BTreeMap<PathBuf, Vec<PathBuf>>,
    pub(super) local_paths: BTreeMap<PathBuf, Option<PathBuf>>,
}

pub(super) const MAX_TRIGGERS: usize = 256;
const MAX_DISTRIBUTION_FILES: usize = 1024;

// Keep omissions distinct from defaults until all roots have contributed.
// Dependency indices are local to the declaring root, before alias resolution.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spec {
    pub base: String,
    pub alias: Option<String>,
    pub source: Source,
    pub origin: PathBuf,
    pub top_level: bool,
    // Preserve a rejected owner's alias for validation of its local consumers.
    pub excluded: bool,
    pub bare: bool,
    pub error: Option<String>,
    pub selection_error: Option<String>,
    pub inherit: Option<bool>,
    pub resolve: Option<bool>,
    pub api: Option<u32>,
    pub enabled: Option<bool>,
    pub pin: Option<bool>,
    pub dev: Option<bool>,
    pub requested: Option<String>,
    pub main: Option<String>,
    pub cmd: Option<Vec<String>>,
    pub event: Option<Vec<String>>,
    pub keys: Option<Vec<Key>>,
    pub opts: Option<serde_json::Value>,
    pub dependencies: Option<Vec<usize>>,
}

impl Spec {
    pub fn name(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.base)
    }

    pub fn new(base: String, source: Source, origin: PathBuf) -> Self {
        Self {
            alias: None,
            base,
            source,
            origin,
            top_level: true,
            excluded: false,
            bare: false,
            error: None,
            selection_error: None,
            inherit: None,
            resolve: None,
            api: None,
            enabled: None,
            pin: None,
            dev: None,
            requested: None,
            main: None,
            cmd: None,
            event: None,
            keys: None,
            opts: None,
            dependencies: None,
        }
    }

    fn read_selection(&mut self, t: &Table) -> Result<()> {
        self.resolve = flag(t, "resolve")?;
        ensure!(
            self.top_level || self.resolve != Some(true),
            "resolve requires a top-level declaration"
        );
        self.api = match t.raw_get::<Value>("api")? {
            Value::Nil => None,
            Value::Integer(n) if (1..=i64::from(u32::MAX)).contains(&n) => Some(n as u32),
            _ => bail!("api must be a positive integer"),
        };
        self.requested = git_ref(t)?;
        ensure!(
            matches!(self.source, Source::Git(_)) || self.requested.is_none(),
            "a Git ref requires a Git source"
        );
        Ok(())
    }
}

fn git_ref(t: &Table) -> Result<Option<String>> {
    let mut requested = None;
    for kind in ["branch", "tag", "commit"] {
        if let Some(reference) = field(t, kind)? {
            ensure!(requested.is_none(), "choose at most one Git ref");
            let value = format!("{kind}:{reference}");
            validate_ref(&value)?;
            requested = Some(value);
        }
    }
    Ok(requested)
}

// A nested require can read another source while Lua is evaluating the
// caller. Borrow only for compilation, never across a Lua invocation.
struct Inputs<'a> {
    root: &'a Path,
    snapshot: Option<&'a BTreeMap<PathBuf, Vec<u8>>>,
    files: BTreeMap<PathBuf, (PathBuf, Vec<u8>)>,
    remaining_files: usize,
    remaining: usize,
}

struct Reader<'a> {
    sources: &'a RefCell<Inputs<'a>>,
    snapshot: Option<&'a BTreeMap<PathBuf, Vec<u8>>>,
    lua: Lua,
    input: Declarations,
    imports: Vec<PathBuf>,
}

// Lua can throw an arbitrary string and a JSON type error can quote the
// rejected value. Keep locations, never the contents of either input.
pub(super) fn profile_error(error: anyhow::Error) -> anyhow::Error {
    if let Some(e) = error.downcast_ref::<serde_json::Error>() {
        return anyhow::anyhow!("invalid JSON at line {}, column {}", e.line(), e.column());
    }
    if let Some(e) = error.downcast_ref::<mlua::Error>() {
        return lua_error(Path::new("init.lua"), e);
    }
    error
}

fn lua_error(file: &Path, error: &mlua::Error) -> anyhow::Error {
    // Lua can abbreviate long paths. Take only the line number from the
    // diagnostic and always use the path supplied by the reader.
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let line = error
        .to_string()
        .split_once(&format!("{name}:"))
        .and_then(|(_, tail)| tail.split_once(':'))
        .and_then(|(n, _)| n.parse::<u32>().ok());
    let location = line.map(|n| format!(":{n}")).unwrap_or_default();
    anyhow::anyhow!("bad profile · check Lua in {}{location}", file.display())
}

pub fn read(roots: &Roots) -> Result<Declarations> {
    let mut input = personal(roots)?;
    if !input.distributions.is_empty() {
        super::distribution::load(roots, &mut input)?;
    }
    Ok(input)
}

// Use only the verified bytes. The logical source in root identifies the
// publisher in diagnostics and must never be treated as a local directory.
pub(super) fn downloaded(source: &str, files: &BTreeMap<PathBuf, Vec<u8>>) -> Result<Declarations> {
    let mut portable = false;
    let mut scripts = false;
    ensure!(
        files.len() <= MAX_DISTRIBUTION_FILES,
        "too many distribution files"
    );
    for path in files.keys() {
        ensure!(
            path.components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
            "unsafe distribution path"
        );
        if path.extension().is_some_and(|ext| ext == "lua") {
            scripts |= path.parent() == Some(Path::new("plugin"));
            portable |= path.parent() == Some(Path::new("lua/plugins"));
        }
    }
    let sources = RefCell::new(Inputs::new(Path::new(source), Some(files)));
    let mut reader = Reader::new(&sources)?;
    if files.contains_key(Path::new("init.lua")) {
        reader
            .init(Some(&reader.input.root.join("init.lua")))
            .context("init.lua")?;
    } else if portable {
        reader.init(None)?;
    } else {
        ensure!(
            scripts,
            "distribution requires init.lua, lua/plugins/*.lua or plugin/*.lua"
        );
    }
    super::distribution::scripts(source, files, &mut reader.input)?;
    Ok(reader.input)
}

pub(super) fn personal(roots: &Roots) -> Result<Declarations> {
    if !roots.config.try_exists()? {
        return Ok(Declarations::default());
    }
    let sources = RefCell::new(Inputs::new(&roots.config, None));
    let mut reader = Reader::new(&sources)?;
    // Keep an attempted home selection visible to the client even if
    // a later step, such as enumerating personal plugins, fails.
    if let Err(error) = reader.read_files() {
        if let Some(home) = reader.lua.app_data_ref::<InvalidHome>() {
            return Err(error.context(*home));
        }
        return Err(error);
    }
    let mut input = reader.input;
    input.files = std::mem::take(&mut sources.borrow_mut().files);
    Ok(input)
}

impl<'a> Reader<'a> {
    fn new(sources: &'a RefCell<Inputs<'a>>) -> Result<Self> {
        let inputs = sources.borrow();
        Ok(Self {
            sources,
            snapshot: inputs.snapshot,
            lua: lua::restricted()?,
            input: Declarations {
                root: inputs.root.to_owned(),
                ..Declarations::default()
            },
            imports: vec![],
        })
    }

    fn read_files(&mut self) -> Result<()> {
        let init = self.input.root.join("init.lua");
        if present(&init)? {
            self.init(Some(&init))
                .with_context(|| init.display().to_string())?;
        } else {
            self.init(None)?;
        }

        let scripts = self.input.root.join("plugin");
        if scripts.try_exists()? {
            for path in self.list(&scripts)? {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                self.script(name, path);
            }
        }
        for (name, relative) in PROFILE_SCRIPTS {
            let path = self.input.root.join(relative);
            if present(&path)? {
                self.script(name.into(), path);
            }
        }
        Ok(())
    }

    fn script(&mut self, name: String, path: PathBuf) {
        let mut node = Spec::new(name, Source::Personal(path.clone()), path.clone());
        if let Err(error) = self.sources.borrow_mut().source(&path) {
            node.error = Some(format!("{}: {error:#}", path.display()));
        }
        self.input.specs.push(node);
    }
}

// Treat a dangling symlink as a broken explicit choice.
fn present(path: &Path) -> Result<bool> {
    Ok(path.try_exists()? || path.is_symlink())
}

pub(super) const PROFILE_SCRIPTS: [(&str, &str); 2] = [
    ("config.keymaps", "lua/config/keymaps.lua"),
    ("config.autocmds", "lua/config/autocmds.lua"),
];

impl<'a> Inputs<'a> {
    fn new(root: &'a Path, snapshot: Option<&'a BTreeMap<PathBuf, Vec<u8>>>) -> Self {
        Self {
            root,
            snapshot,
            files: BTreeMap::new(),
            remaining_files: MAX_DISTRIBUTION_FILES,
            remaining: 16 * 1024 * 1024,
        }
    }

    fn confined(&self, path: &Path) -> Result<PathBuf> {
        if self.snapshot.is_some() {
            return Ok(path.to_owned());
        }
        let target = path
            .canonicalize()
            .with_context(|| path.display().to_string())?;
        ensure!(
            target.starts_with(self.root.canonicalize()?),
            "{} escapes config root",
            path.display()
        );
        Ok(target)
    }

    fn source(&mut self, path: &Path) -> Result<&[u8]> {
        let target = self.confined(path)?;
        let file = path.strip_prefix(self.root)?;
        let location = || file.display().to_string();
        if let Some(snapshot) = self.snapshot {
            let bytes = snapshot.get(file).with_context(location)?;
            // Count repeated imports even when the file returns an empty list.
            self.remaining_files = self
                .remaining_files
                .checked_sub(1)
                .context("too many distribution imports")?;
            self.remaining = self
                .remaining
                .checked_sub(bytes.len())
                .context("Lua inputs exceed 16 MiB")?;
            return Ok(bytes);
        }
        let info = target.metadata().with_context(location)?;
        ensure!(
            info.is_file() && info.len() <= self.remaining as u64,
            "invalid or oversized Lua file: {}",
            path.display()
        );
        let bytes =
            super::store::read_bounded(&target, self.remaining as u64).with_context(location)?;
        self.remaining = self
            .remaining
            .checked_sub(bytes.len())
            .context("Lua inputs exceed 16 MiB")?;
        Ok(&self
            .files
            .entry(path.to_owned())
            .or_insert((target, bytes))
            .1)
    }
}

impl Reader<'_> {
    fn list(&mut self, dir: &Path) -> Result<Vec<PathBuf>> {
        if let Some(snapshot) = self.snapshot {
            let relative = dir.strip_prefix(&self.input.root)?;
            // A tracked placeholder can keep an otherwise empty import directory.
            let mut entries = snapshot
                .keys()
                .filter(|p| *p != relative && p.starts_with(relative))
                .peekable();
            ensure!(
                entries.peek().is_some(),
                "missing distribution import {}",
                relative.display()
            );
            return Ok(entries
                .filter(|p| {
                    p.parent() == Some(relative) && p.extension().is_some_and(|e| e == "lua")
                })
                .map(|p| self.input.root.join(p))
                .collect());
        }
        self.sources.borrow().confined(dir)?;
        let mut files = vec![];
        for entry in fs::read_dir(dir).with_context(|| dir.display().to_string())? {
            let path = entry?.path();
            if path.extension().is_some_and(|ext| ext == "lua") {
                ensure!(files.len() < 1024, "too many Lua files");
                files.push(path);
            }
        }
        files.sort();
        self.input.listings.insert(dir.to_owned(), files.clone());
        Ok(files)
    }

    fn interfaces(lua: &Lua, plug: &Table) -> Result<()> {
        for (name, slot) in [
            ("place", "placements"),
            ("style", "style"),
            ("tabs", "tabs"),
            ("connect", "connect"),
            ("attach", "attach"),
        ] {
            plug.set(
                name,
                lua.create_function(move |lua, (rules, extra): (Table, mlua::MultiValue)| {
                    if !extra.is_empty() || !lua.named_registry_value::<Value>(slot)?.is_nil() {
                        return Err(mlua::Error::runtime(format!(
                            "expected one {name}(rules) call"
                        )));
                    }
                    interfaces::record(lua, slot);
                    lua.set_named_registry_value(slot, rules)
                })?,
            )?;
        }
        for name in ["dashboard", "layout", "reader", "composer"] {
            plug.set(
                name,
                lua.create_function(move |lua, mut args: mlua::MultiValue| {
                    if matches!(name, "reader" | "composer") {
                        if !lua.named_registry_value::<Value>(name)?.is_nil() {
                            return Err(mlua::Error::runtime(format!("choose one {name}")));
                        }
                    } else if lua.set_app_data(InvalidHome(name)).is_some() {
                        return Err(mlua::Error::runtime("choose one dashboard or layout"));
                    }
                    interfaces::record(
                        lua,
                        match name {
                            "layout" | "dashboard" => "home",
                            _ => name,
                        },
                    );
                    match args.pop_front().filter(|_| args.is_empty()) {
                        Some(Value::Table(spec)) => lua.set_named_registry_value(name, spec),
                        Some(Value::String(value))
                            if name != "layout" && value.as_bytes() == b"bundled" =>
                        {
                            lua.set_named_registry_value(name, value)
                        }
                        Some(Value::Boolean(false)) if name != "layout" => {
                            lua.set_named_registry_value(name, false)
                        }
                        _ if name == "layout" => {
                            Err(mlua::Error::runtime("layout expects one table"))
                        }
                        _ => Err(mlua::Error::runtime(format!(
                            "{name} expects one table, 'bundled' or false"
                        ))),
                    }
                })?,
            )?;
        }
        Ok(())
    }

    fn init(&mut self, init: Option<&Path>) -> Result<()> {
        let lua = self.lua.clone();
        let plug = lua.create_table()?;
        plug.set(
            "setup",
            lua.create_function(|lua, specs: Value| {
                if specs.is_nil() || !lua.named_registry_value::<Value>("specs")?.is_nil() {
                    return Err(mlua::Error::runtime("expected one setup(specs) call"));
                }
                interfaces::record(lua, "setup");
                lua.set_named_registry_value("specs", specs)
            })?,
        )?;
        Self::interfaces(&lua, &plug)?;
        lua.set_app_data(interfaces::Origins::default());
        self.evaluate(init, plug)?;
        self.input.interface_files = lua.remove_app_data::<interfaces::Origins>().unwrap().files;
        self.input.dashboard =
            self.setting("dashboard", ProviderChoice::read(&lua, "dashboard"))?;
        self.input.reader = self.setting("reader", ProviderChoice::read(&lua, "reader"))?;
        self.input.composer = self.setting("composer", ProviderChoice::read(&lua, "composer"))?;
        if let Some(spec) = lua.named_registry_value::<Option<Table>>("layout")? {
            self.input.layout = Some(self.setting("layout", Layout::parse(&spec))?);
        }
        if let Some(spec) = lua.named_registry_value::<Option<Table>>("tabs")? {
            self.input.tabs = self.setting("tabs", TabConfig::parse(&spec))?;
        }
        if let Some(spec) = lua.named_registry_value::<Option<Table>>("attach")? {
            self.input.attachment = Some(self.setting("attach", Attachment::parse(&spec))?);
        }
        if let Some(spec) = lua.named_registry_value::<Option<Table>>("style")? {
            self.input.styles = self.setting("style", Styles::parse(&spec))?;
        }
        if let Some(spec) = lua.named_registry_value::<Option<Table>>("connect")? {
            self.input.connections = Some(self.setting("connect", Connections::parse(&spec))?);
        }
        if let Some(rules) = lua.named_registry_value::<Option<Table>>("placements")? {
            self.input.placements = self.setting("place", Self::placements(rules))?;
        }
        if self.snapshot.is_none() && self.input.distributions.is_empty() {
            compose_interfaces(&mut self.input)?;
        }
        lua::check_budget(&lua)
    }

    // Validation happens after all modules have run. Attribute it to the
    // file that issued the call, including when a helper declared the rule.
    fn setting<T>(&self, name: &str, result: Result<T>) -> Result<T> {
        result.map_err(|error| {
            let slot = match name {
                "dashboard" | "layout" => "home",
                "place" => "placements",
                _ => name,
            };
            let file = &self.input.interface_files[slot];
            let file = file.strip_prefix(&self.input.root).unwrap_or(file);
            if let Some(lua) = error.downcast_ref::<mlua::Error>() {
                return lua_error(file, lua).context(format!("plug.{name}"));
            }
            error.context(format!("{} plug.{name}", file.display()))
        })
    }

    fn placements(rules: Table) -> Result<BTreeMap<String, Placement>> {
        let mut placements = BTreeMap::new();
        for entry in rules.pairs::<Value, Value>() {
            ensure!(placements.len() < 1024, "too many placement rules");
            let (key, value) = entry?;
            let name = text(&key).context("invalid placement key")?;
            ensure!(valid_owner(&name), "invalid placement plugin name");
            let placement = match text(&value)
                .with_context(|| format!("placement for {name}"))?
                .as_str()
            {
                "current" => Placement::Current,
                "split" => Placement::Split,
                "vsplit" => Placement::Vsplit,
                "popup" => Placement::Popup,
                _ => {
                    bail!("invalid placement for {name}, expected current, split, vsplit or popup")
                }
            };
            placements.insert(name, placement);
        }
        Ok(placements)
    }

    fn import(&mut self, module: &str) -> Result<()> {
        ensure!(
            module.split('.').all(valid_component),
            "invalid import path"
        );
        ensure!(self.imports.len() < 32, "import nesting limit exceeded");
        let dir = self.input.root.join("lua").join(module.replace('.', "/"));
        let mut paths = self.list(&dir)?;
        paths.sort_by_key(|p| p.file_name().unwrap() != "init.lua");
        for path in paths {
            let target = self.sources.borrow().confined(&path)?;
            if self.imports.contains(&target) {
                let chain: Vec<_> = self
                    .imports
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect();
                bail!("import cycle: {} -> {}", chain.join(" -> "), path.display());
            }
            self.imports.push(target);
            let specs = self.evaluate_file(&path)?;
            self.specs(specs, &path)
                .with_context(|| path.display().to_string())?;
            self.imports.pop();
        }
        Ok(())
    }

    fn specs(&mut self, specs: Value, origin: &Path) -> Result<()> {
        for spec in list(specs)? {
            lua::check_budget(&self.lua)?;
            if let Some(t) = spec.as_table()
                && let Some(source) = field(t, "distribution")?
            {
                fields(t, &["distribution", "branch", "tag", "commit"], 0)?;
                ensure!(
                    self.input.distributions.len() < 512,
                    "too many distribution declarations"
                );
                self.input.distributions.push(Distribution {
                    source: git_source(&source)?,
                    requested: git_ref(t)?.unwrap_or_else(|| "HEAD".into()),
                    origin: origin.to_owned(),
                });
                continue;
            }
            if let Some(t) = spec.as_table()
                && let Some(module) = field(t, "import")?
            {
                fields(t, &["import"], 0)?;
                self.import(&module)?;
                continue;
            }
            if let Err(e) = self.spec(spec, origin, 0) {
                if self.snapshot.is_some() {
                    return Err(e);
                }
                self.input
                    .diagnostics
                    .push(format!("{}: {e:#}", origin.display()));
            }
        }
        Ok(())
    }

    fn spec(&mut self, spec: Value, origin: &Path, depth: usize) -> Result<usize> {
        ensure!(
            depth < 32 && self.input.specs.len() + depth < 512,
            "too many nested plugin declarations"
        );
        let t = match spec {
            Value::String(s) => self.lua.create_sequence_from([s])?,
            Value::Table(t) => t,
            _ => bail!("expected a repository string or spec table"),
        };
        ensure!(
            t.raw_get::<Value>("distribution")?.is_nil(),
            "distribution requires a top-level declaration"
        );
        if self.snapshot.is_some() {
            ensure!(
                t.raw_get::<Value>("dir")?.is_nil() && t.raw_get::<Value>("dev")?.is_nil(),
                "distributions cannot use dir or dev · use a Git plugin or personal override"
            );
        }
        let dir = field(&t, "dir")?;
        let url = field(&t, "url")?;
        let first = t.raw_get::<Value>(1)?;
        let source = if let Some(dir) = dir.as_deref() {
            let path = if let Some(rest) = dir.strip_prefix("~/") {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
                    .context("dir needs an absolute HOME")?;
                home.join(rest)
            } else {
                self.input.root.join(dir)
            };
            self.input
                .local_paths
                .insert(path.clone(), path.canonicalize().ok());
            Source::Local(path)
        } else {
            let url = match url.as_deref() {
                Some(url) => git_source(url)?,
                None => git_source(&text(&first)?)?,
            };
            Source::Git(url)
        };
        let base = match &source {
            Source::Git(s) => s.rsplit(['/', ':']).next().unwrap(),
            Source::Local(p) => p
                .file_name()
                .and_then(|n| n.to_str())
                .context("invalid dir basename")?,
            Source::Personal(_) | Source::Script { .. } | Source::Bundled => unreachable!(),
        }
        .trim_end_matches(".git");
        let mut node = Spec::new(base.to_owned(), source, origin.to_owned());
        node.alias = field(&t, "name")?;
        ensure!(valid_plugin_name(node.name()), "invalid plugin name");
        node.top_level = depth == 0;
        let result = (|| {
            let sources = usize::from(dir.is_some())
                + usize::from(url.is_some())
                + usize::from(!first.is_nil());
            ensure!(sources == 1, "choose exactly one repository, url or dir");
            let count = fields(
                &t,
                &[
                    "url",
                    "dir",
                    "name",
                    "branch",
                    "tag",
                    "commit",
                    "enabled",
                    "inherit",
                    "resolve",
                    "api",
                    "pin",
                    "dev",
                    "dependencies",
                    "cmd",
                    "event",
                    "keys",
                    "opts",
                    "main",
                ],
                1,
            )?;
            if let Err(error) = node.read_selection(&t) {
                node.selection_error = Some(error.to_string());
                return Err(error);
            }
            // A dependency can constrain its owner's version and API without
            // providing a second set of settings for that owner.
            node.bare = count == 1
                || (!node.top_level
                    && count
                        == 1 + usize::from(node.alias.is_some())
                            + usize::from(node.requested.is_some())
                            + usize::from(node.api.is_some()));
            node.inherit = flag(&t, "inherit")?;
            node.enabled = flag(&t, "enabled")?;
            node.pin = flag(&t, "pin")?;
            node.dev = flag(&t, "dev")?;
            ensure!(
                node.dev.is_none() || dir.is_some(),
                "dev requires a local dir"
            );
            if let Some(main) = field(&t, "main")? {
                ensure!(main.split('.').all(valid_component), "invalid main module");
                node.main = Some(main);
            }
            node.cmd = triggers(&t, "cmd", command)?;
            node.event = triggers(&t, "event", event)?;
            let keys = optional_list(&t, "keys")?;
            let commands = node.cmd.as_deref().unwrap_or_default();
            let events = node.event.as_deref().unwrap_or_default();
            ensure!(
                commands.len() + events.len() + keys.as_ref().map_or(0, Vec::len) <= MAX_TRIGGERS,
                "too many plugin triggers"
            );
            let bytes: usize = commands.iter().chain(events).map(String::len).sum();
            let mut sources = self.sources.borrow_mut();
            sources.remaining = sources
                .remaining
                .checked_sub(bytes)
                .context("oversized triggers")?;
            if let Some(keys) = keys {
                let mut parsed = Vec::with_capacity(keys.len());
                for value in keys {
                    let keymap = value.as_table().context("expected key table")?;
                    fields(keymap, &["desc"], 2)?;
                    let lhs = text(&keymap.raw_get(1)?)?;
                    let target = text(&keymap.raw_get(2)?)?;
                    key(&lhs)?;
                    let command = rhs(&target)?.to_owned();
                    let desc = field(keymap, "desc")?;
                    let bytes = lhs.len() + target.len() + desc.as_ref().map_or(0, String::len);
                    sources.remaining = sources
                        .remaining
                        .checked_sub(bytes)
                        .context("oversized keys")?;
                    parsed.push(Key { lhs, command, desc });
                }
                node.keys = Some(parsed);
            }
            let opts = t.raw_get::<Value>("opts")?;
            if !opts.is_nil() {
                ensure!(opts.is_table(), "opts must be a data table");
                node.opts = Some(data(opts, 0, &mut sources.remaining)?);
            }
            drop(sources);
            if let Some(deps) = optional_list(&t, "dependencies")? {
                let mut dependencies = vec![];
                for dep in deps {
                    dependencies.push(self.spec(dep, origin, depth + 1)?);
                }
                node.dependencies = Some(dependencies);
            }
            Ok::<(), anyhow::Error>(())
        })();
        if let Err(error) = result {
            if self.snapshot.is_some() {
                return Err(error);
            }
            node.error = Some(format!("{}: {}: {error:#}", origin.display(), node.name()));
        }
        let index = self.input.specs.len();
        self.input.specs.push(node);
        Ok(index)
    }
}

pub(crate) fn valid_owner(name: &str) -> bool {
    // Personal scripts use their exact filename, including spaces and Unicode.
    (name.len() <= 255 && name.ends_with(".lua") && !name.contains(['/', '\\']))
        || valid_plugin_name(name)
}

pub(super) fn dashboard_name(name: &str) -> Result<()> {
    view_name(name, "dashboard")
}

pub(super) fn view_name(name: &str, role: &str) -> Result<()> {
    ensure!(valid_plugin_name(name), "invalid {role} view name");
    Ok(())
}

pub(crate) fn valid_plugin_name(name: &str) -> bool {
    name.len() <= 128
        && name
            .strip_prefix('.')
            .unwrap_or(name)
            .split('.')
            .all(valid_component)
}

fn valid_component(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub fn git_source(source: &str) -> Result<String> {
    ensure!(
        source.len() <= 2048
            && !source.contains(['?', '#', '\\', '%'])
            && !source.contains(|c: char| c.is_control() || c.is_whitespace()),
        "invalid Git source"
    );
    let (host, path) = if let Some(url) = source.strip_prefix("https://") {
        ensure!(
            !url.contains('@'),
            "credentials in HTTPS sources are not allowed"
        );
        url.split_once('/').context("invalid HTTPS source")?
    } else if let Some(url) = source.strip_prefix("ssh://") {
        url.split_once('/').context("invalid SSH source")?
    } else if source.contains('@') {
        source.split_once(':').context("invalid SSH source")?
    } else {
        let (owner, repo) = source
            .split_once('/')
            .context("expected owner/repo, HTTPS or SSH")?;
        let repo = repo.trim_end_matches(".git");
        ensure!(
            !owner.starts_with('-')
                && valid_component(owner)
                && repo.split('.').all(valid_component),
            "invalid GitHub repository"
        );
        return Ok(format!("https://github.com/{owner}/{repo}.git"));
    };
    let host = if let Some((user, host)) = host.split_once('@') {
        ensure!(
            valid_component(user) && !user.starts_with('-'),
            "invalid SSH username"
        );
        host
    } else {
        host
    };
    let host = if let Some((host, port)) = host.split_once(':') {
        ensure!(port.parse::<u16>().is_ok(), "invalid Git port");
        host
    } else {
        host
    };
    ensure!(
        host.split('.').all(valid_component)
            && !host.starts_with('-')
            && !path.is_empty()
            && !path.starts_with('-')
            && path.split('/').all(|p| !matches!(p, "." | ".."))
            && path
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-~+".contains(&b)),
        "invalid Git source"
    );
    Ok(source.to_owned())
}

pub fn validate_ref(requested: &str) -> Result<()> {
    if requested == "HEAD" {
        return Ok(());
    }
    match requested.split_once(':') {
        Some(("commit", id)) => ensure!(
            id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "expected full Git commit ID"
        ),
        Some(("branch" | "tag", name)) => ensure!(
            !name.starts_with('-')
                && !name.ends_with('.')
                && name != "@"
                && !name.contains("..")
                && !name.contains("@{")
                && !name.contains(['~', '^', ':', '?', '*', '[', '\\'])
                && !name.contains(|c: char| c.is_control() || c.is_whitespace())
                && name
                    .split('/')
                    .all(|p| !p.is_empty() && !p.starts_with('.') && !p.ends_with(".lock")),
            "invalid Git ref"
        ),
        _ => bail!("invalid Git revision"),
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Builtin {
    CheckHealth,
    Commands,
    Drafts,
    DraftDiscard,
    Help,
    Inspect,
    LuaEval,
    LuaScratch,
    Messages,
    NextWaiting,
    Plug,
    Tab,
    ThreadNew,
    Window,
}

impl Builtin {
    pub const ALL: [Self; 14] = [
        Self::CheckHealth,
        Self::Commands,
        Self::Drafts,
        Self::DraftDiscard,
        Self::Help,
        Self::Inspect,
        Self::LuaEval,
        Self::LuaScratch,
        Self::Messages,
        Self::NextWaiting,
        Self::Plug,
        Self::Tab,
        Self::ThreadNew,
        Self::Window,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::CheckHealth => "checkhealth",
            Self::Commands => "Commands",
            Self::Drafts => "Drafts",
            Self::DraftDiscard => "DraftDiscard",
            Self::Help => "help",
            Self::Inspect => "Inspect",
            Self::LuaEval => "lua",
            Self::LuaScratch => "Lua",
            Self::Messages => "Messages",
            Self::NextWaiting => "NextWaiting",
            Self::Plug => "Plug",
            Self::Tab => "Tab",
            Self::ThreadNew => "ThreadNew",
            Self::Window => "Window",
        }
    }

    pub fn find(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|cmd| cmd.name() == name)
    }
}

pub fn command(name: &str) -> Result<()> {
    ensure!(
        Builtin::find(name).is_none(),
        ":{name} is a built-in command"
    );
    command_name(name)
}

pub(super) fn command_name(name: &str) -> Result<()> {
    ensure!(
        name.len() <= 256
            && name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
        "invalid command name"
    );
    Ok(())
}

pub fn event(name: &str) -> Result<()> {
    ensure!(
        matches!(
            name,
            "DashboardEnter" | "ThreadEnter" | "ThreadStatusChanged"
        ),
        "unknown event"
    );
    Ok(())
}

pub fn key(lhs: &str) -> Result<char> {
    let mut chars = lhs
        .strip_prefix("<prefix>")
        .context("expected <prefix> chord")?
        .chars();
    let c = chars.next().context("empty prefix chord")?;
    ensure!(
        !c.is_control() && chars.next().is_none(),
        "expected one prefix key"
    );
    Ok(c)
}

pub fn rhs(target: &str) -> Result<&str> {
    let name = target
        .strip_prefix("<cmd>")
        .and_then(|s| s.strip_suffix("<cr>"))
        .context("expected <cmd>Name<cr>")?;
    command(name)?;
    Ok(name)
}

fn text(v: &Value) -> Result<String> {
    let s = v.as_string().context("expected a string")?.to_str()?;
    ensure!(
        !s.is_empty() && s.len() <= 4096 && !s.contains(char::is_control),
        "invalid string"
    );
    Ok(s.to_owned())
}

fn field(t: &Table, name: &str) -> Result<Option<String>> {
    match t.raw_get(name)? {
        Value::Nil => Ok(None),
        v => Ok(Some(text(&v).with_context(|| name.to_owned())?)),
    }
}

fn flag(t: &Table, name: &str) -> Result<Option<bool>> {
    match t.raw_get(name)? {
        Value::Nil => Ok(None),
        Value::Boolean(flag) => Ok(Some(flag)),
        _ => bail!("{name} must be a boolean"),
    }
}

pub(super) fn fields(t: &Table, allowed: &[&str], positional: i64) -> Result<usize> {
    let mut count = 0;
    for pair in t.clone().pairs::<Value, Value>() {
        match pair?.0 {
            Value::Integer(i) if (1..=positional).contains(&i) => (),
            Value::String(s) => {
                let name = s.to_str()?;
                ensure!(
                    name.len() <= 128 && !name.contains(char::is_control),
                    "invalid field name"
                );
                ensure!(allowed.contains(&name.as_ref()), "unknown field {name}");
            }
            _ => bail!("unexpected table key"),
        }
        count += 1;
    }
    Ok(count)
}

fn list(value: Value) -> Result<Vec<Value>> {
    let t = value.as_table().context("expected a list")?;
    let len = t.raw_len();
    ensure!(
        len <= 1024 && fields(t, &[], len as i64)? == len,
        "expected a dense list of at most 1024 entries"
    );
    Ok(t.clone().sequence_values().collect::<mlua::Result<_>>()?)
}

fn optional_list(t: &Table, name: &str) -> Result<Option<Vec<Value>>> {
    match t.raw_get(name)? {
        Value::Nil => Ok(None),
        value => list(value).map(Some).with_context(|| name.to_owned()),
    }
}

fn triggers(
    t: &Table,
    name: &str,
    validate: fn(&str) -> Result<()>,
) -> Result<Option<Vec<String>>> {
    let values = match t.raw_get(name)? {
        Value::Nil => return Ok(None),
        v @ Value::String(_) => vec![v],
        v => list(v)?,
    };
    values
        .iter()
        .map(|v| {
            let s = text(v)?;
            validate(&s)?;
            Ok(s)
        })
        .collect::<Result<_>>()
        .map(Some)
}

// Bound expansion of shared or recursive tables when copying out of the VM.
fn data(value: Value, depth: usize, remaining: &mut usize) -> Result<serde_json::Value> {
    ensure!(depth < 32, "opts nesting limit exceeded");
    *remaining = remaining.checked_sub(64).context("oversized opts")?;
    Ok(match value {
        Value::Boolean(b) => b.into(),
        Value::Integer(i) => i.into(),
        Value::Number(n) if n.is_finite() => n.into(),
        Value::String(s) => {
            *remaining = remaining
                .checked_sub(s.as_bytes().len())
                .context("oversized opts")?;
            s.to_str()?.to_owned().into()
        }
        Value::Table(t) if t.raw_len() > 0 => list(Value::Table(t))?
            .into_iter()
            .map(|v| data(v, depth + 1, remaining))
            .collect::<Result<Vec<_>>>()?
            .into(),
        Value::Table(t) => {
            let mut object = serde_json::Map::new();
            for pair in t.pairs::<Value, Value>() {
                let (key, value) = pair?;
                let key = text(&key)?;
                *remaining = remaining.checked_sub(key.len()).context("oversized opts")?;
                object.insert(key, data(value, depth + 1, remaining)?);
            }
            object.into()
        }
        _ => bail!("opts must contain data only"),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::graph::{Source, resolve};

    #[test]
    fn dev_is_an_opt_in_boolean_for_local_directories_only() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        fs::write(
            roots.config.join("init.lua"),
            r#"require('plug').setup({
                { dir = 'columns.orbmux', name = 'columns', dev = true },
                { dir = 'manual', dev = false },
                { dir = 'ordinary' },
                'alice/remote',
                { dir = 'wrong', dev = 'true' },
                { 'alice/repo', dev = true },
                { url = 'https://example.com/other.git', dev = false },
            })"#,
        )?;
        let graph = resolve(&read(&roots)?);
        for name in ["columns", "manual", "ordinary", "remote"] {
            let node = graph.get(name).unwrap();
            assert!(node.error.is_none(), "{:?}", node.error);
            assert_eq!(node.dev, name == "columns", "{name}");
        }
        for (name, reason) in [("wrong", "boolean"), ("repo", "dir"), ("other", "dir")] {
            let error = graph.get(name).unwrap().error.as_deref().unwrap();
            assert!(error.contains("dev") && error.contains(reason), "{error}");
        }
        Ok(())
    }

    #[test]
    fn placement_is_independent_of_installation_and_accepts_each_position() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let init = roots.config.join("init.lua");
        fs::write(
            &init,
            r#"
                local plug = require("plug")
                plug.place({
                    ["scratch.lua"] = "popup", ["notes.orbmux"] = "current",
                    journal = "split", ["worklog.lua"] = "vsplit",
                    ["My résumé.lua"] = "popup",
                })
                plug.setup({ { "alice/notes.orbmux", name = "journal" } })
            "#,
        )?;
        let input = read(&roots)?;
        assert_eq!(input.placements["scratch.lua"], Placement::Popup);
        assert_eq!(input.placements["notes.orbmux"], Placement::Current);
        assert_eq!(input.placements["journal"], Placement::Split);
        assert_eq!(input.placements["worklog.lua"], Placement::Vsplit);
        assert_eq!(input.placements["My résumé.lua"], Placement::Popup);
        assert_eq!(input.specs.len(), 1);
        assert_eq!(input.specs[0].name(), "journal");
        fs::write(&init, r#"require("plug").setup({"alice/notes.orbmux"})"#)?;
        assert!(read(&roots)?.placements.is_empty());
        Ok(())
    }

    #[test]
    fn placement_rejects_invalid_or_unbounded_rules() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        for invalid in [
            "place()",
            "place('split')",
            "place({}, {})",
            "place({}) place({})",
            "place({'split'})",
            "place({[''] = 'split'})",
            "place({['../plugin'] = 'split'})",
            "place({['../notes.lua'] = 'split'})",
            "place({[string.rep('x', 252)..'.lua'] = 'popup'})",
            "place({[string.rep('x', 129)] = 'popup'})",
            "place({notes = 42})",
            "place({notes = 'other'})",
            "local t = {} for i=1,1025 do t['p'..i]='split' end place(t)",
        ] {
            fs::write(
                roots.config.join("init.lua"),
                format!("local place = require('plug').place\n{invalid}"),
            )?;
            assert!(read(&roots).is_err(), "{invalid}");
        }
        Ok(())
    }

    #[test]
    fn checkout_basename_can_start_with_dot() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        fs::write(
            roots.config.join("init.lua"),
            r#"require('plug').setup({{dir=".local"}})"#,
        )?;
        let graph = resolve(&read(&roots)?);
        assert!(graph.get(".local").is_some(), "{:?}", graph.diagnostics);
        Ok(())
    }

    #[test]
    fn registrations_reject_reserved_and_oversized_names() {
        assert!(command("ThreadNew").is_err());
        assert!(command("Commands").is_err());
        assert!(command("help").is_err());
        assert!(command("helpExtra").is_ok());
        assert!(command("NextWaiting").is_err());
        assert!(command("Window").is_err());
        assert!(command("Tab").is_err());
        assert!(command("NextWaitingCustom").is_ok());
        assert!(command(&"W".repeat(257)).is_err());
    }

    #[test]
    fn configs_cannot_expand_unbounded_registration_lists() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        fs::write(
            roots.config.join("init.lua"),
            r#"
            local keys = {}
            for i = 1, 257 do keys[i] = { "<prefix>W", "<cmd>Wait<cr>" } end
            require("plug").setup({{ "alice/tool", keys = keys }})
        "#,
        )?;
        let graph = resolve(&read(&roots)?);
        assert!(graph.get("tool").unwrap().error.is_some());
        Ok(())
    }

    #[test]
    fn portable_directory_matches_explicit_import() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().join("config"),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        assert_eq!(read(&roots)?, Declarations::default());
        assert!(!roots.config.exists());
        let dir = roots.config.join("lua/plugins");
        let init = roots.config.join("init.lua");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("z.lua"), "return {'alice/last'}")?;
        fs::write(dir.join("a.lua"), "return {'alice/second'}")?;
        fs::write(
            dir.join("init.lua"),
            "assert(require('plug') and not seen and not os and not orb) seen = true return {'alice/first'}",
        )?;
        let discovered = read(&roots)?;
        let names = |d: &Declarations| {
            d.specs
                .iter()
                .map(|s| s.name().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&discovered), ["first", "second", "last"]);
        assert!(!init.exists());
        assert_eq!(fs::read_dir(&roots.config)?.count(), 1);
        fs::create_dir(roots.config.join("plugin"))?;
        fs::write(
            roots.config.join("plugin/mine.lua"),
            "error('runtime only')",
        )?;
        let with_script = read(&roots)?;
        assert_eq!(names(&with_script), ["first", "second", "last", "mine.lua"]);
        for setup in ["'plugins'", "{{import='plugins'}}"] {
            fs::write(&init, format!("require('plug').setup({setup})"))?;
            let explicit = read(&roots)?;
            assert_eq!(explicit.specs, with_script.specs);
            assert_eq!(explicit.listings, with_script.listings);
            assert_ne!(explicit, with_script, "review must notice a new root");
        }
        fs::write(&init, "")?;
        assert_eq!(names(&read(&roots)?), ["mine.lua"]);
        fs::write(&init, "require('plug').setup({'bob/only'})")?;
        assert_eq!(names(&read(&roots)?), ["only", "mine.lua"]);
        fs::write(&init, "error('broken root')")?;
        assert!(read(&roots).is_err());
        fs::remove_file(&init)?;
        std::os::unix::fs::symlink("missing.lua", &init)?;
        assert!(read(&roots).is_err(), "a broken root is still explicit");
        Ok(())
    }

    #[test]
    fn portable_directory_rejects_a_second_setup_like_explicit_import() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().join("config"),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let dir = roots.config.join("lua/plugins");
        fs::create_dir_all(&dir)?;
        fs::write(
            dir.join("board.lua"),
            "require('plug').setup({'alice/hidden'}) return {'alice/board'}",
        )?;
        let automatic = read(&roots);
        fs::write(
            roots.config.join("init.lua"),
            "require('plug').setup('plugins')",
        )?;
        for result in [automatic, read(&roots)] {
            let error = format!("{:#}", result.unwrap_err());
            assert!(error.contains("lua/plugins/board.lua"), "{error}");
        }
        Ok(())
    }

    #[test]
    fn portable_directory_identifies_an_unreadable_file() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;

        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().join("config"),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let dir = roots.config.join("lua/plugins");
        fs::create_dir_all(&dir)?;
        let file = dir.join("board.lua");
        fs::write(&file, "return {}")?;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000))?;
        // A privileged test runner can still read a mode-000 file.
        if fs::File::open(&file).is_err() {
            let error = format!("{:#}", read(&roots).unwrap_err());
            assert!(error.contains("lua/plugins/board.lua"), "{error}");
        }
        Ok(())
    }

    #[test]
    fn portable_directory_rejects_bad_lists_cycles_and_escapes() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().join("config"),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let dir = roots.config.join("lua/plugins");
        fs::create_dir_all(&dir)?;
        let file = dir.join("board.lua");
        for body in ["return {cmd='Board'}", "return {{import='plugins'}}"] {
            fs::write(&file, body)?;
            let error = format!("{:#}", read(&roots).unwrap_err());
            assert!(error.contains("board.lua"), "{error}");
        }
        fs::rename(&file, home.path().join("external.lua"))?;
        std::os::unix::fs::symlink(home.path().join("external.lua"), file)?;
        let error = format!("{:#}", read(&roots).unwrap_err());
        assert!(error.contains("escapes config root"), "{error}");
        Ok(())
    }

    #[test]
    fn inline_and_split_specs() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().to_owned(),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let init = roots.config.join("init.lua");
        let dir = roots.config.join("lua/plugins");
        fs::create_dir_all(&dir)?;
        let first = r#"{ "alice/a-b.orbmux", branch = "next", pin = true,
            cmd = "Waiting", keys = { { "<prefix>W", "<cmd>Waiting<cr>", desc = "Wait" } },
            event = {"ThreadEnter"}, opts = { title = "Ready", limit = 3 } }"#;
        fs::write(
            &init,
            format!(r#"require("plug").setup({{ {first}, "alice/b", {{ dir = "local" }} }})"#),
        )?;
        let inline = resolve(&read(&roots)?);
        assert!(inline.diagnostics.is_empty(), "{:?}", inline.diagnostics);
        let a = &inline.nodes[0];
        assert_eq!(
            a.source,
            Source::Git("https://github.com/alice/a-b.orbmux.git".into())
        );
        assert_eq!(a.requested, "branch:next");
        assert_eq!(a.main, "a_b");
        assert!(a.pin);
        assert_eq!(a.cmd, ["Waiting"]);
        assert_eq!(a.event, ["ThreadEnter"]);
        assert_eq!(a.keys[0].desc.as_deref(), Some("Wait"));
        assert_eq!(a.opts, Some(serde_json::json!({"title":"Ready","limit":3})));
        assert_eq!(
            inline.nodes[2].source,
            Source::Local(roots.config.join("local"))
        );

        fs::write(dir.join("init.lua"), format!("return {{ {first} }}"))?;
        fs::write(dir.join("z.lua"), r#"return {{ dir = "local" }}"#)?;
        fs::write(
            dir.join("a.lua"),
            r#"return {{ url = "https://github.com/alice/b.git" }}"#,
        )?;
        for setup in [r#""plugins""#, r#"{{ import = "plugins" }}"#] {
            fs::write(&init, format!(r#"require("plug").setup({setup})"#))?;
            let mut split = resolve(&read(&roots)?);
            for node in &mut split.nodes {
                node.origin = init.clone();
            }
            assert_eq!(split.nodes, inline.nodes);
        }
        let snapshot = read(&roots)?;
        fs::write(dir.join("b.lua"), "return {}")?;
        assert_ne!(snapshot, read(&roots)?);
        fs::write(dir.join("b.lua"), r#"return {{import="plugins"}}"#)?;
        let err = format!("{:#}", read(&roots).unwrap_err());
        assert!(err.contains("cycle") && err.contains("b.lua"), "{err}");
        Ok(())
    }

    #[test]
    fn config_is_restricted_and_personal_scripts_need_no_init() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().join("config"),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let scripts = roots.config.join("plugin");
        fs::create_dir_all(&scripts)?;
        fs::write(scripts.join("z.lua"), "error('never execute on read')")?;
        fs::write(scripts.join("a.lua"), "")?;
        let graph = resolve(&read(&roots)?);
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(
            graph.nodes[0].source,
            Source::Personal(scripts.join("a.lua"))
        );
        let init = roots.config.join("init.lua");
        for bad in [
            r#"require("waiting")"#,
            r#"require("plug").setup("../x")"#,
            r#"assert(io or os or debug or package or orb or dofile or print or loadstring)"#,
            "while true do end",
            "return string.rep('xxxxxxxxxxxxxxxxxxxx', 1000000)",
            "\x1bLua",
        ] {
            fs::write(&init, bad)?;
            assert!(read(&roots).is_err(), "{bad}");
        }
        std::os::unix::fs::symlink(&roots.state, roots.config.join("lua"))?;
        fs::create_dir_all(roots.state.join("plugins"))?;
        fs::write(roots.state.join("plugins/escape.lua"), "return {}")?;
        fs::write(init, r#"require("plug").setup("plugins")"#)?;
        assert!(read(&roots).is_err());
        Ok(())
    }

    #[test]
    fn a_bad_personal_path_does_not_hide_unrelated_commands() -> Result<()> {
        let home = tempfile::tempdir()?;
        let roots = Roots {
            config: home.path().join("config"),
            data: home.path().join("data"),
            state: home.path().join("state"),
        };
        let dir = roots.config.join("plugin");
        fs::create_dir_all(&dir)?;
        fs::write(dir.join("ok.lua"), "")?;
        let outside = home.path().join("outside.lua");
        fs::write(&outside, "error('outside config')")?;
        std::os::unix::fs::symlink(outside, dir.join("escape.lua"))?;
        let graph = resolve(&read(&roots)?);
        assert!(graph.get("ok.lua").unwrap().error.is_none());
        assert!(graph.get("escape.lua").unwrap().error.is_some());
        Ok(())
    }
}

#[cfg(test)]
mod distribution_tests;

#[cfg(test)]
mod profile_tests;
