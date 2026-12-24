//! Only bounded copies cross VMs. Lua can keep arbitrary state, so a private
//! read restricts all later sends by that VM, even from a different panel.
use super::{Plugin, Summary};
use anyhow::{Context, Result, bail, ensure};
use mlua::Value;
use serde_json::Value as Json;
use std::collections::HashSet;

struct Budget {
    bytes: usize,
    nodes: usize,
}

impl Budget {
    fn text(&mut self, s: mlua::String) -> Result<String> {
        self.bytes = self
            .bytes
            .checked_sub(s.as_bytes().len())
            .context("message too large")?;
        Ok(s.to_str()?.to_owned())
    }

    fn value(&mut self, value: Value, depth: usize) -> Result<Json> {
        ensure!(depth <= 8, "message too deeply nested or recursive");
        self.nodes = self
            .nodes
            .checked_sub(1)
            .context("too many message values")?;
        Ok(match value {
            Value::Nil => Json::Null,
            Value::Boolean(b) => b.into(),
            Value::Integer(i) => i.into(),
            Value::Number(n) if n.is_finite() => n.into(),
            Value::String(s) => self.text(s)?.into(),
            Value::Table(t) if t.metatable().is_none() => {
                let len = t.raw_len();
                if len == 0 {
                    let mut object = serde_json::Map::new();
                    for pair in t.pairs::<Value, Value>() {
                        let (Value::String(key), value) = pair? else {
                            bail!("message object keys must be strings")
                        };
                        object.insert(self.text(key)?, self.value(value, depth + 1)?);
                    }
                    Json::Object(object)
                } else {
                    // Lua's length operator does not detect holes or mixed
                    // keys. Bound allocation before examining the entries.
                    ensure!(len <= self.nodes, "too many message values");
                    let mut values = vec![Json::Null; len];
                    for pair in t.pairs::<Value, Value>() {
                        let (Value::Integer(i), value) = pair? else {
                            bail!("expected a dense message array")
                        };
                        ensure!(
                            (1..=len as i64).contains(&i),
                            "expected a dense message array"
                        );
                        values[i as usize - 1] = self.value(value, depth + 1)?;
                    }
                    ensure!(
                        !values.iter().any(Json::is_null),
                        "expected a dense message array"
                    );
                    Json::Array(values)
                }
            }
            _ => bail!("expected plain message data"),
        })
    }
}

pub(super) fn copy(value: Value) -> Result<Json> {
    Budget {
        bytes: 16 * 1024,
        nodes: 256,
    }
    .value(value, 0)
}

// Keep identities only, never the excerpts. One extra identity marks a
// permanently saturated scope, so a new read can never evict a restriction.
const MAX_SOURCES: usize = 256;
#[derive(Default)]
struct Scope(HashSet<[String; 4]>);

fn identity(row: &Summary) -> [&str; 4] {
    [
        &row.execution_host,
        &row.thread_id,
        &row.session_host,
        &row.session_id,
    ]
}

pub(super) fn observe(plugin: &Plugin, row: &Summary) {
    if row.last_user_message.is_none() && row.last_agent_message.is_none() {
        return;
    }
    if !private(plugin) {
        super::debug::invalidate(&plugin.lua);
        plugin.lua.set_app_data(Scope::default());
    }
    let mut scope = plugin.lua.app_data_mut::<Scope>().unwrap();
    if scope.0.len() <= MAX_SOURCES {
        scope.0.insert(identity(row).map(str::to_owned));
    }
}

pub(super) fn private(plugin: &Plugin) -> bool {
    private_lua(&plugin.lua)
}

pub(super) fn private_lua(lua: &mlua::Lua) -> bool {
    lua.app_data_ref::<Scope>().is_some()
}

pub(super) fn check(sender: &Plugin, recipient: &Plugin, visible: &[Summary]) -> Result<()> {
    ensure!(
        !sender.previews.retired() && !recipient.previews.retired(),
        "plugin unloaded"
    );
    let Some(scope) = sender.lua.app_data_ref::<Scope>() else {
        // A connected plugin can copy a retained query, editable line or
        // a value written by the operator's console.
        if !std::ptr::eq(sender, recipient) && super::diagnostics::restricted(&sender.lua) {
            super::diagnostics::mark_input(&recipient.lua);
        }
        return Ok(());
    };
    ensure!(
        sender.previews.granted() && recipient.previews.granted(),
        "private message requires preview access"
    );
    ensure!(
        scope.0.len() <= MAX_SOURCES,
        "private message scope exceeded"
    );
    let mut required: HashSet<_> = scope
        .0
        .iter()
        .map(|id| id.each_ref().map(String::as_str))
        .collect();
    for row in visible.iter().filter(|row| row.online) {
        required.remove(&identity(row));
    }
    ensure!(
        required.is_empty(),
        "private message outside recipient scope"
    );
    if !std::ptr::eq(sender, recipient) {
        super::debug::invalidate(&recipient.lua);
        if let Some(mut target) = recipient.lua.app_data_mut::<Scope>() {
            ensure!(
                target.0.union(&scope.0).count() <= MAX_SOURCES,
                "private message scope exceeded"
            );
            target.0.extend(scope.0.iter().cloned());
        } else {
            recipient.lua.set_app_data(Scope(scope.0.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{Node, Source, source::SourceRoot};
    use super::*;
    use serde_json::json;

    #[test]
    fn copying_plain_values_does_not_retain_a_lua_table_reference() -> Result<()> {
        let lua = mlua::Lua::new();
        let data = lua
            .load(r#"return { flags={true,false}, text="日", n=-1.25 }"#)
            .eval::<Value>()?;
        let copied = copy(data.clone())?;
        data.as_table().unwrap().set("n", 4)?;
        assert_eq!(copied, json!({"flags":[true,false],"text":"日","n":-1.25}));
        assert_eq!(copy(Value::Nil)?, Json::Null);
        Ok(())
    }

    #[test]
    fn refuses_ambiguous_or_unbounded_values_without_echoing_them() -> Result<()> {
        let lua = mlua::Lua::new();
        for script in [
            "return {1, extra='do-not-log'}",
            "return {[2]='do-not-log'}",
            "return {1,nil,3}",
            "return {[false]=1}",
            "return setmetatable({}, {})",
            "local t = {}; t.self=t; return t",
            "return {fn=print}",
            "return 0/0",
            "return math.huge",
            "return string.char(255)",
            "local t = {}; for i=1,16 do t={t} end; return t",
            "local t = {}; for i=1,512 do t[i]=true end; return t",
            "local s=string.rep('x',10000); return {s,s}",
            "return {[string.rep('x',20000)]='do-not-log'}",
        ] {
            let value = lua.load(script).eval::<Value>()?;
            let Err(error) = copy(value) else {
                panic!("accepted {script}")
            };
            assert!(!format!("{error:#}").contains("do-not-log"));
        }
        Ok(())
    }

    fn plugin() -> Result<Plugin> {
        let root = tempfile::tempdir()?;
        let dir = root.path().to_owned();
        let node = Node::new("view".into(), Source::Local(dir.clone()), dir.clone());
        Plugin::load(&node, vec![SourceRoot::local(dir)], 1)
    }

    fn excerpt() -> Summary {
        Summary {
            execution_host: "remote".into(),
            thread_id: "one".into(),
            session_host: "local".into(),
            session_id: "project".into(),
            online: true,
            last_user_message: Some("do-not-log".into()),
            ..Default::default()
        }
    }

    #[test]
    fn only_projected_excerpts_restrict_later_callbacks_for_the_vm_lifetime() -> Result<()> {
        let sender = plugin()?;
        let recipient = plugin()?;
        let row = excerpt();
        sender.pane_threads(std::slice::from_ref(&row))?;
        sender.previews.grant();
        sender.pane_threads(&[
            Summary {
                online: false,
                ..row.clone()
            },
            Summary {
                last_user_message: None,
                ..row.clone()
            },
        ])?;
        assert!(!private(&sender));
        check(&sender, &recipient, &[])?;
        let rows = sender.pane_threads(std::slice::from_ref(&row))?;
        sender
            .lua
            .load("remembered = (...)[1].last_user_message")
            .call::<()>(rows)?;
        sender.pane_threads(&[])?;
        assert_eq!(
            sender.lua.load("return remembered").eval::<String>()?,
            "do-not-log"
        );
        assert!(private(&sender));
        let error = check(&sender, &recipient, &[row]).unwrap_err();
        assert!(!format!("{error:#}").contains("do-not-log"));
        assert!(!private(&recipient));
        Ok(())
    }

    #[test]
    fn forwarding_preserves_all_original_online_thread_and_session_scopes() -> Result<()> {
        let sender = plugin()?;
        let relay = plugin()?;
        let receiver = plugin()?;
        for p in [&sender, &relay, &receiver] {
            p.previews.grant();
        }
        let one = excerpt();
        let two = Summary {
            thread_id: "two".into(),
            last_user_message: None,
            last_agent_message: Some("private".into()),
            ..one.clone()
        };
        sender.pane_threads(std::slice::from_ref(&one))?;
        relay.pane_threads(std::slice::from_ref(&two))?;
        for wrong in [
            Summary {
                execution_host: "local".into(),
                ..one.clone()
            },
            Summary {
                session_host: "remote".into(),
                ..one.clone()
            },
            Summary {
                session_id: "other".into(),
                ..one.clone()
            },
            Summary {
                online: false,
                ..one.clone()
            },
            two.clone(),
        ] {
            assert!(check(&sender, &relay, &[wrong]).is_err());
        }
        check(&sender, &relay, std::slice::from_ref(&one))?;
        assert!(check(&relay, &receiver, std::slice::from_ref(&two)).is_err());
        assert!(check(&relay, &receiver, std::slice::from_ref(&one)).is_err());
        let visible = [one, two];
        check(&relay, &receiver, &visible)?;
        assert!(private(&receiver));
        receiver.previews.revoke();
        assert!(check(&relay, &receiver, &visible).is_err());
        assert!(check(&receiver, &relay, &visible).is_err());
        Ok(())
    }

    #[test]
    fn exhausting_the_scope_budget_never_forgets_a_restriction() -> Result<()> {
        let sender = plugin()?;
        let receiver = plugin()?;
        sender.previews.grant();
        receiver.previews.grant();
        let rows = (0..257)
            .map(|id| Summary {
                thread_id: id.to_string(),
                ..excerpt()
            })
            .collect::<Vec<_>>();
        sender.pane_threads(&rows)?;
        assert!(check(&sender, &receiver, &rows).is_err());
        assert!(private(&sender));
        Ok(())
    }

    #[test]
    fn diagnostic_labels_cannot_republish_saved_message_text() -> Result<()> {
        use super::super::{CallbackErrors, api::Callback};
        let sender = plugin()?;
        sender.previews.grant();
        let rows = sender.pane_threads(&[excerpt()])?;
        let callback = sender
            .lua
            .load("return function(row) error(row.last_user_message) end")
            .eval::<Callback>()?;
        let error = callback
            .function
            .call::<()>(rows.get::<mlua::Table>(1)?)
            .unwrap_err();
        sender.previews.revoke();
        let errors = CallbackErrors::default();
        let notice = errors.capture(&sender, "do-not-log", &callback, error.into(), None);
        assert!(!format!("{notice:#}").contains("do-not-log"));
        assert!(!errors.report().join(" ").contains("do-not-log"));
        Ok(())
    }
}
