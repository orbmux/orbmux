use super::*;
use crate::plugins::graph::{Node, Source};
use crate::plugins::runtime::api::{Pending, Plugin};
use crate::plugins::runtime::source::SourceRoot;
use anyhow::Result;

#[test]
fn exports_are_opt_in_and_only_registered_names_cross_the_boundary() -> Result<()> {
    let lua = plugin(
        r#"
        hidden_global = 'unlisted'
        local private = 'closure'
        local state = {count = 1, child = {value = 2}}
        local child = state.child
        local exports = {
            state = state,
            bump = function(n) state.count = state.count + n; return state.count, child.value end,
        }
        orb.dev.expose(exports)
        exports.changed = {secret = private}
        function draw() return state.count, child.value end
    "#,
    )?;
    assert!(available(&lua));
    assert_eq!(run(&lua, "=state.count"), "1");
    assert_eq!(
        run(
            &lua,
            "state.count = 8; state.child.value = 6; print(bump(1)); return state.count"
        ),
        "9 6\n9"
    );
    assert_eq!(lua.load("return draw()").eval::<(i64, i64)>()?, (9, 6));
    assert_eq!(
        run(
            &lua,
            "=hidden_global, private, changed, draw, require, debug, orb"
        ),
        "nil nil nil nil nil nil nil"
    );
    assert!(!available(&plugin("return")?));
    Ok(())
}

fn plugin(source: &str) -> Result<Lua> {
    let root = tempfile::tempdir()?;
    let dir = root.path().to_owned();
    std::fs::create_dir(dir.join("plugin"))?;
    std::fs::write(dir.join("plugin").join("init.lua"), source)?;
    let node = Node::new("view".into(), Source::Local(dir.clone()), dir.clone());
    Ok(Plugin::load(&node, vec![SourceRoot::local(dir)], 1)?.lua)
}
fn run(lua: &Lua, source: &str) -> String {
    let output = evaluate(lua, source);
    assert!(!output.failed, "failed: {}", output.text);
    output.text
}

#[test]
fn rejects_invalid_exports_and_late_declarations() -> Result<()> {
    for exports in [
        "{}",
        "{[1]={}}",
        "{['bad token']={}}",
        "{b=1}",
        "{f=orb.thread.compose}",
        "{state=orb}",
        "{s=_G}",
        "{debug={}}",
        "{orb={}}",
        "{print={}}",
        "{['while']={}}",
        "{x={}}, 'extra'",
    ] {
        assert!(
            plugin(&format!("orb.dev.expose({exports})")).is_err(),
            "accepted {exports}"
        );
    }
    assert!(plugin("orb.dev.expose({x={}}); orb.dev.expose({y={}})").is_err());
    let lua = plugin("return")?;
    assert!(lua.load("orb.dev.expose({state={}})").exec().is_err());
    assert!(!available(&lua));
    Ok(())
}

#[test]
fn nested_requests_and_new_registrations_stay_blocked_even_with_an_open_request_slot() -> Result<()>
{
    let lua = plugin(
        r#"
        local compose = orb.thread.compose
        local function nested() compose() end
        orb.dev.expose({
            navigate=function() nested() end,
            register=function() orb.command('Surprise',function() end) end,
            check=function() return 'still running' end,
        })
    "#,
    )?;
    lua.set_app_data(None::<Pending>);
    for source in ["navigate()", "register()"] {
        let out = evaluate(&lua, source);
        assert!(out.failed);
        assert!(!active(&lua));
        assert!(lua.app_data_ref::<Option<Pending>>().unwrap().is_none());
    }
    assert_eq!(run(&lua, "=check()"), "still running");
    lua.load("orb.thread.compose()").exec()?;
    assert!(lua.remove_app_data::<Option<Pending>>().unwrap().is_some());
    Ok(())
}

#[test]
fn function_arguments_outputs_and_edits_are_plain_data_only() -> Result<()> {
    let lua = plugin(
        r#"
        local s={x=1}
        local function echo(...) return ... end
        orb.dev.expose({s=s,echo=echo, leak=function() return orb.thread.compose end})
    "#,
    )?;
    for src in [
        "=leak()",
        "s.x=function() end",
        "s.x=s",
        "s.x=print",
        "echo(function() end)",
        "echo({callback=print})",
        "s={}",
        "echo=nil",
        "orb={}",
    ] {
        assert!(evaluate(&lua, src).failed, "accepted {src}");
        assert_eq!(run(&lua, "=s.x"), "1");
    }
    assert_eq!(
        run(&lua, "=echo(false, nil, 'ok', {x=2})"),
        "false nil ok {x=2}"
    );
    Ok(())
}

#[test]
fn protects_the_host_and_recovers_after_errors_and_limits() -> Result<()> {
    let lua = plugin(
        r#"
        orb.dev.expose({
            runaway = function() while true do end end,
            flood = function() return string.rep('x', 5000) end,
            sensitive = function() error('marker from plugin') end,
            answer = function() return 42 end,
        })
    "#,
    )?;
    for source in [
        "runaway()",
        "=flood()",
        "sensitive()",
        "while true do end",
        "print(string.rep('x',5000))",
        "return string.rep(string.rep('x',4096),4096)",
    ] {
        let out = evaluate(&lua, source);
        assert!(out.failed, "accepted {source}");
        assert!(
            !out.text.contains("marker from plugin") && !out.text.contains("traceback"),
            "{}",
            out.text
        );
        assert!(!active(&lua));
        assert_eq!(run(&lua, "=answer()"), "42");
    }
    Ok(())
}

#[test]
fn expired_sync_cannot_remove_a_live_export_or_change_its_fields() -> Result<()> {
    use std::time::{Duration, Instant};
    let live = plugin("orb.dev.expose({state={x=1}})")?;
    let exports = live.app_data_ref::<Exports>().unwrap().clone();
    let vm = lua::restricted()?;
    let mut mirror = Mirror::new(&vm, &exports.state)?;
    mirror.tables().get::<Table>("state")?.set("x", 77)?;
    lua::budget_from(&live, Instant::now() - Duration::from_secs(1));
    assert!(mirror.commit(&live).is_err());
    assert_eq!(run(&live, "=state.x"), "1");
    Ok(())
}

#[test]
fn nested_aliases_and_removed_fields_follow_calls_in_one_run() -> Result<()> {
    let lua = plugin(
        r#"
        local child = { n=1, drop=2 }
        local state = {left=child, right=child}
        orb.dev.expose({
            state=state,
            step=function() child.n=child.n+1; return child.drop, child.n end,
        })
    "#,
    )?;
    assert_eq!(
        run(
            &lua,
            "local c=state.left; c.n=5; c.drop=nil; print(step()); return c==state.right, state.right.n"
        ),
        "nil 6\ntrue 6"
    );
    assert_eq!(run(&lua, "=state.left.drop, state.right.n"), "nil 6");
    Ok(())
}

#[test]
fn captured_native_helpers_stay_bounded_during_exposed_calls() -> Result<()> {
    let lua = plugin(
        r#"
        local insert, remove, sort, expand = table.insert, table.remove, table.sort, unpack
        local seed = math.randomseed
        local t = {1,2,3,4,5,6,7,8,9}
        t[16]=true
        for i=0,12 do t[17*2^i]=true end
        assert(#t > 65536)
        orb.dev.expose({
            add=function() insert(t, 1, 'x') end,
            drop=function() remove(t, 1) end,
            order=function() sort(t) end,
            list=function() return expand(t) end,
            change=function() seed(42) end,
            memory=function() return string.rep(string.rep('x',4096),4096) end,
            allowed=function() local a={2,1}; insert(a,3); sort(a); return remove(a),expand(a) end,
        })
    "#,
    )?;
    for src in [
        "add()", "drop()", "order()", "list()", "change()", "memory()",
    ] {
        assert!(evaluate(&lua, src).failed, "accepted {src}");
        assert_eq!(run(&lua, "=allowed()"), "3 1 2");
    }
    // Outside evaluation the public API must keep its usual semantics.
    lua.load("local a={}; table.insert(a, 5); assert(unpack(a)==5)")
        .exec()?;
    Ok(())
}

#[test]
fn live_deadline_is_checked_at_native_call_boundaries() -> Result<()> {
    use std::{
        cell::Cell,
        rc::Rc,
        time::{Duration, Instant},
    };
    let lua = plugin("orb.dev.expose({f=function() expire(); ping() end})")?;
    let called = Rc::new(Cell::new(false));
    let observed = called.clone();
    lua.globals().set(
        "expire",
        lua.create_function(|lua, ()| {
            lua::budget_from(lua, Instant::now() - Duration::from_secs(1));
            Ok(())
        })?,
    )?;
    lua.globals().set(
        "ping",
        lua.create_function(move |_, ()| {
            observed.set(true);
            Ok(())
        })?,
    )?;
    assert!(evaluate(&lua, "f()").failed);
    assert!(!called.get());
    lua::reset_budget(&lua)?;
    lua.load("ping()").exec()?;
    assert!(called.get());
    Ok(())
}
