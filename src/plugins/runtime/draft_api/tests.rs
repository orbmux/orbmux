use super::{install, run};
use crate::plugins::runtime::drafts::{Input, Output};
use anyhow::Result;
use mlua::Lua;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn vm() -> Result<Lua> {
    let lua = crate::plugins::lua::restricted()?;
    let orb = lua.create_table()?;
    install(&lua, &orb)?;
    lua.globals().set("orb", orb)?;
    Ok(lua)
}

fn grant(read: bool, edit: bool, submit: bool) -> Input {
    Input {
        valid: Arc::new(AtomicBool::new(true)),
        text: read.then(|| "a👩‍💻é!".into()),
        selection: read.then_some(1..12),
        edit,
        submit,
    }
}

fn invoke(lua: &Lua, input: Input, code: &str) -> Result<Output> {
    run(lua, input, || Ok(lua.load(code).exec()?))
}

#[test]
fn permissions_are_independent_and_default_to_denial() -> Result<()> {
    let lua = vm()?;
    lua.load("assert(not orb.draft.current())").exec()?;
    invoke(
        &lua,
        grant(false, false, false),
        "assert(not orb.draft.current())",
    )?;
    let output = invoke(
        &lua,
        grant(true, false, false),
        r#"
        local d = assert(orb.draft.current())
        assert(d:read() == 'a👩‍💻é!')
        local first, last = d:selection()
        assert(first == 1 and last == 12 and d:read(first, last) == '👩‍💻')
        assert(not d:replace(first, last, 'other'))
        assert(not d:insert(0, 'x'))
        assert(not d:select(0, 0))
        assert(not d:edit({{start=0, finish=1, text='x'}}))
        assert(not d:submit())
    "#,
    )?;
    assert!(!output.submit && output.edits.is_empty() && output.selection.is_none());

    let output = invoke(
        &lua,
        grant(false, true, false),
        r#"
        local d = assert(orb.draft.current())
        assert(not d:read() and not d:selection() and not d:submit())
        assert(d:insert(0, 'prefix'))
    "#,
    )?;
    assert_eq!(output.edits, [(0..0, "prefix".into())]);
    assert!(!output.submit);
    let output = invoke(
        &lua,
        grant(false, true, false),
        "assert(orb.draft.current():select(0, 1))",
    )?;
    assert_eq!(output.selection, Some(0..1));

    let output = invoke(
        &lua,
        grant(false, false, true),
        r#"
        local d = assert(orb.draft.current())
        assert(not d:read() and not d:selection() and not d:insert(0,'x'))
        assert(d:submit())
    "#,
    )?;
    assert!(output.submit && output.edits.is_empty());
    lua.load("assert(not orb.draft.current())").exec()?;
    Ok(())
}

#[test]
fn formatter_stages_one_sorted_batch_even_if_submit_is_denied() -> Result<()> {
    let lua = vm()?;
    let output = invoke(
        &lua,
        grant(true, true, false),
        r#"
        local d = assert(orb.draft.current())
        local first, last = d:selection()
        assert(d:replace(first, last, '[' .. d:read(first, last) .. ']'))
        assert(d:edit({{start=14,finish=15,text='?'},{start=0,finish=1,text='A'}}))
        assert(d:read() == 'a👩‍💻é!')
        local sent, message = d:submit()
        assert(sent == nil and type(message) == 'string')
    "#,
    )?;
    assert_eq!(
        output.edits,
        [
            (0..1, "A".into()),
            (1..12, "[👩‍💻]".into()),
            (14..15, "?".into())
        ]
    );
    assert!(!output.submit);
    Ok(())
}

#[test]
fn stale_and_revoked_handles_never_return_contents_or_commit_work() -> Result<()> {
    let lua = vm()?;
    invoke(&lua, grant(true, true, true), "old = orb.draft.current()")?;
    for op in [
        "read()",
        "selection()",
        "replace(0, 1, 'x')",
        "select(0, 0)",
        "submit()",
    ] {
        assert!(invoke(&lua, grant(true, true, true), &format!("old:{op}")).is_err());
    }
    let input = grant(true, true, true);
    let valid = input.valid.clone();
    let result = run(&lua, input, || {
        lua.load("d = orb.draft.current(); d:insert(0, 'x')")
            .exec()?;
        valid.store(false, Ordering::Release);
        assert!(lua.load("d:read()").exec().is_err());
        Ok(())
    });
    assert!(result.is_err());
    lua.load("assert(not orb.draft.current())").exec()?;
    Ok(())
}

#[test]
fn failed_calls_drop_pending_edits_and_never_report_private_errors() -> Result<()> {
    let lua = vm()?;
    let error = invoke(
        &lua,
        grant(true, true, false),
        r#"
        local d = orb.draft.current()
        d:insert(0, "secret")
        error("MARKER" .. d:read())
    "#,
    )
    .err()
    .unwrap();
    let detail = format!("{error:#}");
    assert!(!detail.contains("MARKER") && !detail.contains("a👩‍💻é!"));
    lua.load("assert(not orb.draft.current())").exec()?;
    let fresh = invoke(
        &lua,
        grant(true, true, false),
        "assert(orb.draft.current())",
    )?;
    assert!(fresh.edits.is_empty());
    Ok(())
}

#[test]
fn callback_unwinding_removes_the_borrowed_snapshot() -> Result<()> {
    let lua = vm()?;
    let fault = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run(&lua, grant(true, true, true), || panic!("test callback"))
    }));
    assert!(fault.is_err());
    lua.load("assert(not orb.draft.current())").exec()?;
    Ok(())
}

#[test]
fn rejected_batch_keeps_only_the_operations_before_the_batch() -> Result<()> {
    let lua = vm()?;
    let output = run(&lua, grant(true, true, false), || {
        lua.load("d = orb.draft.current(); d:insert(0, 'x')")
            .exec()?;
        // Even a host catching a Lua failure cannot commit part of a batch.
        let failed = lua
            .load(
                r#"
            d:edit({
              {start=1, finish=12, text='y'},
              {start=13, finish=14, text='z'}
            })
        "#,
            )
            .exec();
        assert!(failed.is_err());
        lua.load("d:insert(14, string.rep('x', 65535))").exec()?;
        Ok(())
    })?;
    assert_eq!(output.edits.len(), 2);
    assert_eq!(output.edits[0].0, 0..0);
    assert_eq!(output.edits[1].0, 14..14);
    Ok(())
}

#[test]
fn batch_limits_apply_to_the_entire_invocation() -> Result<()> {
    let lua = vm()?;
    let stage = "local d = orb.draft.current(); for i = 0,63 do assert(d:insert(i,'x')) end";
    let output = invoke(&lua, grant(false, true, false), stage)?;
    assert_eq!(output.edits.len(), 64);
    assert!(
        invoke(
            &lua,
            grant(false, true, false),
            &format!("{stage}; d:insert(64,'x')")
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn malformed_ranges_batches_and_mixed_submissions_are_rejected() -> Result<()> {
    let lua = vm()?;
    for code in [
        "d:read(1,5)",   // byte boundary inside one joined grapheme
        "d:read(13,14)", // split UTF-8 sequence
        "d:read('1',12)",
        "d:read(-1,1)",
        "d:read(1)",
        "d:read(2,1)",
        "d:read(1,16)",
        "d:select(1,5)",
        "d:replace(13,14,'x')",
        "d:insert(5,'x')",
        "d:insert(1,1)",
        "d:insert(1,string.char(255))",
        "d:insert(0,string.rep('a',65536)); d:insert(1,'x')",
        "d:edit({})",
        "d:edit({[2]={start=1,finish=1,text='x'}})",
        "d:edit({{start=1,finish=1,text='x',extraneous=true}})",
        "d:edit({{start=1,finish=14,text='x'},{start=12,finish=15,text='y'}})",
        "d:insert(1,'x'); d:insert(1,'y')",
        "d:replace(1,14,'x'); d:replace(12,15,'y')",
        "d:submit(true)",
        "d:submit(); d:submit()",
        "d:submit(); d:insert(0,'x')",
        "d:insert(0,'x'); d:submit()",
        "d:select(0,1); d:submit()",
        "d:replace(0,1,'X'); d:select(0,1)",
        "d:select(0,1); d:replace(0,1,'X')",
    ] {
        let code = format!("local d = orb.draft.current(); {code}");
        assert!(
            invoke(&lua, grant(true, true, true), &code).is_err(),
            "{code}"
        );
    }
    Ok(())
}
