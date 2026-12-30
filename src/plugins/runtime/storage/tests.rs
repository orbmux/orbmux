use super::super::{Node, Plugin, Source, drafts, source::SourceRoot};
use anyhow::Result;
use std::fs;

fn load(script: &str, private: bool) -> Result<Plugin> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("plugin"))?;
    fs::write(root.join("plugin/check.lua"), script)?;
    let node = Node::new(
        "check".into(),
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

fn invoke(plugin: &Plugin) -> Result<()> {
    plugin.invoke(&plugin.registrations.commands["Check"].0)?;
    Ok(())
}

#[test]
fn values_round_trip_as_plain_copies_and_deletions_are_revisioned() -> Result<()> {
    let p = load(
        r#"
local db=orb.storage
orb.command("Check",function()
  local v,m = db.get("theme")
  assert(v == nil and m.status == "missing" and m.fresh and m.revision==0)
  assert(db.set("theme", false).status == "committed")
  v,m = db.get("theme")
  assert(v == false and m.status == "present" and m.revision==1)
  assert(db.delete("theme",0).status == "conflict")
  assert(db.delete("theme").revision == 2)
  v,m=db.get("theme")
  assert(v==nil and m.status=="deleted" and m.revision==2)
  assert(db.set("theme",{colors={"night",false}}).revision==3)
  v=db.get("theme")
  v.colors[1]="changed"
  local original=db.get("theme")
  assert(original.colors[1]=="night" and original.colors[2]==false)
  assert(db.set("copy",original).status=="committed")
end)
"#,
        false,
    )?;
    invoke(&p)
}

#[test]
fn private_instances_have_no_storage_or_watches() -> Result<()> {
    let p = load(
        r#"
orb.command("Check",function()
  local db=orb.storage
  local v,m=db.get("theme")
  assert(v==nil and m.status=="unavailable" and not m.fresh)
  assert(db.set("theme","SECRET").status=="rejected")
  assert(db.delete("theme").status=="rejected")
  assert(not db.watch("theme",function() end))
end)
"#,
        true,
    )?;
    invoke(&p)
}

#[test]
fn rejects_malformed_operations_and_caps_work_per_invocation() -> Result<()> {
    let p = load(
        r#"
local db=orb.storage
assert(db.set("stage",true).status=="rejected")
orb.command("Check", function()
  local loop = {}
  loop.self = loop
  for _,bad in ipairs({"", "bad\nname", string.rep("a",129), false, {}}) do
    local v,m = db.get(bad)
    assert(v==nil and m.status=="unavailable" and not m.fresh and m.error)
    assert(not db.watch(bad, function() end))
  end
  for _,bad in ipairs({loop, 0/0, math.huge, {1, extra=true}, function() end}) do
    local result=db.set("theme",bad)
    assert(result.status=="rejected" and not result.fresh and result.error)
  end
  assert(db.set("theme",false,-1).status=="rejected")
  assert(db.set("theme",false,1.5).status=="rejected")
  assert(db.set("theme",false,0).status=="committed")
  assert(db.delete("theme").status=="rejected")
  assert(db.get("theme")==false)
  local handles={}
  for n=1,32 do handles[n]=assert(db.watch("theme",function() end)) end
  assert(not db.watch("theme",function() end))
  handles[1]()
  handles[1]()
  assert(db.watch("theme",function() end))
end)
"#,
        false,
    )?;
    invoke(&p)
}

#[test]
fn cancellation_during_delivery_and_watcher_failures_are_isolated() -> Result<()> {
    let p = load(
        r#"
local db=orb.storage
local stop, cancel
stop = assert(db.watch("test",function(value,meta)
  assert(not value and meta.status=="missing")
  cancel()
  stop()
  assert(not db.watch("test",function() end))
  assert(db.set("test",true).status=="rejected")
end))
cancel = assert(db.watch("test",function() error("cancel did not work") end))
assert(db.watch("test",function() error("DO_NOT_ECHO") end))
local calls=0
assert(db.watch("test",function() calls=calls+1 end))
orb.command("Check",function() assert(calls==1) end)
"#,
        false,
    )?;
    let history = super::diagnostics::History::default();
    assert!(super::notify(&p, &Default::default(), false, &history).changed);
    assert!(!super::notify(&p, &Default::default(), true, &history).changed);
    invoke(&p)?;
    let messages = history.snapshot();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].text, "Storage watch failed");
    assert_eq!(
        p.lua.app_data_ref::<super::Handle>().unwrap().watches.len(),
        1
    );
    Ok(())
}

#[test]
fn protected_input_and_revocation_stop_pending_notifications_and_later_writes() -> Result<()> {
    for mode in ["excerpt", "input", "revoked"] {
        let p = load(
            r#"
local db=orb.storage
local calls=0
assert(db.watch("theme",function() calls=calls+1 end))
orb.command("Check",function()
  assert(calls==1)
  assert(db.set("theme","PRIVATE_MARKER").status=="rejected")
  assert(not db.watch("theme", function() end))
  local v,m=db.get("theme")
  assert(v==nil and m.status=="unavailable")
end)
"#,
            false,
        )?;
        let history = super::diagnostics::History::default();
        assert!(super::notify(&p, &Default::default(), false, &history).changed);
        let backend = p
            .lua
            .app_data_ref::<super::Handle>()
            .unwrap()
            .store
            .backend
            .clone();
        backend.commit("theme", Some(false.into()), 0).unwrap();
        match mode {
            "excerpt" => super::payload::observe(
                &p,
                &super::super::Summary {
                    last_user_message: Some("PRIVATE_MARKER".into()),
                    ..Default::default()
                },
            ),
            "input" => super::diagnostics::mark_input(&p.lua),
            _ => p.previews.retire(),
        }
        invoke(&p)?;
        assert!(!super::notify(&p, &Default::default(), true, &history).changed);
        assert!(
            p.lua
                .app_data_ref::<super::Handle>()
                .unwrap()
                .watches
                .is_empty()
        );
        assert_eq!(backend.snapshot().unwrap()["theme"].revision, 1);
        assert!(history.snapshot().is_empty());
    }
    Ok(())
}

#[test]
fn unsubscribed_drawing_code_cannot_accumulate_watches_on_every_frame() -> Result<()> {
    let plugin = load(
        r#"
orb.command("Check",function() end)
"#,
        false,
    )?;
    plugin
        .lua
        .load(
            r#"
      assert(not orb.storage.watch("leak",function() end))
    "#,
        )
        .exec()?;
    Ok(())
}

#[test]
fn old_cache_and_pending_watches_cannot_outlive_a_local_approval() -> Result<()> {
    use super::{Handle, INTERVAL, Identity, Roots, Store, diagnostics, notify, trust};
    let home = tempfile::tempdir()?;
    let root = home.path().canonicalize()?;
    let roots = Roots {
        config: root.join("config"),
        state: root.join("state"),
        data: root.join("data/plug"),
    };
    fs::create_dir(root.join("plugin"))?;
    trust::record(&roots, &[Identity::Local(root.clone())])?;
    let node = Node::new(
        "check".into(),
        Source::Local(root.clone()),
        root.join("init.lua"),
    );
    let store = Store::for_source(&roots, node.source.clone(), None, Default::default());
    store
        .backend
        .commit("theme", Some(false.into()), 0)
        .unwrap();
    fs::write(
        root.join("plugin/check.lua"),
        r#"
local db=orb.storage
local calls=0
assert(db.watch("theme", function(value,meta)
  calls=calls+1
  assert(value==false and meta.revision==1)
end))
function denied()
  local value,meta=db.get("theme")
  assert(value==nil and not meta.fresh and meta.status=="unavailable")
end
orb.command("Check",function()
  denied()
  assert(calls==1 and db.delete("theme").status=="rejected")
end)
"#,
    )?;
    let p = Plugin::load_stored(&node, vec![SourceRoot::local(root)], 1, None, store.clone())?;
    let history = diagnostics::History::default();
    assert!(notify(&p, &Default::default(), false, &history).changed);
    fs::write(roots.state.join("approvals.json"), "[]")?;
    p.lua.app_data_mut::<Handle>().unwrap().refreshed -= INTERVAL;
    p.lua.load("denied()").exec()?;
    assert!(!notify(&p, &Default::default(), true, &history).changed);
    invoke(&p)?;
    assert_eq!(store.backend.snapshot().unwrap()["theme"].revision, 1);
    assert!(history.snapshot().is_empty());
    Ok(())
}
