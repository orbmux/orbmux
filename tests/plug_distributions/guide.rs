use super::*;

const FILE: &str = "lua/plugins/kanban.lua";

#[test]
fn installed_guide_examples_and_types_match_without_a_checkout_or_tools() {
    let orb = Orb::new();
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        "error('PRIVATE_PROFILE')",
    )
    .unwrap();
    let export = |args: &str| {
        let out = plug::shell(&orb)
            .env("PATH", "/no-tools")
            .arg("plug")
            .args(args.split_whitespace())
            .output()
            .unwrap();
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let guide = export("distribution-guide");
    let types = export("types plug");
    let help = export("--help");
    assert_eq!(guide, include_str!("../../docs/distribution-sharing.md"));
    assert_eq!(types, include_str!("../../docs/lua/plug.lua"));
    assert_eq!(
        export("distribution-example init"),
        include_str!("../../examples/distribution/init.lua")
    );
    assert_eq!(
        export("distribution-example board"),
        include_str!("../../examples/distribution/lua/plugins/kanban.lua")
    );
    for term in [
        "distribution-guide",
        "distribution-example",
        "install-distribution",
        "explain",
        "sync",
        "follow",
        "restore",
        "rollback",
    ] {
        assert!(help.contains(term), "missing {term} in {help}");
    }
    let guide = guide.to_lowercase();
    for term in [
        FILE,
        "distribution-example",
        "install-distribution",
        "explain",
        "sync",
        "follow",
        "restore",
        "rollback",
        "credentials",
        "approvals",
    ] {
        assert!(guide.contains(term), "missing {term} in guide");
    }
    for key in [
        "distribution",
        "import",
        "cmd",
        "keys",
        "dependencies",
        "opts",
        "enabled",
        "pin",
        "inherit",
        "resolve",
        "api",
        "branch",
        "tag",
        "commit",
    ] {
        assert!(
            types.contains(&format!("---@field {key}")),
            "missing {key} in types"
        );
    }
    assert!(!orb.dir.join("state/orbmux/plug").exists());
}

fn repositories() -> Sources {
    let s = Sources::new();
    s.bob.commit(
        "lua/helper.lua",
        "return function(title) return title .. ' loaded' end",
    );
    s.kanban.commit(
        "lua/kanban.lua",
        r#"
local helper = require("helper")
return { setup = function(opts)
  orb.command("Kanban", function()
    orb.ui.threads({title=helper(opts.title), filter=function() return true end})
  end)
end }
"#,
    );
    s
}

fn install(tm: &Tmux, orb: &Orb, command: &str) {
    let bin = env!("CARGO_BIN_EXE_orbmux");
    let pane = tm.run(&[
        "new-window",
        "-P",
        "-F",
        "#{pane_id}",
        "-c",
        orb.dir.join("work").to_str().unwrap(),
        &format!("'{bin}' plug {command}; echo exit=$?; exec cat"),
    ]);
    tm.run(&["resize-window", "-t", &pane, "-x", "180", "-y", "52"]);
    if command == SHORTCUT {
        tm.fetch(&pane, "bob/base");
        tm.fetch(&pane, "team/kanban");
    }
    tm.shows(&pane, CONFIRM);
    tm.finish(&pane, "y", true);
}

#[test]
fn exported_board_alone_runs_without_the_configuration_repository() {
    let mut orb = Orb::new();
    let s = repositories();
    // Alice has no commits. Only the plugin and its library can be fetched.
    let board = s.run(&orb, "distribution-example board", true);
    let config = plug::config(&orb.dir);
    let file = config.join(FILE);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, &board).unwrap();
    let tm = s.client(&orb);
    install(&tm, &orb, "install");
    orb.start();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &["C-b", "K"]);
    tm.shows(&pane, "My board loaded");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "My board loaded");
    assert_eq!(s.trace(), ["bob/base", "team/kanban"]);
    assert_eq!(fs::read_to_string(file).unwrap(), board);
    assert!(!config.join("init.lua").exists());
}

#[test]
fn exported_distribution_resolves_a_conflict_and_keeps_personal_options() {
    let mut orb = Orb::new();
    let s = repositories();
    s.alice
        .commit(FILE, &s.run(&orb, "distribution-example board", true));
    let release = s
        .alice
        .commit("init.lua", &s.run(&orb, "distribution-example init", true));
    let tm = s.client(&orb);
    install(&tm, &orb, SHORTCUT);
    assert_eq!(
        lock(&orb)["distributions"]["https://github.com/alice/setup.git"]["commit"],
        release
    );
    let requests = s.trace();
    let mine = plug::config(&orb.dir).join("lua/plugins/mine.lua");
    fs::write(&mine, "return {'other/kanban'}").unwrap();
    let blocked = s.run(&orb, "explain kanban", true);
    assert!(
        blocked.contains("resolve=true") && blocked.contains("Unresolved"),
        "{blocked}"
    );
    let personal = "return {{'team/kanban',resolve=true,opts={title='Personal board'}}}";
    fs::write(&mine, personal).unwrap();
    orb.start();
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "[0] default");
    tm.run(&["resize-window", "-t", &pane, "-x", "140", "-y", "60"]);
    tm.command(&pane, "help distributions");
    tm.shows(&pane, "distribution-guide");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &[":help shari", "Tab", "Enter"]);
    tm.shows(&pane, "distribution-example board");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "<prefix>K");
    tm.shows(&pane, "bob/base");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "[0] default");
    tm.keys(&pane, &[":Plug ex", "Tab", "Space", "kan", "Tab", "Enter"]);
    tm.shows(&pane, "opts.title  personal/lua/plugins/mine.lua");
    tm.shows(&pane, "alice/setup/lua/plugins/kanban.lua");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "[0] default");
    tm.command(&pane, "Kanban");
    tm.shows(&pane, "Personal board loaded");
    assert_eq!(s.trace(), requests);
    assert_eq!(fs::read_to_string(mine).unwrap(), personal);
}
