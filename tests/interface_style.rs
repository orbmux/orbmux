//! User overrides in isolated clients sharing the same plugin source.
mod common;
#[allow(dead_code)]
#[path = "common/native.rs"]
mod native;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;
use unicode_width::UnicodeWidthStr;

const VIEW: &str = r#"
orb.ui.statusline(function(_, width) return "Lua" .. width end)
orb.ui.dashboard("home", function()
  local b = orb.buf.get_or_create("board", {editable=false})
  orb.keymap.set("j", function() return "bottom" end, {buffer=b,desc="Last card"})
  orb.keymap.set("k", function() return "top" end, {buffer=b,desc="First card"})
  return b, {regions=function(c)
    c:text(1,1,"Board 界","Title")
    for i, name in ipairs({"top","bottom"}) do
      local active=c:region(name,i+1,1,16,1)
      c:text(i+1,1,(active and "> " or "  ")..name)
    end
  end}
end)
"#;

const LAYOUT: &str = r#"
local p = require("plug")
p.layout({keys={["<prefix>J"]="focus other"},rows={
 {name="work",plugin="board.lua",view="home"},
 {name="other",plugin="board.lua",view="home"},
}})
"#;

fn style(key: &str, label: &str, color: &str) -> String {
    format!(
        r#"{LAYOUT}
p.style({{windows={{
 work={{
   highlights={{Title="fg={color},bold",Visual="reverse"}},
   statusline={{"{label} 界 ",{{count="parked"}}, " ", {{formatter=true}}, string.rep("界",32)}},
   keys={{{key}="j", j=false}},
 }},
 other={{statusline={{"Second ",{{formatter=true}}}}}}
}}}})
"#
    )
}

fn profile(orb: &Orb, init: &str) -> Tmux {
    let dir = plug::config(&orb.dir);
    fs::write(dir.join("plugin/board.lua"), VIEW).unwrap();
    fs::write(dir.join("init.lua"), init).unwrap();
    let tm = plug::client(orb, &orb.dir);
    tm.run(&["set", "-g", "prefix", "C-a"]);
    tm
}

fn colors(tm: &Tmux, pane: &str) -> String {
    tm.run(&["capture-pane", "-p", "-e", "-t", pane])
}

#[test]
fn two_instances_keep_independent_keys_and_status_across_styles_and_widths() {
    let mut orb = Orb::new();
    orb.start();
    let tm = profile(&orb, &style("x", "First", "colour196"));
    tm.run(&["set-environment", "-gu", "NO_COLOR"]);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "First 界 1 Lua100");
    tm.shows(&pane, "Second Lua100");
    tm.shows(&pane, "x Last card");
    tm.shows(&pane, "j Last card");
    let colored = colors(&tm, &pane);
    assert_eq!(colored.matches("38;5;196").count(), 1, "{colored}");
    tm.keys(&pane, &["x"]);
    tm.shows(&pane, "> bottom");
    let dir = plug::config(&orb.dir);
    fs::write(dir.join("init.lua"), style("z", "Next", "colour45")).unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Next 界 1 Lua100");
    tm.shows(&pane, "> bottom");
    tm.keys(&pane, &["k"]);
    native::until(|| tm.capture(&pane), |f| f.matches("> top").count() == 2);
    tm.shows(&pane, "z Last card");
    tm.command(&pane, "help bindings");
    tm.shows(&pane, "z Last card");
    tm.shows(&pane, "plug.style");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Next 界");
    tm.keys(&pane, &["x", "j"]);
    tm.command(&pane, "help bindings");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Next 界");
    assert!(!tm.capture(&pane).contains("> bottom"));
    tm.keys(&pane, &["z"]);
    tm.shows(&pane, "> bottom");
    for width in ["50", "120"] {
        tm.run(&["resize-window", "-t", &pane, "-x", width, "-y", "32"]);
        tm.shows(&pane, &format!("Next 界 1 Lua{width}"));
        tm.shows(&pane, &format!("Second Lua{width}"));
        let frame = tm.capture(&pane);
        let line = frame.lines().find(|line| line.contains("Next 界")).unwrap();
        assert!(line.width() <= width.parse().unwrap(), "{frame}");
        assert_eq!(line.ends_with('…'), width == "50", "{frame}");
        assert_eq!(frame.matches("> bottom").count(), 1, "{frame}");
        assert_eq!(
            tm.run(&["display", "-p", "-t", &pane, "#{cursor_flag}"]),
            "1"
        );
    }
    tm.keys(&pane, &["C-a", "J"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.keys(&pane, &["j"]);
    native::until(|| tm.capture(&pane), |f| f.matches("> bottom").count() == 2);
    assert_eq!(
        fs::read_to_string(dir.join("plugin/board.lua")).unwrap(),
        VIEW
    );
}

#[test]
fn attachment_and_default_layouts_can_style_the_same_window_name_independently() {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    fs::write(
        dir.join("plugin/attach.lua"),
        r#"orb.on("OrbAttached", function() return {layout="inbox"} end)"#,
    )
    .unwrap();
    let tm = profile(
        &orb,
        r#"
        local p = require("plug")
        p.layout({name="work",plugin="board.lua",view="home"})
        p.attach({script="attach.lua",layouts={
          inbox={name="work",plugin="board.lua",view="home"},
        }})
        p.style({windows={
          work={keys={x="j", j=false},statusline={"Default board"}},
          ["inbox/work"]={keys={z="j", j=false},statusline={"Inbox board"}},
        }})
    "#,
    );
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Inbox board");
    tm.shows(&pane, "z Last card");
    tm.keys(&pane, &["z"]);
    tm.shows(&pane, "> bottom");
    tm.command(&pane, "Tab new ordinary");
    tm.shows(&pane, "Default board");
    tm.shows(&pane, "x Last card");
    tm.shows(&pane, "> top");
    tm.keys(&pane, &["x"]);
    tm.shows(&pane, "> bottom");
}

#[test]
fn no_color_and_rejected_overrides_keep_the_active_profile_usable() {
    let mut orb = Orb::new();
    orb.start();
    let tm = profile(&orb, &style("m", "Mono", "colour196"));
    tm.run(&["set-environment", "-g", "NO_COLOR", "1"]);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Mono 界");
    assert!(!colors(&tm, &pane).contains("38;5;196"));
    let init = plug::config(&orb.dir).join("init.lua");
    for (spec, error) in [
        ("keys={q='j'}", "reserved"),
        ("keys={x='Z'}", "unknown"),
        ("highlights={Titl='bold'}", "Titl"),
        ("highlights={Title='fg=orange'}", "orange"),
        ("statusline={{count='oops'}}", "oops"),
    ] {
        fs::write(
            &init,
            format!("{LAYOUT}p.style({{windows={{work={{{spec}}}}}}})"),
        )
        .unwrap();
        tm.command(&pane, "Plug reload");
        tm.shows(&pane, error);
        if error != "unknown" {
            tm.keys(&pane, &["q"]);
        }
        tm.shows(&pane, "Mono 界");
        tm.command(&pane, "Plug health");
        tm.shows(&pane, "plug.style");
        tm.keys(&pane, &["q"]);
        tm.shows(&pane, "Mono 界");
    }
    tm.keys(&pane, &["m"]);
    tm.shows(&pane, "> bottom");
}

#[test]
fn panel_remaps_never_capture_private_typing_paste_or_editor_input() {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    let init = dir.join("init.lua");
    fs::write(
        &init,
        r#"
        require("plug").style({
          dashboard={keys={b="n",n=false},statusline={"My dashboard"}},
          composer={statusline={"Writing"}},
          reader={statusline={"Reading"}},
        })
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    tm.run(&["set-environment", "-g", "EDITOR", "false"]);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "My dashboard");
    tm.shows(&pane, "b new session");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "b new thread");
    tm.keys(&pane, &["b", "bb"]);
    tm.shows(&pane, "New thread / default");
    tm.shows(&pane, "Writing");
    tm.run(&[
        "send-keys",
        "-t",
        &pane,
        "-l",
        "\x1b[200~bnq:Plug reload\x1b[201~",
    ]);
    tm.shows(&pane, "› bbbnq:Plug reload");
    fs::write(&init, "require('plug').style({composer={keys={b='n'}}})").unwrap();
    tm.keys(&pane, &["C-o", "Plug reload", "Enter"]);
    tm.shows(&pane, "composer");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Writing");
    tm.keys(&pane, &["C-g"]);
    tm.shows(&pane, "Your original draft was kept");
    tm.shows(&pane, "› bbbnq:Plug reload");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "b new thread");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Reading");
    tm.keys(&pane, &["i", "bbb"]);
    tm.shows(&pane, "Writing");
    tm.shows(&pane, "› bbb");
    assert_eq!(orb.run(&["status"])["turns"], serde_json::json!([]));
}

#[test]
fn remapped_dashboard_key_cannot_answer_a_protected_confirmation() {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    fs::write(
        dir.join("plugin/actions.lua"),
        include_str!("../examples/dashboard-actions.orbmux/plugin/actions.lua"),
    )
    .unwrap();
    fs::write(
        dir.join("init.lua"),
        r#"
        local p=require("plug")
        p.dashboard({plugin="actions.lua",view="sessions"})
        p.style({dashboard={keys={x="a",y="s"}}})
    "#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "> Session  default");
    tm.keys(&pane, &["x"]);
    tm.shows(&pane, "Archive session");
    tm.shows(&pane, "y confirm");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "> Session  default");
    assert_ne!(orb.run(&["session", "devbox/default"])["archived"], true);
    tm.keys(&pane, &["x"]);
    tm.shows(&pane, "y confirm");
    tm.keys(&pane, &["y"]);
    tm.shows(&pane, "No rows");
    assert_eq!(orb.run(&["session", "devbox/default"])["archived"], true);
}

#[test]
fn editable_dashboard_preserves_the_document_and_cursor_but_remaps_only_normal_mode() {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    fs::write(
        dir.join("plugin/notes.lua"),
        r#"
        orb.ui.dashboard("home", function()
          local b=orb.buf.get_or_create("notes",{text="line"})
          orb.keymap.set("t",function(v) return "Changed "..v.line end,{buffer=b,desc="Mark"})
          return b
        end)
    "#,
    )
    .unwrap();
    let configure = |key: &str| {
        fs::write(
            dir.join("init.lua"),
            format!(
                r#"
        local p=require("plug")
        p.dashboard({{plugin="notes.lua",view="home"}})
        p.style({{dashboard={{keys={{{key}="t",t=false}},statusline={{"Key {key}"}}}}}})
    "#
            ),
        )
        .unwrap()
    };
    configure("x");
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "x Mark");
    tm.keys(&pane, &["i", "xxx"]);
    tm.run(&["send-keys", "-t", &pane, "-l", "\x1b[200~xtq\x1b[201~"]);
    tm.shows(&pane, "xxxxtqline");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "NORMAL");
    let caret = || tm.run(&["display", "-p", "-t", &pane, "#{cursor_x}/#{cursor_y}"]);
    let before = caret();
    configure("v");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Key v");
    tm.shows(&pane, "xxxxtqline");
    assert_eq!(caret(), before);
    tm.keys(&pane, &["v"]);
    tm.shows(&pane, "Changed xxxxtqline");
}

#[test]
fn reader_status_counts_track_changes_without_installing_a_formatter() {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    fs::write(
        dir.join("init.lua"),
        r#"require("plug").style({reader={statusline={"Parked count ", {count="parked"}}}})"#,
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Parked count 1");
    orb.run(&[
        "park",
        "second",
        "--name",
        "Another",
        "--session",
        "devbox/default",
    ]);
    tm.shows(&pane, "Parked count 2");
}

#[test]
fn shipped_style_example_changes_the_bundled_mapping_and_help() {
    let mut orb = Orb::new();
    orb.start();
    let dir = plug::config(&orb.dir);
    fs::write(
        dir.join("init.lua"),
        include_str!("../examples/interface-style/init.lua"),
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    let pane = tm.dashboard(&orb, &[]);
    tm.shows(&pane, "Waiting 0");
    tm.shows(&pane, "b new session");
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "b new thread");
    tm.command(&pane, "help bindings");
    tm.shows(&pane, "b new · plug.style from n");
    tm.keys(&pane, &["e"]);
    tm.shows(&pane, "StatusLine");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "Waiting 0");
    fs::write(
        dir.join("init.lua"),
        r#"require("plug").style({dashboard={keys={q="n"}}})"#,
    )
    .unwrap();
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "init.lua plug.style");
    tm.shows(&pane, "dashboard");
    tm.shows(&pane, "reserved local key");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Waiting 0");
    tm.keys(&pane, &["b"]);
    tm.shows(&pane, "New thread / default");
}
