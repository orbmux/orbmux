use super::*;
use crate::plugins::runtime::{CallbackErrors, Node, Plugin, source::SourceRoot};
use std::{fs, sync::Arc};

fn plugin(script: &str) -> Result<Plugin> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("plugin"))?;
    fs::write(root.join("plugin/board.lua"), script)?;
    let node = Node::new(
        "cards".into(),
        Source::Local(root.to_owned()),
        root.join("init.lua"),
    );
    Plugin::load(&node, vec![SourceRoot::local(root.to_owned())], 1)
}

#[test]
fn named_views_are_local_lazy_and_share_the_registration_limit() -> Result<()> {
    let source = r#"
        local function unused() error("dormant view called") end
        orb.ui.dashboard("board", unused)
        orb.view.define("board", unused)
    "#;
    plugin(source)?;
    for (body, expected) in [
        ("orb.view.define('board', unused)", "duplicate"),
        ("orb.view.define('../escape', unused)", "name"),
        ("orb.view.define(1, unused)", "string"),
        ("orb.view.define('bad', false)", "function"),
        ("orb.view.define('bad', unused, false)", "define(name"),
        ("orb.view.show('board')", "only commands and keys"),
        (
            "for i = 1, 255 do orb.view.define('v'..i, unused) end",
            "too many plugin registrations",
        ),
    ] {
        let err = plugin(&format!("{source}\n{body}")).err().context(body)?;
        assert!(format!("{err:#}").contains(expected), "{body}: {err:#}");
    }
    Ok(())
}

#[test]
fn named_views_rebuild_without_repeating_the_command_or_sharing_handles() -> Result<()> {
    let plugin = plugin(
        r#"
        local opens, draws = 0, 0
        orb.view.define("board", function()
          draws = draws + 1
          local id = opens.."/"..draws
          local b = orb.buf.get_or_create("cards", {text=id})
          orb.keymap.set("x", function() return id end, {buffer=b,desc=id})
          return b
        end)
        orb.command("Open", function()
          opens = opens + 1
          orb.view.show("board")
        end)
        orb.keymap.set("<prefix>X", function() orb.view.show("board") end)
        orb.command("Legacy", function() orb.view.open(orb.buf.get_or_create("cards")) end)
    "#,
    )?;
    let callbacks = Callbacks {
        plugin: &plugin,
        errors: &CallbackErrors::default(),
    };
    let Some(Request::Open(View::Buffer(first))) = callbacks.command("Open", None)?.0 else {
        panic!("no command view")
    };
    assert_eq!(first.factory.as_deref(), Some("board"));
    assert_eq!(first.name, "cards");
    let rebuilt = callbacks.named_view("board")?;
    let Some(Request::Open(View::Buffer(keyed))) = callbacks.key("<prefix>X", None)?.0 else {
        panic!("no key view")
    };
    for (decl, expected) in [(*first, "1/1"), (rebuilt, "1/2"), (*keyed, "1/3")] {
        assert_eq!(decl.text, expected);
        assert_eq!(decl.descriptions()[&'x'], expected);
        let line = callbacks.buffer_key(
            &decl,
            &BufferKey {
                key: 'x',
                revision: 1,
                row: 1,
                column: 1,
                line: String::new(),
            },
        )?;
        assert_eq!(line.as_deref(), Some(expected));
    }
    let Some(Request::Open(View::Buffer(legacy))) = callbacks.command("Legacy", None)?.0 else {
        panic!("no legacy view")
    };
    assert!(legacy.factory.is_none());
    Ok(())
}

#[test]
fn named_views_do_not_inherit_the_commands_privileges_or_declarations() -> Result<()> {
    let plugin = plugin(
        r#"
        local old
        local function open() return orb.buf.get_or_create("new") end
        orb.view.define("good", open)
        orb.view.define("stale", function() return old end)
        orb.view.define("action", function() orb.dashboard.request("session.create") return open() end)
        orb.view.define("recurse", function() orb.view.show("good") return open() end)
        orb.view.define("panels", function()
          return orb.buf.get_or_create("nested", {editable=false}), {panels=function() end}
        end)
        for _, name in ipairs({"good", "stale", "action", "recurse", "panels", "missing"}) do
          orb.command("Test"..name, function()
            old = orb.buf.get_or_create("old")
            orb.view.show(name)
          end)
        end
        orb.command("Late", function() orb.view.define("new", open) end)
        orb.command("Extra", function() orb.view.show("good", true) end)
    "#,
    )?;
    let callbacks = Callbacks {
        plugin: &plugin,
        errors: &CallbackErrors::default(),
    };
    for (command, expected) in [
        ("Teststale", "expired"),
        ("Testaction", "dashboard"),
        ("Testrecurse", "only commands and keys"),
        ("Testpanels", "panels require"),
        ("Testmissing", "unknown view missing"),
        ("Late", "registrations are closed"),
        ("Extra", "show(name)"),
    ] {
        let err = callbacks
            .command(command, Some(Arc::default()))
            .err()
            .context(command)?;
        assert!(format!("{err:#}").contains(expected), "{command}: {err:#}");
    }
    assert!(matches!(
        callbacks.command("Testgood", None)?.0,
        Some(Request::Open(View::Buffer(_)))
    ));
    let missing = callbacks.named_view("old-factory").err().unwrap();
    assert!(missing.to_string().contains("close the view and retry"));
    // A computed factory name can itself include an excerpt.
    assert!(plugin.previews.grant());
    let err = callbacks.command("Testmissing", None).err().unwrap();
    assert!(format!("{err:#}").contains("details hidden"));
    Ok(())
}
