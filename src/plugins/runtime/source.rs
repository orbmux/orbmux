//! Only source files from the plugin or its declared libraries can be loaded.
use super::{Node, Source, lua};
use anyhow::{Context, Result, ensure};
use mlua::{Function, Lua, Value};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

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

fn compile(lua: &Lua, path: &Path) -> Result<Function> {
    let info = path.metadata()?;
    ensure!(
        info.is_file() && info.len() <= 16 * 1024 * 1024,
        "invalid Lua file {}",
        path.display()
    );
    let bytes = fs::read(path)?;
    Ok(lua::load(lua, &bytes, path).into_function()?)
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

pub(super) fn scripts(lua: &Lua, node: &Node, root: &Path, syntax_only: bool) -> Result<()> {
    let mut paths = vec![];
    if let Source::Personal(path) = &node.source {
        paths.push(path.clone());
    } else {
        files(root, &root.join("plugin"), false, &mut paths)?;
        if syntax_only {
            files(root, &root.join("lua"), true, &mut paths)?;
        }
    }
    paths.sort();
    for path in paths {
        let path = confined(root, &path)?.with_context(|| format!("missing {}", path.display()))?;
        let script = compile(lua, &path)?;
        if !syntax_only {
            script.call::<()>(())?;
            lua::check_budget(lua)?;
        }
    }
    Ok(())
}

fn find(roots: &[PathBuf], name: &str) -> Result<PathBuf> {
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
            if let Some(path) = confined(root, &root.join(candidate))? {
                ensure!(found.is_none(), "ambiguous module {name}");
                found = Some(path);
            }
        }
    }
    found.with_context(|| format!("module {name} not found"))
}

pub(super) fn require(lua: &Lua, roots: Vec<PathBuf>) -> Result<Function> {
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
        let path = find(&roots, &name).map_err(mlua::Error::external)?;
        let chunk = compile(lua, &path).map_err(mlua::Error::external)?;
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
