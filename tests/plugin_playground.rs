//! Interactive playground tests use a private terminal, with no running orb.
#[allow(dead_code)]
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
use tmux::Tmux;

const KANBAN: &str = include_str!("../examples/kanban.orbmux/plugin/kanban.lua");
const DASHBOARD: &str = include_str!("../examples/dashboard.orbmux/plugin/dashboard.lua");
const LAYOUTS: &str = r#"
    orb.ui.reader("read", function(view)
        return {{text="Read " .. view.width .. " " .. view.address}, "transcript", "status"}
    end)
    orb.ui.composer("reply", function(view)
        return {rows={{text="Compose " .. view.width}, "editor", "controls"}}
    end)
"#;

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(snapshot(&path));
            files.insert(path, vec![]);
        } else {
            files.insert(path.clone(), fs::read(path).unwrap());
        }
    }
    files
}

struct Playground {
    tm: Tmux,
    orb: Orb,
    script: PathBuf,
    profile: PathBuf,
    before: BTreeMap<PathBuf, Vec<u8>>,
    daemon: TcpListener,
}

impl Playground {
    fn new(source: &str) -> Self {
        let orb = Orb::new();
        let profile = orb.dir.join("profile");
        let config = plug::config(&profile);
        let bin = profile.join("bin");
        fs::create_dir(&bin).unwrap();
        let trap = bin.join("editor");
        fs::write(
            &trap,
            "#!/bin/sh\necho \"$0\" >> \"$HOME/contacted\"\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(&trap, fs::Permissions::from_mode(0o700)).unwrap();
        for name in ["codex", "pi", "git", "vi", "provider"] {
            fs::hard_link(&trap, bin.join(name)).unwrap();
        }
        let daemon = TcpListener::bind("127.0.0.1:0").unwrap();
        daemon.set_nonblocking(true).unwrap();
        let sentinel = json!({
            "thread": "live/private",
            "listen": daemon.local_addr().unwrap(),
            "control_token": "sentinel-secret-token",
            "workspace": profile,
            "worker": [bin.join("provider")],
        });
        fs::write(config.join("orb.json"), sentinel.to_string()).unwrap();
        fs::write(config.join("init.lua"), "error('sentinel profile loaded')").unwrap();
        fs::write(
            config.join("plugin/leak.lua"),
            "error('sentinel script loaded')",
        )
        .unwrap();
        let state = profile.join("state/orbmux/plug");
        fs::create_dir_all(&state).unwrap();
        fs::write(state.join("approvals.json"), "sentinel approvals").unwrap();
        let before = snapshot(&profile);
        let tm = plug::client(&orb, &profile);
        tm.run(&["set", "default-size", "50x32"]);
        for (name, value) in [("EDITOR", &trap), ("VISUAL", &trap), ("PATH", &bin)] {
            tm.run(&["set-environment", "-g", name, value.to_str().unwrap()]);
        }
        let plugin = orb.dir.join("local/plugin");
        fs::create_dir_all(&plugin).unwrap();
        let script = plugin.join("test.lua");
        fs::write(&script, source).unwrap();
        Self {
            tm,
            orb,
            script,
            profile,
            before,
            daemon,
        }
    }

    fn start(&self, options: &[&str]) -> String {
        let mut args = vec![
            "new-window",
            "-P",
            "-F",
            "#{pane_id}",
            "-c",
            self.orb.dir.to_str().unwrap(),
            "/bin/sh",
            "-c",
            r#""$@"; echo exit=$?; exec /bin/cat"#,
            "test",
            env!("CARGO_BIN_EXE_orbmux"),
            "plug",
            "playground",
            "local",
        ];
        args.extend_from_slice(options);
        self.tm.run(&args)
    }

    fn exit(&self, pane: &str, key: &str) {
        self.tm.keys(pane, &[key]);
        self.tm.shows(pane, "exit=0");
        self.check_isolation();
    }

    fn check_isolation(&self) {
        // A nonblocking accept drains all contact attempts, including closed clients.
        assert_eq!(
            self.daemon.incoming().map_while(Result::ok).count(),
            0,
            "daemon contacted"
        );
        assert!(
            !self.profile.join("contacted").exists(),
            "unexpected external command"
        );
        assert!(snapshot(&self.profile) == self.before, "profile modified");
    }
}

#[test]
fn lua_console_uses_only_the_current_playground_and_preserves_its_reader() {
    let play = Playground::new(LAYOUTS);
    let tm = &play.tm;
    let pane = play.start(&["--reader", "read"]);
    tm.shows(&pane, "Read 50 laptop/main");
    tm.command(
        &pane,
        concat!(
            "lua local w,t=orb.context.windows(),orb.context.threads();",
            "assert(#w==1 and w[1].focused and t[1].draft==nil);",
            "n=41;print('synthetic-'..w[1].width..'-'..t[1].execution_host..'/'..t[1].thread_id)"
        ),
    );
    tm.shows(&pane, "synthetic-50-laptop/main");
    tm.command(&pane, "Lua");
    tm.shows(&pane, "Lua scratch");
    tm.keys(&pane, &["i"]);
    tm.shows(&pane, "INSERT");
    tm.run(&[
        "send-keys",
        "-t",
        &pane,
        "-l",
        "\x1b[200~print('scratch-'..(n+1))\x1b[201~",
    ]);
    tm.shows(&pane, "print('scratch-'");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    tm.keys(&pane, &["u", "C-r", "Enter"]);
    tm.shows(&pane, "scratch-42");
    tm.command(&pane, "Play reset");
    tm.shows(&pane, "Lua error");
    tm.command(&pane, "lua =('kept-'..n)");
    tm.shows(&pane, "kept-41");
    tm.command(&pane, "Lua reset");
    tm.shows(&pane, "globals and history cleared");
    tm.command(&pane, "lua =('cleared-'..tostring(n))");
    tm.shows(&pane, "cleared-nil");
    tm.command(&pane, "q");
    tm.shows(&pane, "Read 50 laptop/main");
    tm.command(&pane, "lua n=17;return 'ready-'..n");
    tm.shows(&pane, "ready-17");
    play.exit(&pane, "C-c");

    let fresh = play.start(&["--reader", "read"]);
    tm.shows(&fresh, "Read 50 laptop/main");
    tm.command(&fresh, "lua =('fresh-'..tostring(n))");
    tm.shows(&fresh, "fresh-nil");
    play.exit(&fresh, "C-c");
}

#[test]
fn inspect_and_messages_stay_inside_the_playground() {
    let play = Playground::new(
        r#"orb.command('Board', function()
      local buf = orb.buf.get_or_create('test', {text='Public board'})
      orb.keymap.set('!', function() end, {buffer=buf})
      orb.log.info('Board opened')
      orb.view.open(buf)
    end)"#,
    );
    let tm = &play.tm;
    let pane = play.start(&["--command", "Board"]);
    tm.shows(&pane, "Public board");
    tm.command(&pane, "Inspect");
    tm.shows(&pane, "plugin/test.lua:3");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Editor unavailable in playground");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Public board");
    tm.command(&pane, "Messages level=info");
    tm.shows(&pane, "Board opened");
    play.exit(&pane, "C-c");
}

#[test]
fn shrinking_the_playground_keeps_the_selected_card_and_footer() {
    let play = Playground::new(KANBAN);
    let tm = &play.tm;
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/fixtures/kanban.json");
    let pane = play.start(&["--command", "Kanban", "--fixture", fixture]);
    tm.shows(&pane, "> OAuth callback");
    tm.keys(&pane, &["l"]);
    tm.shows(&pane, "> Check release notes");
    tm.shows(&pane, "NORMAL");
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "16"]);
    tm.shows_row(&pane, "Waiting 1 Working 3 Review 2 Other 2");
    tm.shows(&pane, "NORMAL");
    tm.shows(&pane, "> Check release notes");
    tm.run(&["resize-window", "-t", &pane, "-x", "50", "-y", "12"]);
    tm.shows(&pane, "NORMAL");
    tm.shows(&pane, "> Check release notes");
    tm.keys(&pane, &["h"]);
    tm.shows(&pane, "> OAuth callback");
    play.exit(&pane, "q");
}

#[test]
fn watched_kanban_keeps_the_selected_thread_through_resize_bad_saves_and_repair() {
    let play = Playground::new(KANBAN);
    let tm = &play.tm;
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/fixtures/kanban.json");
    let pane = play.start(&["--command", "Kanban", "--fixture", fixture]);
    tm.shows(&pane, "Playground");
    tm.shows(&pane, "> OAuth callback");
    tm.keys(&pane, &["l"]);
    tm.shows(&pane, "> Check release notes");
    tm.run(&["resize-window", "-t", &pane, "-x", "120"]);
    tm.shows_row(&pane, "Waiting 1 Working 3 Review 2 Other 2");
    tm.shows(&pane, "> Check release notes");
    fs::write(&play.script, "local =").unwrap();
    tm.shows(&pane, "Reload failed");
    tm.shows(&pane, "Playground");
    tm.shows(&pane, "> Check release notes");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Build Linux packages");
    fs::write(
        &play.script,
        KANBAN.replace("local total =", "error('crashing draw') local total ="),
    )
    .unwrap();
    // This fixture opts into previews, so a callback error may contain private text.
    tm.shows(&pane, "details hidden for preview access");
    let frame = tm.capture(&pane);
    assert!(
        frame.contains("plugin/test.lua:") && !frame.contains("crashing draw"),
        "{frame}"
    );
    tm.shows(&pane, "> Build Linux packages");
    fs::write(&play.script, KANBAN.replace("Kanban  ", "Repaired  ")).unwrap();
    tm.shows(&pane, "Repaired  8");
    tm.shows(&pane, "> Build Linux packages");
    tm.shows(&pane, "Playground");
    tm.keys(&pane, &["C-r"]);
    tm.shows(&pane, "Playground reset");
    tm.shows(&pane, "> OAuth callback");
    play.exit(&pane, "q");
}

#[test]
fn dashboard_uses_synthetic_addresses_and_the_actual_terminal_width() {
    let dashboard = DASHBOARD.replace(
        "Threads    j/k move",
        r#"Threads " .. canvas.width .. "    j/k move"#,
    );
    let play = Playground::new(&dashboard);
    let tm = &play.tm;
    let pane = play.start(&["--dashboard", "home"]);
    tm.shows(&pane, "Playground");
    tm.shows(&pane, "Threads 50");
    tm.shows_row(&pane, "Build laptop/main");
    tm.keys(&pane, &["j"]);
    tm.shows_row(&pane, "> question Release devbox/main");
    tm.run(&["resize-window", "-t", &pane, "-x", "120"]);
    tm.shows(&pane, "Threads 120");
    tm.shows_row(&pane, "> question Release devbox/main");
    fs::write(&play.script, dashboard.replace("Threads ", "Dashboard ")).unwrap();
    tm.shows(&pane, "Dashboard 120");
    tm.shows_row(&pane, "> question Release devbox/main");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Preview devbox/main");
    tm.shows(&pane, "Playground");
    tm.keys(&pane, &["BSpace"]);
    tm.shows_row(&pane, "> question Release devbox/main");
    play.exit(&pane, "C-c");
}

#[test]
fn reader_and_composer_use_real_dimensions_and_simulate_external_actions_locally() {
    let play = Playground::new(LAYOUTS);
    let tm = &play.tm;
    let reader = play.start(&["--reader", "read"]);
    tm.shows(&reader, "Playground");
    tm.shows(&reader, "Read 50 laptop/main");
    tm.run(&["resize-window", "-t", &reader, "-x", "120"]);
    tm.shows(&reader, "Read 120 laptop/main");
    fs::write(&play.script, LAYOUTS.replace("Read ", "Updated reader ")).unwrap();
    tm.shows(&reader, "Updated reader 120 laptop/main");
    play.exit(&reader, "q");

    let pane = play.start(&["--composer", "reply"]);
    tm.shows(&pane, "Playground");
    tm.shows(&pane, "Compose 50");
    tm.keys(&pane, &["private text", "C-g"]);
    tm.shows(&pane, "Editor simulated");
    tm.shows(&pane, "private text edited");
    tm.run(&["resize-window", "-t", &pane, "-x", "120"]);
    tm.shows(&pane, "Compose 120");
    tm.keys(&pane, &["C-f"]);
    tm.shows(&pane, "Editor failed");
    tm.shows(&pane, "private text edited");
    tm.keys(&pane, &["C-o"]);
    tm.shows(&pane, "Provider commands unavailable");
    tm.shows(&pane, "private text edited");
    play.check_isolation();
    fs::write(&play.script, LAYOUTS.replace("Compose ", "New composer ")).unwrap();
    tm.shows(&pane, "New composer 120");
    tm.shows(&pane, "private text edited");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Submission simulated");
    play.exit(&pane, "C-c");
}

#[test]
fn drafts_do_not_survive_reset_or_a_fresh_playground() {
    let play = Playground::new(LAYOUTS);
    let tm = &play.tm;
    let pane = play.start(&["--composer", "reply"]);
    tm.shows(&pane, "Compose 50");
    tm.keys(&pane, &["old draft"]);
    tm.shows(&pane, "old draft");
    tm.keys(&pane, &["C-r"]);
    tm.shows(&pane, "Playground reset");
    assert!(!tm.capture(&pane).contains("old draft"));
    tm.keys(&pane, &["new draft"]);
    tm.shows(&pane, "new draft");
    play.exit(&pane, "C-c");
    let fresh = play.start(&["--composer", "reply"]);
    tm.shows(&fresh, "Compose 50");
    assert!(!tm.capture(&fresh).contains("new draft"));
    play.exit(&fresh, "C-c");
}

#[test]
fn chooser_and_mapping_use_only_the_requested_local_dependency() {
    let play = Playground::new(
        r#"
        local title = require("title")
        orb.command("Alpha", function() error("wrong target") end)
        orb.command("Beta", function()
            local buf = orb.buf.get_or_create("test", {text=title})
            orb.view.open(buf)
        end)
        orb.keymap.set("<prefix>B", "<cmd>Beta<cr>", {desc="second"})
        orb.ui.statusline(function() return "Line: " .. title end)
    "#,
    );
    let tm = &play.tm;
    let modules = play.orb.dir.join("lib/lua");
    fs::create_dir_all(&modules).unwrap();
    fs::write(modules.join("title.lua"), "return 'Selected dependency'").unwrap();
    let pane = play.start(&["--dependency", "lib"]);
    tm.shows(&pane, "Select an entry point");
    tm.shows(&pane, ":Alpha");
    tm.shows(&pane, ":Beta");
    tm.keys(&pane, &["j", "Enter"]);
    tm.shows(&pane, "Selected dependency");
    play.exit(&pane, "C-c");
    let pane = play.start(&["--dependency", "lib", "--key", "<prefix>B"]);
    tm.shows(&pane, "Playground");
    tm.shows(&pane, "Selected dependency");
    play.exit(&pane, "C-c");
    let pane = play.start(&["--dependency", "lib", "--statusline"]);
    tm.shows(&pane, "Playground");
    tm.shows(&pane, "Line: Selected dependency");
    play.exit(&pane, "C-c");
}

#[test]
fn chooser_survives_removing_all_targets_then_shrinking_the_menu() {
    let commands = r#"
        orb.command("Alpha", function() end)
        orb.command("Beta", function() end)
        orb.command("Gamma", function() end)
    "#;
    let play = Playground::new(commands);
    let tm = &play.tm;
    let pane = play.start(&[]);
    tm.shows(&pane, "Select an entry point");
    fs::write(&play.script, "-- still editing").unwrap();
    tm.shows(&pane, "No entry points");
    tm.keys(&pane, &["j", "k", "Enter"]);
    tm.shows(&pane, "Playground");
    fs::write(&play.script, commands).unwrap();
    tm.shows(&pane, ":Gamma");
    tm.keys(&pane, &["j", "j"]);
    tm.shows(&pane, "› :Gamma");
    fs::write(
        &play.script,
        r#"orb.command("Only", function()
          orb.view.open(orb.buf.get_or_create("only", {text="Remaining command"}))
        end)"#,
    )
    .unwrap();
    tm.shows(&pane, "› :Only");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Remaining command");
    play.exit(&pane, "C-c");
}

#[test]
fn unsupported_actions_stay_local_and_leave_the_dashboard_usable() {
    let play = Playground::new(include_str!(
        "../examples/dashboard-actions.orbmux/plugin/actions.lua"
    ));
    let tm = &play.tm;
    let pane = play.start(&["--dashboard", "sessions"]);
    tm.shows_row(&pane, "> Session Build laptop/main");
    tm.keys(&pane, &["n"]);
    tm.shows(&pane, "Action unavailable");
    tm.shows(&pane, "Playground");
    tm.keys(&pane, &["j"]);
    tm.shows_row(&pane, "> Session Release devbox/main");
    play.exit(&pane, "C-c");
}

#[test]
fn invalid_input_fails_without_falling_back_to_the_profile_or_daemon() {
    let play = Playground::new(KANBAN);
    fs::write(play.orb.dir.join("invalid.json"), "{bad json}").unwrap();
    for (args, reason) in [
        (["--fixture", "missing.json"], "missing.json"),
        (["--fixture", "invalid.json"], "invalid.json"),
        (["--command", "MissingCommand"], "MissingCommand"),
    ] {
        let pane = play.start(&args);
        play.tm.shows(&pane, "exit=");
        let frame = play.tm.run(&["capture-pane", "-p", "-J", "-t", &pane]);
        assert!(
            frame.contains(reason) && !frame.contains("exit=0") && !frame.contains("sentinel"),
            "{frame}"
        );
        play.check_isolation();
    }
}

#[test]
fn live_edits_refilter_the_open_playground_thread_list() {
    let play = Playground::new(
        r#"
        local state = {host = "laptop"}
        orb.dev.expose({state = state})
        orb.command("ByHost", function()
          orb.ui.threads({
            title = "By host",
            filter = function(thread) return thread.execution_host == state.host end,
          })
        end)
        "#,
    );
    let tm = &play.tm;
    let pane = play.start(&["--command", "ByHost"]);
    tm.shows(&pane, "laptop/main");
    tm.command(&pane, "Lua local");
    tm.shows(&pane, "Lua live · local");
    tm.command(&pane, "lua state.host='devbox'");
    tm.shows(&pane, "OK");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "devbox/main");
    assert!(!tm.capture(&pane).contains("laptop/main"));
    play.exit(&pane, "C-c");
}

#[test]
fn the_live_console_edits_only_the_playground_until_reload() {
    let example = include_str!("../examples/debug.orbmux/plugin/debug.lua");
    let play = Playground::new(example);
    let tm = &play.tm;
    let pane = play.start(&["--command", "Counter"]);
    tm.shows(&pane, "Counter 0");
    tm.command(&pane, "Lua local");
    tm.shows(&pane, "Lua live · local");
    tm.command(&pane, "lua state.count=40");
    tm.shows(&pane, "OK");
    tm.command(&pane, "lua =bump(2)");
    tm.shows(&pane, "42");
    tm.command(&pane, "lua =render()");
    tm.shows(&pane, "Counter 42");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "j add one");
    tm.shows(&pane, "Counter 42");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "Counter 43");
    tm.command(&pane, "Plug reload local");
    tm.shows(&pane, "Counter 0");
    play.exit(&pane, "C-c");
}
