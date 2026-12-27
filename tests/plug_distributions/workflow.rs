//! ORB-91 scripted release exercise. All Git traffic goes through Sources.
use super::*;

const ALICE: &str = "https://github.com/alice/setup.git";
const BOB: &str = "https://github.com/bob/base.git";
const BASE: &str = "require('plug').setup({{'team/kanban',cmd='Kanban',opts={title='Bob'}}})";
const SETUP: &str = r#"require('plug').setup({
    {distribution='bob/base'},
    {'team/kanban',opts={title='Alice'}},
    {'bob/base',name='tools',pin=true,cmd='Tools',opts={command='Tools', inherited=true}},
    {'bob/base',name='optional',pin=true,cmd='Optional',opts={command='Optional'}}
})"#;
const DIRECT: &str = r#"require('plug').setup({
    {distribution='alice/setup'},{distribution='bob/base'},{import='plugins'}
})"#;
const MINE: &str = r#"return {
    {'team/kanban',resolve=true,branch='main',opts={title='Personal',note='PRIVATE_OPTION'}},
    {'bob/base',name='tools',inherit=false,pin=true,cmd='Mine',opts={command='Mine'}},
    {'bob/base',name='optional',enabled=false}
}"#;
const FILE: &str = "lua/plugins/choices.lua";

// Fixed timestamps keep the commit IDs in the release report reproducible.
fn commit(repo: &Repo, name: &str, body: &str) -> String {
    let path = repo.path().join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, body).unwrap();
    repo.git(&["add", "--", name]);
    let status = Command::new("git")
        .current_dir(repo.path())
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("HOME", repo.path())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", "2026-12-27T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-12-27T00:00:00Z")
        .args(["commit", "-qm", "publish"])
        .status()
        .unwrap();
    assert!(status.success());
    repo.git(&["rev-parse", "HEAD"])
}

fn board(s: &Sources, label: &str) -> String {
    let code = r#"return {setup=function(opts)
        orb.command("Kanban",function()
            orb.ui.threads({title=opts.title.." revision LABEL",filter=function() return true end})
        end)
    end}"#;
    commit(&s.kanban, "lua/kanban.lua", &code.replace("LABEL", label))
}

fn publish(s: &Sources, bob: &str, board: &str) -> String {
    commit(
        &s.alice,
        "plug-lock.json",
        &json!({
            "version":3,"independent":["kanban"],
            "distributions":{(BOB):entry("bob/base",bob)},
            "plugins":{"kanban":entry("team/kanban",board)}
        })
        .to_string(),
    )
}

fn review(tm: &Tmux, action: &str, markers: &[&str]) -> String {
    let pane = tm.cli(action);
    tm.shows(&pane, CONFIRM);
    for marker in markers {
        tm.shows(&pane, marker);
    }
    assert!(!tm.capture(&pane).contains("PRIVATE_OPTION"));
    pane
}

fn show_board(tm: &Tmux, orb: &Orb, label: &str, count: &mut usize) {
    let pane = tm.dashboard(orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug");
    tm.shows(&pane, "On demand  kanban");
    tm.keys(&pane, &["q"]);
    tm.command(&pane, "Kanban");
    tm.shows(&pane, &format!("Personal revision {label}"));
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Plug");
    tm.shows(&pane, "Loaded  kanban");
    assert!(!tm.capture(&pane).contains("PRIVATE_OPTION"));
    *count += 1;
    if label == "C" {
        tm.keys(&pane, &["q"]);
        tm.command(&pane, "Mine");
        tm.shows(&pane, "Mine tool");
        tm.keys(&pane, &["Escape"]);
        tm.shows(&pane, "[0] default");
        tm.command(&pane, "Optional");
        tm.shows(&pane, "Unknown command :Optional");
    }
}

#[test]
fn compose_review_transfer_and_recover_an_independent_board() {
    let s = Sources::new();
    let a = board(&s, "A");
    let b = board(&s, "B");
    commit(
        &s.bob,
        "lua/base.lua",
        r#"return {setup=function(opts)
        if opts.command=='Mine' then assert(opts.inherited==nil) end
        orb.command(opts.command,function()
            orb.ui.threads({title=opts.command.." tool",filter=function()return true end})
        end)
    end}"#,
    );
    commit(&s.bob, "init.lua", BASE);
    let base = commit(
        &s.bob,
        "plug-lock.json",
        &json!({
            "version":1,"plugins":{"kanban":entry("team/kanban",&a)}
        })
        .to_string(),
    );
    commit(&s.alice, "init.lua", SETUP);
    let release = publish(&s, &base, &b);

    // Alice's tested revision travels, her independent preference stays local.
    let mut first = Orb::new();
    let tm = s.client(&first);
    let install = tm.cli(SHORTCUT);
    tm.fetch(&install, "bob/base");
    tm.fetch(&install, "team/kanban");
    tm.shows(&install, CONFIRM);
    tm.shows(&install, &a);
    tm.shows(&install, &b);
    tm.finish(&install, "y", true);
    let original = lock(&first);
    assert_eq!(original["version"], 2);
    assert!(original.get("independent").is_none());
    assert_eq!(original["plugins"]["kanban"], entry("team/kanban", &b));
    let root = plug::config(&first.dir);
    fs::write(root.join("init.lua"), DIRECT).unwrap();
    let before = s.trace();
    let error = s.run(&first, "install", false);
    for marker in [&a[..], &b, "resolve=true"] {
        assert!(error.contains(marker), "{error}");
    }
    assert_eq!(s.trace(), before);
    assert_eq!(lock(&first), original);

    fs::write(root.join(FILE), MINE).unwrap();
    tm.finish(&review(&tm, "install", &["branch:main"]), "y", true);
    for (name, expected) in [
        (
            "kanban",
            [
                "resolve=true",
                "opts.title  personal/lua/plugins/choices.lua",
            ],
        ),
        ("tools", ["inherit=false", "opts.inherited  removed"]),
        (
            "optional",
            ["Disabled", "enabled  personal/lua/plugins/choices.lua"],
        ),
    ] {
        let text = s.run(&first, &format!("explain {name}"), true);
        assert!(
            expected.iter().all(|field| text.contains(field)) && !text.contains("PRIVATE_OPTION"),
            "{text}"
        );
    }

    let c = board(&s, "C");
    let trace = s.trace().len();
    tm.finish(
        &review(&tm, "update kanban", &["independent", &c]),
        "y",
        true,
    );
    assert_eq!(&s.trace()[trace..], ["team/kanban"]);
    let mut activations = 0;
    first.start();
    let state = || (lock(&first), fs::read(approvals(&first)).unwrap());
    let saved = state();
    assert_eq!(saved.0["plugins"]["kanban"]["commit"], c);
    assert_eq!(saved.0["independent"], json!(["kanban"]));
    assert_eq!(saved.0["distributions"], original["distributions"]);
    let d = board(&s, "D");
    let revised = commit(
        &s.alice,
        "init.lua",
        &SETUP.replace("title='Alice'", "title='New'"),
    );
    for step in ["cancel", "stale", "accept"] {
        let pane = review(&tm, "sync", &["Personal override kept", &revised, &d]);
        if step == "stale" {
            let edit = format!("{MINE} -- concurrent edit");
            fs::write(root.join(FILE), &edit).unwrap();
            let text = tm.finish(&pane, "y", false);
            assert!(text.contains("stale"), "{text}");
            assert_eq!(fs::read_to_string(root.join(FILE)).unwrap(), edit);
            fs::write(root.join(FILE), MINE).unwrap();
            show_board(&tm, &first, "C", &mut activations);
        } else {
            tm.finish(
                &pane,
                if step == "cancel" { "n" } else { "y" },
                step == "accept",
            );
        }
        if step != "accept" {
            assert_eq!(state(), saved);
        }
    }
    let chosen = lock(&first);
    assert_eq!(chosen["plugins"]["kanban"]["commit"], d);
    assert_eq!(chosen["distributions"][ALICE]["commit"], revised);
    assert_eq!(chosen["independent"], json!(["kanban"]));
    show_board(&tm, &first, "D", &mut activations);

    // Move all three remotes, then transfer just Lua and the portable lock.
    let e = board(&s, "E");
    let later_base = commit(&s.bob, "init.lua", &format!("{BASE} -- later"));
    let later = publish(&s, &later_base, &b);
    let mut second = Orb::new();
    let dest = plug::config(&second.dir);
    fs::create_dir_all(dest.join("lua/plugins")).unwrap();
    for file in ["init.lua", FILE, "plug-lock.json"] {
        fs::copy(root.join(file), dest.join(file)).unwrap();
    }
    let other = s.client(&second);
    let pane = review(&other, "restore", &[&revised, &base, &d, "independent"]);
    assert!(!approvals(&second).exists());
    other.finish(&pane, "y", true);
    assert_eq!(lock(&second), chosen);
    let grants: Vec<Value> =
        serde_json::from_slice(&fs::read(approvals(&second)).unwrap()).unwrap();
    assert_eq!(grants.len(), 4);
    // The disabled optional alias retains a lock entry. Consent identifies
    // the code at a source and commit, independently of aliases.
    assert_eq!(chosen["plugins"]["optional"], chosen["plugins"]["tools"]);
    for (kind, entry) in [
        ("Git", &chosen["plugins"]["kanban"]),
        ("Git", &chosen["plugins"]["tools"]),
        ("Distribution", &chosen["distributions"][ALICE]),
        ("Distribution", &chosen["distributions"][BOB]),
    ] {
        assert!(grants.iter().any(|id| {
            id[kind]["source"] == entry["source"] && id[kind]["commit"] == entry["commit"]
        }));
    }
    second.start();
    show_board(&other, &second, "D", &mut activations);
    other.finish(
        &review(&other, "update", &[&later, &later_base, &e]),
        "y",
        true,
    );
    let advanced = lock(&second);
    assert_eq!(advanced["plugins"]["kanban"]["commit"], e);
    assert_eq!(advanced["distributions"][ALICE]["commit"], later);
    assert_eq!(advanced["distributions"][BOB]["commit"], later_base);
    assert_eq!(advanced["independent"], chosen["independent"]);
    show_board(&other, &second, "E", &mut activations);
    let requests = s.trace();
    other.finish(
        &review(&other, "rollback", &[&revised, &base, &d]),
        "y",
        true,
    );
    assert_eq!(lock(&second), chosen);
    show_board(&other, &second, "D", &mut activations);
    assert_eq!(s.trace(), requests);
    for profile in [&root, &dest] {
        assert_eq!(
            fs::read_to_string(profile.join("init.lua")).unwrap(),
            DIRECT
        );
        assert_eq!(fs::read_to_string(profile.join(FILE)).unwrap(), MINE);
    }
    let evidence = json!({
        "kanban": [a,b,c,d,e],
        "alice": [release,revised,later],
        "bob": [base,later_base],
        "fetches": requests,
        "fresh_approvals": grants,
        "deferred_activations": activations,
    });
    eprintln!("distribution-evidence {evidence}");
}
