//! Lifecycle callbacks run between jobs, after registration closes. They
//! receive no foreground request slot, connected outbox, buffers or grants.
use super::{Plugin, api::Callback, lua, payload};
use anyhow::{Context, Result, ensure};
use mlua::{Function, LuaSerdeExt, SerializeOptions, Value};
use serde_json::Value as Json;

pub(super) struct Snapshot {
    data: Json,
    restricted: bool,
}

impl Plugin {
    fn hook(&self, name: &str) -> Option<&Callback> {
        let hook = self.registrations.lifecycle.as_ref()?.get(name)?;
        (self.lifecycle_enabled && !self.previews.retired() && !payload::private(self))
            .then_some(hook)
    }

    pub(super) fn has_unload(&self) -> bool {
        self.hook("on_unload").is_some()
    }

    fn run_hook<T: Default>(
        &self,
        name: &str,
        call: impl FnOnce(&Function) -> Result<T>,
    ) -> Result<T> {
        let Some(hook) = self.hook(name) else {
            return Ok(T::default());
        };
        let granted = self.previews.granted();
        lua::reset_budget(&self.lua)?;
        let result = call(&hook.function).and_then(|value| {
            lua::check_budget(&self.lua)?;
            Ok(value)
        });
        // The client can revoke access while Lua is still running. Neither
        // returned data nor the error may leave a retired instance.
        if self.previews.retired() {
            return Ok(T::default());
        }
        result
            .map_err(|error| {
                if granted || self.previews.granted() {
                    anyhow::anyhow!("details hidden for preview access")
                } else if super::debug::evaluated(&self.lua) {
                    anyhow::anyhow!("details hidden after live evaluation")
                } else {
                    error
                }
            })
            .with_context(|| format!("{} {name}", self.name))
    }

    pub(super) fn lifecycle_load(&self) -> Result<()> {
        self.run_hook("on_load", |hook| Ok(hook.call::<()>(())?))
    }

    pub(super) fn lifecycle_save(&self) -> Result<Option<Snapshot>> {
        if super::debug::evaluated(&self.lua) {
            return Ok(None);
        }
        self.run_hook("on_save", |hook| {
            let value = hook.call::<Value>(())?;
            if value.is_nil() {
                return Ok(None);
            }
            let data = payload::copy(value)?;
            ensure!(
                data.get("version")
                    .and_then(Json::as_i64)
                    .is_some_and(|v| v > 0),
                "expected a plain table with a positive integer version or nil"
            );
            Ok(Some(Snapshot {
                data,
                restricted: super::diagnostics::restricted(&self.lua),
            }))
        })
    }

    pub(super) fn lifecycle_restore(&self, snapshot: Snapshot) -> Result<()> {
        self.run_hook("on_restore", |hook| {
            // A restored list must itself remain plain on the next save.
            if snapshot.restricted {
                super::diagnostics::mark_input(&self.lua);
            }
            let data = self.lua.to_value_with(
                &snapshot.data,
                SerializeOptions::new().set_array_metatable(false),
            )?;
            Ok(hook.call::<()>(data)?)
        })
    }

    pub(super) fn lifecycle_unload(&self) -> Result<()> {
        self.run_hook("on_unload", |hook| Ok(hook.call::<()>(())?))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Node, Plugin, Source, Summary, drafts, source::SourceRoot};
    use anyhow::{Context, Result};
    use std::fs;

    fn load(script: &str, private: bool) -> Result<Plugin> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("plugin"))?;
        fs::write(root.join("plugin/board.lua"), script)?;
        let node = Node::new(
            "board".into(),
            Source::Local(root.to_owned()),
            root.join("init.lua"),
        );
        let sources = vec![SourceRoot::local(root.to_owned())];
        if private {
            Plugin::load_with(&node, sources, 1, drafts::private_vm)
        } else {
            Plugin::load(&node, sources, 1)
        }
    }

    #[test]
    fn only_a_public_instance_runs_load_once_after_registration() -> Result<()> {
        let script = r#"
            calls = 0
            orb.lifecycle({on_load = function()
                assert(ready)
                calls = calls + 1
            end})
            ready = true
        "#;
        assert_eq!(load(script, false)?.lua.globals().get::<i64>("calls")?, 1);
        assert_eq!(load(script, true)?.lua.globals().get::<i64>("calls")?, 0);
        Ok(())
    }

    #[test]
    fn one_declaration_charges_the_shared_limit_for_each_callback() -> Result<()> {
        for (script, reason) in [
            ("orb.lifecycle({other=f})", "unknown field"),
            ("orb.lifecycle({on_save=false})", "function"),
            ("orb.lifecycle({on_load=f}, true)", "lifecycle"),
            (
                "orb.lifecycle({on_load=f}) orb.lifecycle({on_save=f})",
                "duplicate",
            ),
            (
                "orb.lifecycle({on_load=function() orb.lifecycle({on_save=f}) end})",
                "registrations are closed",
            ),
            (
                "for i=1,255 do orb.view.define('v'..i,f) end orb.lifecycle({on_load=f,on_save=f})",
                "too many plugin registrations",
            ),
            (
                "orb.lifecycle({on_load=f,on_save=f}) for i=1,255 do orb.view.define('v'..i,f) end",
                "too many plugin registrations",
            ),
        ] {
            let err = load(&format!("local function f() end\n{script}"), false)
                .err()
                .context(script)?;
            assert!(format!("{err:#}").contains(reason), "{script}: {err:#}");
        }
        Ok(())
    }

    #[test]
    fn snapshots_are_plain_independent_and_can_be_saved_again() -> Result<()> {
        let script = r#"
            state = {version=1, columns={false,true}, label="日"}
            orb.lifecycle({
                on_save=function() return state end,
                on_restore=function(old) state=old end,
            })
        "#;
        let first = load(script, false)?;
        let snapshot = first.lifecycle_save()?.unwrap();
        first.lua.load("state.columns[1]=true").exec()?;
        let second = load(script, false)?;
        second.lua.load("state=nil").exec()?;
        second.lifecycle_restore(snapshot)?;
        second
            .lua
            .load("assert(state.version==1 and state.columns[1]==false and state.label=='日')")
            .exec()?;
        assert!(second.lifecycle_save()?.is_some());
        second.lua.load("state=nil").exec()?;
        assert!(second.lifecycle_save()?.is_none());
        assert!(load("", false)?.lifecycle_save()?.is_none());
        Ok(())
    }

    #[test]
    fn save_rejects_non_versioned_non_plain_or_unbounded_state() -> Result<()> {
        let plugin = load(
            r#"
            orb.command("Open", function() buffer = orb.buf.get_or_create("cards") end)
            orb.lifecycle({on_save=function() return state end})
        "#,
            false,
        )?;
        plugin.invoke(&plugin.registrations.commands["Open"].0)?;
        for data in [
            "state=false",
            "state={}",
            "state={version=0}",
            "state={version=-1}",
            "state={version=0.5}",
            "state={version='1'}",
            "state={version=1, action=orb.emit}",
            "state={version=1, handle=buffer}",
            "state={version=1} state.self=state",
            "state={version=1, text=string.rep('x', 16384)}",
            "state={version=1} for i=1,256 do state['k'..i]=true end",
        ] {
            plugin.lua.load(data).exec()?;
            let err = plugin.lifecycle_save().err().context(data)?;
            assert!(format!("{err:#}").contains("on_save"), "{data}: {err:#}");
        }
        Ok(())
    }

    #[test]
    fn hooks_cannot_use_foreground_or_connected_effects() -> Result<()> {
        for action in [
            "orb.emit('board:Clicked', {})",
            "orb.call('left','Refresh',{})",
            "orb.thread.compose()",
            "orb.dashboard.request('session.create')",
            "orb.draft.current():submit()",
            "orb.view.show('main')",
            "orb.buf.get_or_create('cards')",
        ] {
            let script = format!("orb.lifecycle({{on_load=function() {action} end}})");
            let err = load(&script, false).err().context(action)?;
            assert!(format!("{err:#}").contains("on_load"), "{action}: {err:#}");
        }
        Ok(())
    }

    #[test]
    fn save_timeout_does_not_consume_the_next_callbacks_budget() -> Result<()> {
        let plugin = load(
            r#"
            local ready = false
            orb.command("Retry", function() ready=true end)
            orb.lifecycle({on_save=function()
                while not ready do end
                return {version=1}
            end})
        "#,
            false,
        )?;
        let err = plugin.lifecycle_save().err().context("missing timeout")?;
        assert!(format!("{err:#}").contains("exceeded 100 ms"), "{err:#}");
        plugin.invoke(&plugin.registrations.commands["Retry"].0)?;
        assert!(plugin.lifecycle_save()?.is_some());
        Ok(())
    }

    #[test]
    fn private_and_retired_instances_never_run_transfer_or_teardown_hooks() -> Result<()> {
        let script = r#"
            local function fail() error("private-marker") end
            orb.lifecycle({on_save=fail, on_restore=fail, on_unload=fail})
        "#;
        let source = load(
            "orb.lifecycle({on_save=function() return {version=1} end})",
            false,
        )?;
        assert!(source.previews.grant());
        let isolated = load(script, true)?;
        let retired = load(script, false)?;
        assert!(retired.previews.grant() && retired.previews.revoke());
        let observed = load(script, false)?;
        assert!(observed.previews.grant());
        assert!(observed.has_unload());
        let before = observed
            .lifecycle_save()
            .err()
            .context("missing save error")?;
        assert!(!format!("{before:#}").contains("private-marker"));
        observed.pane_threads(&[Summary {
            online: true,
            last_user_message: Some("private-marker".into()),
            ..Default::default()
        }])?;
        for plugin in [isolated, retired, observed] {
            assert!(!plugin.has_unload());
            assert!(plugin.lifecycle_save()?.is_none());
            plugin.lifecycle_restore(source.lifecycle_save()?.unwrap())?;
            plugin.lifecycle_unload()?;
        }
        Ok(())
    }
}
