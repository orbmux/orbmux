//! Configuration modules share the restricted declaration VM and file budget.
//! Runtime scripts have their own VMs and never run during discovery or review.
use super::{PROFILE_SCRIPTS, Reader, interfaces, lua, lua_error, present, valid_component};
use anyhow::{Context, Result};
use mlua::{Function, Table, Value};
use std::cell::RefCell;
use std::path::Path;

impl Reader<'_> {
    pub(super) fn evaluate(&mut self, init: Option<&Path>, plug: Table) -> Result<()> {
        let lua = self.lua.clone();
        let cache = lua.create_table()?;
        cache.raw_set("plug", plug)?;
        let loading = RefCell::new(Vec::new());
        let sources = self.sources;
        lua.scope(|scope| {
            let require = scope.create_function(|lua, name: String| {
                let cached: Value = cache.raw_get(name.as_str())?;
                if !cached.is_nil() {
                    return Ok(cached);
                }
                if !name.starts_with("config.")
                    || name.len() > 255
                    || !name.split('.').all(valid_component)
                    || PROFILE_SCRIPTS.iter().any(|(script, _)| *script == name)
                {
                    return Err(mlua::Error::runtime("expected plug or a config module"));
                }
                if loading.borrow().len() >= 32 || loading.borrow().contains(&name) {
                    return Err(mlua::Error::runtime("recursive configuration module"));
                }
                let path = sources
                    .borrow()
                    .root
                    .join("lua")
                    .join(name.replace('.', "/"))
                    .with_extension("lua");
                let previous = lua
                    .app_data_ref::<interfaces::Origins>()
                    .unwrap()
                    .current
                    .clone();
                interfaces::enter(lua, &path);
                let chunk = {
                    let mut inputs = sources.borrow_mut();
                    let bytes = inputs.source(&path).map_err(mlua::Error::external)?;
                    lua::load(lua, bytes, &path).into_function()?
                };
                loading.borrow_mut().push(name.clone());
                let value = chunk.call::<Value>(name.as_str())?;
                loading.borrow_mut().pop();
                interfaces::enter(lua, &previous);
                let value = if value.is_nil() {
                    Value::Boolean(true)
                } else {
                    value
                };
                cache.raw_set(name, value.clone())?;
                Ok(value)
            })?;
            lua.globals().set("require", require.clone())?;
            Ok(self.startup(init, require))
        })?
    }

    fn startup(&mut self, init: Option<&Path>, require: Function) -> Result<()> {
        let root = &self.input.root;
        // Automatic config entry points belong to personal profiles. A Git
        // distribution must opt into helpers from its own verified snapshot.
        let personal = self.snapshot.is_none();
        if personal && present(&root.join("lua/config/options.lua"))? {
            require
                .call::<()>("config.options")
                .map_err(|e| self.error(e))?;
        }
        if let Some(init) = init {
            self.evaluate_file(init)?;
        } else if personal && present(&root.join("lua/config/lazy.lua"))? {
            require
                .call::<()>("config.lazy")
                .map_err(|e| self.error(e))?;
        }

        let specs = self.lua.named_registry_value::<Value>("specs")?;
        if specs.is_nil()
            && init.is_none()
            && (!personal || root.join("lua/plugins").try_exists()?)
        {
            // Reserve the one setup call before evaluating any declaration.
            self.lua.set_named_registry_value("specs", "plugins")?;
            return self.import("plugins");
        }
        let origin = self
            .lua
            .app_data_mut::<interfaces::Origins>()
            .unwrap()
            .files
            .remove("setup");
        let result = match specs {
            Value::Nil => return Ok(()),
            Value::String(module) => self.import(&module.to_str()?),
            specs => self.specs(specs, origin.as_deref().context("missing setup origin")?),
        };
        match origin {
            Some(path) if Some(path.as_path()) != init => {
                result.with_context(|| path.display().to_string())
            }
            _ => result,
        }
    }

    pub(super) fn evaluate_file(&self, path: &Path) -> Result<Value> {
        interfaces::enter(&self.lua, path);
        let chunk = {
            let mut sources = self.sources.borrow_mut();
            lua::load(&self.lua, sources.source(path)?, path).into_function()
        };
        chunk.and_then(|f| f.call(())).map_err(|e| self.error(e))
    }

    fn error(&self, error: mlua::Error) -> anyhow::Error {
        // On failure the innermost module is still current. Never print
        // arbitrary exception text, even when require wraps a callback error.
        let origins = self.lua.app_data_ref::<interfaces::Origins>().unwrap();
        let file = &origins.current;
        lua_error(file.strip_prefix(&self.input.root).unwrap_or(file), &error)
    }
}
