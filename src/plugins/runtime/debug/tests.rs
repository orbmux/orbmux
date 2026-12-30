use super::*;
use crate::plugins::{
    paths::Roots,
    runtime::{CallbackErrors, Job, Reply, Summary, payload, reload},
    trust::{self, Identity},
};
use std::fs;

const BOARD: &str = r#"
    local state = {count = 1}
    local function bump(n)
        state.count = state.count + n
        return state.count
    end
    orb.dev.expose({state=state, bump=bump})
    orb.command("Open", function() end)
"#;

fn fixture(
    names: &[(&str, &str, bool)],
) -> Result<(tempfile::TempDir, Worker, mpsc::Receiver<Reply>)> {
    let dir = tempfile::tempdir()?;
    let roots = Roots {
        config: dir.path().join("config"),
        data: dir.path().join("data"),
        state: dir.path().join("state"),
    };
    let mut ids = Vec::new();
    let mut specs = String::new();
    for (name, code, dev) in names {
        let path = roots.config.join(name);
        fs::create_dir_all(path.join("plugin"))?;
        fs::write(path.join("plugin/main.lua"), code)?;
        ids.push(Identity::Local(path));
        specs.push_str(&format!("{{dir='{name}',dev={dev}}},"));
    }
    trust::record(&roots, &ids)?;
    fs::write(
        roots.config.join("init.lua"),
        format!("require('plug').setup({{{specs}}})"),
    )?;
    let (tx, rx) = mpsc::sync_channel(32);
    let mut worker = Worker::new(roots, false, false, tx, CallbackErrors::default());
    worker.dispatch(Job::Reload);
    assert!(matches!(rx.try_recv(), Ok(Reply::Registry(_))));
    Ok((dir, worker, rx))
}

fn attach(worker: &mut Worker, name: &str) -> Result<Target> {
    let (send, receive) = mpsc::channel();
    worker.dispatch(Job::Console(Request::Attach(name.into(), send)));
    receive.try_recv()?
}

fn eval(worker: &mut Worker, target: &Target, source: &str) -> Result<Output> {
    let (send, receive) = mpsc::channel();
    worker.dispatch(Job::Console(Request::Eval(
        target.clone(),
        source.into(),
        send,
    )));
    receive.try_recv()?
}

#[test]
fn explicit_target_is_unique_watched_and_exposed() -> Result<()> {
    let (_dir, mut worker, _rx) = fixture(&[
        ("left.orbmux", BOARD, true),
        ("left-extra", BOARD, true),
        ("right", "", true),
        ("off", BOARD, false),
        ("dupe", BOARD, true),
        ("dupe.orbmux", BOARD, true),
    ])?;
    assert!(attach(&mut worker, "le").is_err());
    assert!(
        attach(&mut worker, "dupe")
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );
    assert!(attach(&mut worker, "right").is_err());
    assert!(attach(&mut worker, "off").is_err());
    let left = attach(&mut worker, "left")?;
    let other = attach(&mut worker, "left-extra")?;
    assert!(left.same(&attach(&mut worker, "left.orbmux")?));
    assert!(!left.same(&other));
    assert_ne!(left.instance, other.instance);
    assert_eq!(
        eval(&mut worker, &left, "state.count = 40; return bump(2)")?.text,
        "42"
    );
    assert_eq!(eval(&mut worker, &other, "=state.count")?.text, "1");
    Ok(())
}

#[test]
fn public_vm_loses_its_target_on_first_excerpt_or_private_message() -> Result<()> {
    let (_dir, mut worker, _rx) =
        fixture(&[("a", BOARD, true), ("b", BOARD, true), ("c", BOARD, true)])?;
    let a = attach(&mut worker, "a")?;
    let b = attach(&mut worker, "b")?;
    let c = attach(&mut worker, "c")?;
    let public = Summary {
        thread_id: "t".into(),
        online: true,
        ..Default::default()
    };
    let private = Summary {
        last_user_message: Some("marker".into()),
        ..public.clone()
    };
    let plugin = |name: &str| worker.instances.entries[name].plugin.as_ref().unwrap();
    payload::observe(plugin("a"), &public);
    assert!(a.valid());
    payload::observe(plugin("a"), &private);
    assert!(!a.valid());
    assert!(worker.info.previews["b"].grant());
    assert!(!b.valid());
    super::super::diagnostics::mark_input(&plugin("c").lua);
    assert!(!c.valid());
    for stale in [a, b, c] {
        assert!(eval(&mut worker, &stale, "=state.count").is_err());
        assert!(attach(&mut worker, &stale.name).is_err());
    }
    Ok(())
}

#[test]
fn named_reload_invalidates_only_its_target_and_stop_retires_modified_state() -> Result<()> {
    let (_dir, mut worker, _rx) = fixture(&[("a", BOARD, true), ("b", BOARD, true)])?;
    let a = attach(&mut worker, "a")?;
    let b = attach(&mut worker, "b")?;
    assert_eq!(
        eval(&mut worker, &a, "state.count = 8; return state.count")?.text,
        "8"
    );
    worker.dispatch(Job::ReloadLocal(Box::new(reload::Request {
        name: "a".into(),
        ..Default::default()
    })));
    assert!(!a.valid());
    assert!(b.valid());
    assert!(eval(&mut worker, &a, "=state.count").is_err());
    let fresh = attach(&mut worker, "a")?;
    assert_ne!(fresh.instance, a.instance);
    assert_eq!(eval(&mut worker, &fresh, "=state.count")?.text, "1");
    worker.dispatch(Job::Dev("a".into(), false));
    assert!(!fresh.valid());
    assert!(!worker.info.loaded.contains_key("a"));
    assert!(b.valid());
    worker.dispatch(Job::Reload);
    assert!(!b.valid());
    assert!(!b.same(&attach(&mut worker, "b")?));
    assert!(attach(&mut worker, "a").is_err());
    Ok(())
}

#[test]
fn an_in_flight_private_read_or_grant_change_discards_the_whole_reply() -> Result<()> {
    for transition in ["grant", "revoke", "input", "approval"] {
        let (_dir, mut worker, _rx) = fixture(&[(
            "a",
            r#"orb.dev.expose({trigger = function() change_access(); return 'private-marker' end})"#,
            true,
        )])?;
        let access = worker.info.previews["a"].clone();
        if transition == "revoke" {
            assert!(access.grant());
        }
        let target = attach(&mut worker, "a")?;
        let lua = &worker.instances.entries["a"].plugin.as_ref().unwrap().lua;
        let approvals = worker.roots.state.join("approvals.json");
        // Change shared authorization exactly between the worker's preflight
        // and return checks, without depending on the thread scheduler.
        let change = lua.create_function(move |lua, ()| {
            match transition {
                "grant" => assert!(access.grant()),
                "revoke" => assert!(access.revoke()),
                "input" => diagnostics::mark_input(lua),
                "approval" => fs::write(&approvals, "[]")?,
                _ => unreachable!(),
            }
            Ok(())
        })?;
        lua.globals().set("change_access", change)?;
        let error = eval(
            &mut worker,
            &target,
            "print('private-marker'); return trigger()",
        )
        .unwrap_err();
        assert!(!error.to_string().contains("private-marker"));
        assert!(!target.valid(), "{transition}");
        assert!(attach(&mut worker, "a").is_err());
        assert!(
            worker
                .errors
                .messages
                .snapshot()
                .iter()
                .all(|m| !m.text.contains("private-marker"))
        );
    }
    Ok(())
}

#[test]
fn a_debugged_vm_cannot_later_log_or_restore_operator_input() -> Result<()> {
    let code = r#"
        local state = {value="initial"}
        orb.dev.expose({state=state})
        orb.command("Echo", function() orb.log.info(state.value) end)
        orb.lifecycle({
            on_save=function() return {version=1, value=state.value} end,
            on_restore=function(data) state.value=data.value end,
        })
    "#;
    let (_dir, mut worker, _rx) = fixture(&[("a", code, true), ("b", BOARD, true)])?;
    let a = attach(&mut worker, "a")?;
    let b = attach(&mut worker, "b")?;
    let echo = |worker: &Worker| {
        let plugin = worker.instances.entries["a"].plugin.as_ref().unwrap();
        plugin.invoke(&plugin.registrations.commands["Echo"].0)
    };
    echo(&worker)?;
    assert_eq!(worker.errors.messages.snapshot()[0].text, "initial");
    assert!(!eval(&mut worker, &a, "state.value='operator-marker'")?.failed);
    assert_eq!(
        eval(&mut worker, &a, "=state.value")?.text,
        "operator-marker"
    );
    echo(&worker)?;
    let source = worker.instances.entries["a"].plugin.as_ref().unwrap();
    let recipient = worker.instances.entries["b"].plugin.as_ref().unwrap();
    payload::check(source, recipient, &[])?;
    assert!(a.valid() && !b.valid());
    assert!(
        worker
            .errors
            .messages
            .snapshot()
            .iter()
            .all(|m| !m.text.contains("operator-marker"))
    );
    worker.dispatch(Job::ReloadLocal(Box::new(reload::Request {
        name: "a".into(),
        ..Default::default()
    })));
    let fresh = attach(&mut worker, "a")?;
    assert_eq!(eval(&mut worker, &fresh, "=state.value")?.text, "initial");
    Ok(())
}

#[test]
fn identical_names_in_another_client_are_never_the_same_target() -> Result<()> {
    let (_a, mut first, _rx) = fixture(&[("a", BOARD, true)])?;
    let (_b, mut second, _other_rx) = fixture(&[("a", BOARD, true)])?;
    let a = attach(&mut first, "a")?;
    let b = attach(&mut second, "a")?;
    assert!(!a.same(&b));
    assert!(eval(&mut second, &a, "state.count = 99").is_err());
    assert_eq!(eval(&mut second, &b, "=state.count")?.text, "1");
    drop(first);
    assert!(!a.valid() && b.valid());
    Ok(())
}

#[test]
fn delayed_callback_and_unload_errors_cannot_echo_console_input() -> Result<()> {
    let code = r#"
        local state = {value="initial"}
        orb.dev.expose({state=state})
        local function fail() error(state.value) end
        orb.command("Fail", fail)
        orb.lifecycle({on_unload=fail})
    "#;
    let (_dir, mut worker, _rx) = fixture(&[("a", code, true)])?;
    let target = attach(&mut worker, "a")?;
    assert!(!eval(&mut worker, &target, "state.value='operator-marker'")?.failed);
    let callbacks = worker.callbacks("a")?;
    let notice = callbacks.command("Fail", None).err().unwrap();
    let unload = callbacks.plugin.lifecycle_unload().unwrap_err();
    for diagnostic in [
        format!("{notice:#}"),
        format!("{unload:#}"),
        worker.errors.report().join(" "),
    ] {
        assert!(!diagnostic.contains("operator-marker"), "{diagnostic}");
    }
    assert!(target.valid());
    Ok(())
}

#[test]
fn receiving_an_excerpt_from_another_plugin_revokes_a_previously_attached_recipient() -> Result<()>
{
    let (_dir, mut worker, _rx) = fixture(&[("a", BOARD, true), ("b", BOARD, true)])?;
    for name in ["a", "b"] {
        assert!(worker.info.previews[name].grant());
    }
    let b = attach(&mut worker, "b")?;
    let sender = worker.instances.entries["a"].plugin.as_ref().unwrap();
    let recipient = worker.instances.entries["b"].plugin.as_ref().unwrap();
    let row = Summary {
        thread_id: "t".into(),
        online: true,
        last_user_message: Some("private".into()),
        ..Default::default()
    };
    payload::observe(sender, &row);
    payload::check(sender, recipient, &[row])?;
    assert!(!b.valid());
    assert!(attach(&mut worker, "b").is_err());
    Ok(())
}

#[test]
fn the_playground_only_accepts_its_entry_even_when_dependencies_export_state() -> Result<()> {
    use crate::plugins::runtime::playground::Session;

    let dir = tempfile::tempdir()?;
    let entry = dir.path().join("board.orbmux");
    let dependency = dir.path().join("library");
    for root in [&entry, &dependency] {
        fs::create_dir_all(root.join("plugin"))?;
        fs::write(root.join("plugin/main.lua"), BOARD)?;
    }
    let mut play = Session::open(&entry, None, &[dependency])?;
    let mut attach = |name: &str| {
        let (send, receive) = mpsc::channel();
        play.dispatch(Job::Console(Request::Attach(name.into(), send)))?;
        receive.try_recv()?
    };
    let target = attach("board")?;
    assert_eq!(target.name, "board.orbmux");
    assert!(attach("board.orbmux-dependency-1").is_err());
    drop(play);
    assert!(!target.valid());
    Ok(())
}
