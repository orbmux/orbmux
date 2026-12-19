//! Lua can read only the owner's sources and those of declared dependencies.
use super::{Node, Roots, Source, lua, store};
use anyhow::{Context, Result, ensure};
use mlua::{Function, Lua, Value};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    rc::Rc,
};

/// Keep exactly the bytes that were hashed when the generation was approved.
/// A later require(), even inside a callback, must not reopen managed files.
#[derive(Clone)]
pub(super) struct SourceRoot {
    pub path: PathBuf,
    verified: Option<Rc<BTreeMap<PathBuf, Vec<u8>>>>,
}

impl SourceRoot {
    pub fn local(path: PathBuf) -> Self {
        Self {
            path,
            verified: None,
        }
    }

    pub fn snapshot(roots: &Roots, entry: &store::Entry) -> Result<Self> {
        let (path, sources) = store::verified_sources(roots, entry)?;
        Ok(Self {
            path,
            verified: Some(Rc::new(sources)),
        })
    }

    fn read(&self, path: &Path) -> Result<Option<Cow<'_, [u8]>>> {
        if let Some(sources) = &self.verified {
            return Ok(sources
                .get(path.strip_prefix(&self.path)?)
                .map(|s| Cow::Borrowed(s.as_slice())));
        }
        let Some(path) = confined(&self.path, path)? else {
            return Ok(None);
        };
        let bytes = store::read_bounded(&path, 16 * 1024 * 1024)
            .with_context(|| format!("invalid Lua file {}", path.display()))?;
        Ok(Some(Cow::Owned(bytes)))
    }

    pub fn scripts(&self, lua: &Lua, node: &Node, syntax_only: bool) -> Result<()> {
        let mut paths = vec![];
        if let Some(sources) = &self.verified {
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
                .read(&path)?
                .with_context(|| format!("missing {}", path.display()))?;
            // Lua 5.1 shortens long chunk names in tracebacks. Keep the path
            // relative even when the config directory is a symlink.
            let name = if syntax_only {
                path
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
            if let Some(bytes) = root.read(&path)? {
                ensure!(found.is_none(), "ambiguous module {name}");
                found = Some((candidate, bytes));
            }
        }
    }
    let (path, bytes) = found.with_context(|| format!("module {name} not found"))?;
    Ok(lua::load(lua, &bytes, &path).into_function()?)
}

pub(super) fn require(lua: &Lua, roots: Vec<SourceRoot>) -> Result<Function> {
    let cache = lua.create_table()?;
    let loading = lua.create_table()?;
    Ok(lua.create_function(move |lua, name: String| {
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
