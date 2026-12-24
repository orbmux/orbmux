use super::*;

fn eval(vm: &mut Evaluator, source: &str) -> String {
    let output = vm.evaluate(source, Context::default());
    assert!(!output.failed, "{}", output.text);
    output.text
}

#[test]
fn evaluates_only_explicit_text_and_keeps_globals_per_client() -> anyhow::Result<()> {
    let mut vm = Evaluator::new()?;
    assert_eq!(eval(&mut vm, " =orb.api_version"), "1");
    assert_eq!(eval(&mut vm, "n = 7"), "OK");
    assert_eq!(
        eval(&mut vm, "print('first', n); return nil, false, n + 2"),
        "first 7\nnil false 9"
    );
    assert_eq!(eval(&mut vm, "=n"), "7");
    assert_eq!(eval(&mut Evaluator::new()?, "=n"), "nil");
    assert!(vm.evaluate("=", Context::default()).failed);
    assert!(vm.evaluate("n + 10", Context::default()).failed);
    assert_eq!(eval(&mut vm, "=n"), "7");
    Ok(())
}

#[test]
fn captured_queries_read_fresh_copies_of_public_data() -> anyhow::Result<()> {
    let mut vm = Evaluator::new()?;
    eval(
        &mut vm,
        "windows=orb.context.windows; rows=orb.context.threads",
    );
    let context = Context {
        windows: vec![Window {
            id: 8,
            name: Some("left".into()),
            focused: true,
            width: 61,
            height: 24,
        }],
        threads: vec![Thread {
            execution_host: "dev".into(),
            thread_id: "same".into(),
            thread_name: "Plan".into(),
            status: "working".into(),
            online: true,
        }],
    };
    let out = vm.evaluate(
        r#"
        local pane, row = windows()[1], rows()[1]
        assert(pane.id == 8 and pane.focused and pane.width == 61 and pane.height == 24)
        assert(row.execution_host == "dev" and row.thread_id == "same" and row.online)
        assert(row.last_user_message == nil and row.draft == nil and pane.buffer == nil)
        row.thread_name = "spoof"
        return pane.name, rows()[1].thread_name, row.status
    "#,
        context,
    );
    assert_eq!(out.text, "left Plan working");
    assert_eq!(eval(&mut vm, "= #windows(), #rows()"), "0 0");
    Ok(())
}

#[test]
fn denies_side_effects_private_handles_and_unsafe_libraries() -> anyhow::Result<()> {
    let mut vm = Evaluator::new()?;
    for chunk in [
        "orb.draft.current()",
        "orb.dashboard.request('submit')",
        "orb.view.show('sample')",
        "orb.storage.get('key')",
        "orb.log.info('x')",
        "require('plugin')",
        "os.execute('false')",
        "io.open('/proc/self/status')",
        "loadstring('return 1')()",
        "debug.getregistry()",
        "math.random()",
        "math.randomseed(42)",
        "pcall(print, 1)",
        "xpcall(print, print)",
        "coroutine.create(print)",
        "string.match('x', 'x')",
        "string.dump(print)",
        "setmetatable({}, {})",
        "\x1bLua",
        "string.rep('', 100000000)",
        "table.insert({}, -100, 'x')",
    ] {
        let out = vm.evaluate(chunk, Context::default());
        assert!(out.failed, "allowed {chunk}");
        assert!(!out.text.contains("stack traceback"));
        assert_eq!(eval(&mut vm, "=2+3"), "5");
    }
    Ok(())
}

#[test]
fn limits_native_table_work_and_preserves_normal_operations() -> anyhow::Result<()> {
    let mut vm = Evaluator::new()?;
    // A sparse table can have a very large length with little memory use.
    eval(
        &mut vm,
        "t={1,2,3,4,5,6,7,8,9}; t[16]=true; for i=0,12 do t[17*2^i]=true end; assert(#t > 65536)",
    );
    for operation in [
        "table.insert(t, 1, 0)",
        "table.remove(t, 1)",
        "table.sort(t)",
        "unpack(t)",
    ] {
        let out = vm.evaluate(operation, Context::default());
        assert!(
            out.failed && out.text.contains("table limit"),
            "{operation}: {}",
            out.text
        );
    }
    assert_eq!(
        eval(
            &mut vm,
            "local t={3,1}; table.insert(t,2); table.sort(t); return table.remove(t), unpack(t)"
        ),
        "3 1 2"
    );
    Ok(())
}

#[test]
fn runaway_allocations_loops_and_output_leave_the_next_prompt_usable() -> anyhow::Result<()> {
    let mut vm = Evaluator::new()?;
    for (source, expected) in [
        ("while true do end", "100 ms"),
        (
            "s='pinned'; return string.rep(string.rep('x', 4096), 4096)",
            "memory limit",
        ),
        ("print(string.rep('x', 5000))", "output limit"),
        ("return string.rep('x', 5000)", "output limit"),
        ("for i=1,65 do print(i) end", "output limit"),
    ] {
        let out = vm.evaluate(source, Context::default());
        assert!(
            out.failed && out.text.contains(expected),
            "{source}: {}",
            out.text
        );
        assert!(out.text.len() <= 4096);
        assert_eq!(eval(&mut vm, "=orb.api_version"), "1");
        assert_eq!(eval(&mut vm, "=s"), "nil");
    }
    assert!(
        vm.evaluate(&" ".repeat(MAX_SOURCE + 1), Context::default())
            .failed
    );
    Ok(())
}

#[test]
fn table_inspection_observes_the_lua_deadline() -> anyhow::Result<()> {
    use std::time::{Duration, Instant};

    let mut vm = Evaluator::new()?;
    let table = vm.vm.create_table()?;
    table.set("answer", 42)?;
    let values = MultiValue::from_vec(vec![Value::Table(table)]);
    // Rust walks the returned table after Lua's instruction hook has stopped.
    lua::budget_from(&vm.vm, Instant::now() - Duration::from_secs(1));
    let mut capture = Capture::default();
    let error = capture.write(&vm.vm, values).unwrap_err();
    assert!(error.to_string().contains("100 ms"));
    assert!(capture.text.is_empty());
    assert_eq!(eval(&mut vm, "print({answer=42})"), "{answer=42}");
    Ok(())
}

#[test]
fn bounded_inspection_handles_cycles_controls_and_malformed_text() -> anyhow::Result<()> {
    let mut vm = Evaluator::new()?;
    let table = eval(&mut vm, "local t={answer=42}; t.self=t; return t");
    assert!(table.contains("answer") && table.contains("42") && !table.contains("0x"));
    let opaque = eval(&mut vm, "return tostring(orb), tostring(print)");
    assert_eq!(opaque, "<table> <function>");
    let text = eval(&mut vm, r#"print("test\27[2J", string.char(255, 0), "日")"#);
    assert!(text.contains("日") && !text.contains(char::is_control));
    for chunk in [
        "error(string.rep('x', 200000))",
        r#"error("failed\27[0m")"#,
        "error(orb)",
        "error(print)",
        "local =",
    ] {
        let out = vm.evaluate(chunk, Context::default());
        assert!(out.failed && !out.text.contains(char::is_control) && out.text.len() <= 4096);
        assert!(!out.text.contains("0x"));
    }
    Ok(())
}

#[test]
fn completed_prints_precede_errors_when_the_diagnostic_still_fits() -> anyhow::Result<()> {
    let mut vm = Evaluator::new()?;
    let out = vm.evaluate("print('before'); error('problem')", Context::default());
    assert!(out.failed);
    assert_eq!(out.text, "before\nscratch:1: problem");
    let out = vm.evaluate(
        "print('done'); print('partial', string.rep('x', 5000))",
        Context::default(),
    );
    assert!(out.failed && out.text.starts_with("done\noutput limit"));
    let out = vm.evaluate(
        "print(string.rep('x', 4096)); error('stop')",
        Context::default(),
    );
    assert!(out.failed && out.text.len() <= MAX_OUTPUT);
    assert_eq!(out.text, "scratch:1: stop");
    assert_eq!(eval(&mut vm, "=true"), "true");
    Ok(())
}

#[test]
fn diagnostics_do_not_record_console_output_or_errors() -> anyhow::Result<()> {
    let mut vm = Evaluator::new()?;
    for source in ["print('sample text')", "error('sample text')"] {
        let out = vm.evaluate(source, Context::default());
        assert!(out.text.contains("sample text"));
        assert!(!format!("{out:?}").contains("sample text"));
    }
    Ok(())
}
