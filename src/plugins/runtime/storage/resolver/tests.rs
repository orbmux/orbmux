use super::{Decision::*, *};
use crate::plugins::runtime::buffers::ViewId;
use serde_json::json;
use uuid::Uuid;

fn pane() -> anyhow::Result<Lua> {
    let lua = crate::plugins::lua::restricted()?;
    lua.set_app_data(ViewId(Uuid::new_v4()));
    for (name, workspace) in [("db", true), ("daemon", false)] {
        let handle = lua.create_table()?;
        install(&lua, &handle, workspace)?;
        lua.globals().set(name, handle)?;
    }
    Ok(lua)
}

fn run(lua: &Lua, workspace: bool, key: &str) -> Decision {
    decide(
        lua,
        workspace,
        key,
        Some(&Record {
            value: Some(json!({"left":0,"right":[1,2]})),
            revision: 1,
        }),
        Some(&json!({"left":3,"right":[1,2]})),
        Some(&Record {
            value: Some(json!({"left":0,"right":[1,4]})),
            revision: 5,
        }),
        2,
    )
}

#[test]
fn explicit_keys_override_namespace_and_stay_inside_one_vm() -> anyhow::Result<()> {
    let lua = pane()?;
    assert_eq!(run(&lua, true, "one"), Manual);
    lua.load(
        r#"
        assert(db.conflict_policy("local", "one"))
        assert(db.conflict_policy("remote", "two"))
        assert(db.conflict_policy("manual", "three"))
        assert(db.on_conflict(function(c) return c.key end))
        assert(not db.conflict_policy("manual", ""))
        assert(not db.conflict_policy("other"))
        assert(not db.conflict_policy("manual", 123))
        assert(daemon.conflict_policy("custom"))
    "#,
    )
    .exec()?;
    assert_eq!(
        run(&lua, true, "one"),
        Replace(Some(json!({"left":3,"right":[1,2]})))
    );
    assert_eq!(run(&lua, true, "two"), Remote);
    assert_eq!(run(&lua, true, "three"), Manual);
    assert_eq!(run(&lua, true, "four"), Replace(Some(json!("four"))));
    assert!(!automatic(&lua, true, "three"));
    assert!(automatic(&lua, true, "four"));
    assert_eq!(run(&lua, false, "one"), Manual);
    assert_eq!(run(&pane()?, true, "two"), Manual);
    lua.load(
        r#"
        assert(db.conflict_policy("manual"))
        assert(db.conflict_policy("custom", "five"))
    "#,
    )
    .exec()?;
    assert_eq!(run(&lua, true, "four"), Manual);
    assert_eq!(run(&lua, true, "five"), Replace(Some(json!("five"))));
    lua.remove_app_data::<ViewId>();
    lua.load(r#"assert(not db.conflict_policy("local"))"#)
        .exec()?;
    assert_eq!(run(&lua, true, "four"), Manual);
    Ok(())
}

#[test]
fn declarations_are_bounded_and_invalid_callbacks_do_not_reuse_prior_code() -> anyhow::Result<()> {
    let lua = pane()?;
    lua.remove_app_data::<ViewId>();
    lua.set_app_data(Registrations::default());
    lua.load(
        r#"
        assert(db.on_conflict(function(c) return c.local_value end))
        for i = 1, 256 do assert(db.conflict_policy("manual", tostring(i))) end
        assert(not db.conflict_policy("local", "overflow"))
        assert(db.conflict_policy("remote", "1"))
        assert(daemon.conflict_policy("local", "overflow"))
    "#,
    )
    .exec()?;
    assert_eq!(run(&lua, true, "1"), Remote);
    assert_eq!(run(&lua, true, "2"), Manual);
    assert_eq!(
        run(&lua, true, "card"),
        Replace(Some(json!({"left":3,"right":[1,2]})))
    );
    assert!(automatic(&lua, false, "overflow"));
    lua.load("local n = 1 assert(not db.on_conflict(function() return n end))")
        .exec()?;
    assert!(!automatic(&lua, true, "card"));
    assert_eq!(run(&lua, true, "card"), Manual);
    assert_eq!(run(&lua, true, "1"), Remote);
    Ok(())
}

#[test]
fn merges_readonly_structured_values_without_leaking_proxies() -> anyhow::Result<()> {
    let lua = pane()?;
    lua.load(r#"
        assert(db.on_conflict(function(c)
            assert(c.key == "card" and c.pending == 2 and c.base_revision == 1 and c.remote_revision == 5)
            assert(not c.base_deleted and not c.local_deleted and not c.remote_deleted)
            assert(type(c.base) == "table" and #c.remote_value.right == 2)
            local fields, sum = 0, 0
            for _ in pairs(c.base) do fields = fields + 1 end
            for _, v in ipairs(c.remote_value.right) do sum = sum + v end
            assert(fields == 2 and sum == 5)
            return {left=c.local_value.left, right=c.remote_value.right}
        end))
    "#).exec()?;
    assert_eq!(
        run(&lua, true, "card"),
        Replace(Some(json!({"left":3,"right":[1,4]})))
    );
    Ok(())
}

#[test]
fn absent_and_deleted_are_distinct_and_only_the_explicit_sentinel_deletes() -> anyhow::Result<()> {
    let lua = pane()?;
    lua.load(
        r#"
        assert(daemon.on_conflict(function(c)
            assert(c.base_revision == 0 and not c.base_deleted and c.base == nil)
            assert(c.remote_deleted and c.remote_value == nil and c.remote_revision == 2)
            if c.local_deleted then return orb.storage.daemon.DELETE end
            return nil
        end))
        assert(db.conflict_policy("local"))
    "#,
    )
    .exec()?;
    let tombstone = Some(&Record {
        revision: 2,
        value: None,
    });
    assert_eq!(
        decide(&lua, false, "key", None, None, tombstone, 1),
        Replace(None)
    );
    assert_eq!(
        decide(&lua, false, "key", None, Some(&json!(1)), tombstone, 1),
        Manual
    );
    assert_eq!(
        decide(&lua, true, "key", None, None, tombstone, 1),
        Replace(None)
    );
    Ok(())
}

#[test]
fn timeout_invalid_results_mutation_and_actions_defer_without_poisoning_next_key()
-> anyhow::Result<()> {
    let lua = pane()?;
    lua.load(
        r#"
        calls = 0
        local state = 0
        assert(not db.on_conflict(function() state = state + 1 return state end))
        assert(not db.on_conflict(assert))
        assert(state == 0)
    "#,
    )
    .exec()?;
    for body in [
        "return nil",
        "error('private text')",
        "while true do end",
        "return 0/0",
        "return function() end",
        "return 1, 2",
        "return {1, extra=true}",
        "return string.rep('x', 17000)",
        "return string.rep('01234567890123456789', 1048576)",
        "local t={} t.self=t return t",
        "calls = 1 return true",
        "c.key='bad' return 1",
        "c.local_value.left=7 return 1",
        "table.insert(c.remote_value.right, 9) return 1",
        "local _, t = pairs(c.base) t.left=7 return 1",
        "orb.storage.workspace.set('side', 1) return 1",
        "math.max = 1 return math.max",
        "pcall(orb.run, 'bad') return true",
        "return math.random()",
        "return {orb.storage.workspace.DELETE}",
    ] {
        crate::plugins::lua::reset_budget(&lua)?;
        lua.load(format!("assert(db.on_conflict(function(c) if c.key == 'safe' then return false end {body} end))")).exec()?;
        assert_eq!(run(&lua, true, "card"), Manual, "{body}");
        assert_eq!(
            run(&lua, true, "safe"),
            Replace(Some(json!(false))),
            "{body}"
        );
        assert_eq!(lua.globals().get::<i64>("calls")?, 0);
    }
    Ok(())
}
