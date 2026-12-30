//! An operator handle is a revocable identity. Lua values stay on the worker.
use super::{Access, Plugin, Source, Worker, diagnostics, exposed};
use crate::plugins::console::{MAX_SOURCE, Output};
use anyhow::{Context, Result, ensure};
use mlua::Lua;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};

#[cfg(test)]
mod tests;

pub enum Request {
    Attach(String, mpsc::Sender<Result<Target>>),
    Eval(Target, String, mpsc::Sender<Result<Output>>),
}

#[derive(Clone, Debug)]
pub struct Target {
    pub name: String,
    pub instance: usize,
    generation: u64,
    access: Access,
    granted: bool,
    live: Arc<AtomicBool>,
}

const STALE: &str = "Live instance unavailable · reload and attach again";

impl Target {
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.live, &other.live)
    }

    pub fn valid(&self) -> bool {
        self.live.load(Ordering::SeqCst) && self.access.unchanged(self.granted)
    }

    fn expire(&self) {
        self.live.store(false, Ordering::SeqCst);
    }
}

// Debug code can mutate a table or closure even when evaluation subsequently
// fails. Never transfer its values via a lifecycle snapshot or a later log.
struct Evaluated;

pub(super) fn evaluated(lua: &Lua) -> bool {
    lua.app_data_ref::<Evaluated>().is_some()
}

pub(super) fn invalidate(lua: &Lua) {
    if let Some(target) = lua.app_data_ref::<Target>() {
        target.expire();
    }
}

impl Worker {
    pub(super) fn console(&self, request: Request) {
        match request {
            Request::Attach(name, reply) => {
                let _ = reply.send(self.attach_console(&name));
            }
            Request::Eval(target, source, reply) => {
                let _ = reply.send(self.eval_console(&target, &source));
            }
        }
    }

    fn attach_console(&self, name: &str) -> Result<Target> {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        // Match before filtering on permissions or exports. Never let a change
        // in either redirect an ambiguous short name to another instance.
        let mut matches =
            self.info.graph.nodes.iter().filter(|node| {
                node.name == name || node.name.strip_suffix(".orbmux") == Some(name)
            });
        let owner = &matches
            .next()
            .context("unknown plugin · check :Plug health")?
            .name;
        ensure!(
            matches.next().is_none(),
            "ambiguous plugin name · use the full name"
        );
        let plugin = self.console_plugin(owner)?;
        if let Some(target) = plugin.lua.app_data_ref::<Target>() {
            ensure!(
                target.valid() && target.generation == self.info.generation,
                "{STALE}"
            );
            return Ok(target.clone());
        }
        let target = Target {
            name: owner.clone(),
            instance: NEXT.fetch_add(1, Ordering::Relaxed),
            generation: self.info.generation,
            access: plugin.previews.clone(),
            granted: plugin.previews.granted(),
            live: Arc::new(AtomicBool::new(true)),
        };
        plugin.lua.set_app_data(target.clone());
        ensure!(target.valid(), "{STALE}");
        Ok(target)
    }

    fn console_plugin(&self, owner: &str) -> Result<&Plugin> {
        let entry = self
            .instances
            .entries
            .get(owner)
            .context("plugin unavailable · check :Plug health")?;
        ensure!(
            !self.clean
                && matches!(entry.node.source, Source::Local(_))
                && (!self.instances.playground_only() || entry.node.top_level),
            "live debugging requires an approved local plugin or the playground entry"
        );
        ensure!(
            self.info.watching.contains(owner),
            "live debugging requires :Plug dev {owner}"
        );
        let plugin = entry.plugin.as_ref().context("plugin has not loaded")?;
        ensure!(
            exposed::available(&plugin.lua),
            "no debug exports · register orb.dev.expose"
        );
        // Check the currently approved checkout and dependencies, including
        // retargeted paths. A stale registry alone cannot authorize code.
        if plugin.previews.retired()
            || diagnostics::private_input(&plugin.lua)
            || self
                .instances
                .reviewed_roots(
                    &self.roots,
                    &self.info,
                    &self.leases,
                    [owner.to_owned()].into(),
                )
                .is_err()
        {
            invalidate(&plugin.lua);
            anyhow::bail!("{STALE}");
        }
        Ok(plugin)
    }

    fn resolve_console(&self, target: &Target) -> Result<&Lua> {
        ensure!(
            target.valid() && target.generation == self.info.generation,
            "{STALE}"
        );
        let plugin = self.console_plugin(&target.name)?;
        ensure!(
            plugin
                .lua
                .app_data_ref::<Target>()
                .is_some_and(|id| id.same(target)),
            "{STALE}"
        );
        ensure!(target.valid(), "{STALE}");
        Ok(&plugin.lua)
    }

    fn eval_console(&self, target: &Target, source: &str) -> Result<Output> {
        ensure!(source.len() <= MAX_SOURCE, "source limit exceeded (16 KiB)");
        let lua = self.resolve_console(target)?;
        lua.set_app_data(Evaluated);
        let output = exposed::evaluate(lua, source);
        // An external approval or shared access handle can change while a
        // callback is running. Discard its result and any error on failure.
        self.resolve_console(target)?;
        Ok(output)
    }

    pub(super) fn retire_console(&mut self, owner: &str) -> bool {
        let Some(plugin) = self
            .instances
            .entries
            .get(owner)
            .and_then(|e| e.plugin.as_ref())
        else {
            return false;
        };
        if plugin.lua.app_data_ref::<Target>().is_none() {
            return false;
        }
        plugin.previews.retire();
        self.remove_retired(false);
        self.retire_changed(&[owner.to_owned()].into());
        true
    }
}
