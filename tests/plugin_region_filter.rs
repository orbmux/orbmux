//! A live view filters its own pane without editing the document or parked reply.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

const FILTER: &str = r#"
local function matches(thread, query)
  for _, field in ipairs({thread.thread_name, thread.workspace_name,
                          thread.session_name, thread.provider or ""}) do
    if field:sub(1, #query) == query then return true end
  end
  return false
end

local function draw(canvas, threads, query)
  if query:sub(1, 1) == "!" then error("Bad input " .. query) end
  canvas:text(1, 1, "Showing [" .. query .. "]")
  local row = 2
  for index, thread in ipairs(threads) do
    assert(thread.last_user_message == nil and thread.last_agent_message == nil)
    if matches(thread, query) then
      local selected = canvas:thread(index, row, 1, canvas.width, 1)
      canvas:text(row, 1, (selected and "> " or "  ") .. thread.thread_name)
      row = row + 1
    end
  end
  if row == 2 then canvas:text(row, 1, "No matching threads") end
end

orb.command("Filtered", function()
  local buf = orb.buf.get_or_create("filtered", { editable = false, text = "Original notes" })
  orb.keymap.set("j", function(ctx)
    for i, item in ipairs(ctx.regions) do
      assert(matches(ctx.threads[item.thread], ctx.query))
      if ctx.selected == item.id then return ctx.regions[i % #ctx.regions + 1].id end
    end
    if ctx.regions[1] then return ctx.regions[1].id end
  end, { buffer = buf })
  orb.view.open(buf, { threads = true, regions = draw, filter = true })
end)
"#;

fn setup(placement: &str) -> (Orb, Tmux) {
    let mut orb = Orb::new();
    orb.start();
    fs::write(
        orb.dir.join("workspaces.json"),
        r#"{"Studio":["devbox/default"]}"#,
    )
    .unwrap();
    orb.run(&["say", "Open command session"]);
    orb.run(&[
        "park",
        "Other body",
        "--name",
        "Alpha",
        "--session",
        "devbox/default",
    ]);
    let config = plug::config(&orb.dir);
    fs::write(config.join("plugin/filter.lua"), FILTER).unwrap();
    fs::write(
        config.join("init.lua"),
        format!(r#"require("plug").place({{["filter.lua"]="{placement}"}})"#),
    )
    .unwrap();
    let tm = plug::client(&orb, &orb.dir);
    (orb, tm)
}

#[test]
fn filtering_keeps_typing_and_paste_local_and_restores_the_original_reader() {
    let (orb, tm) = setup("popup");
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    tm.command(&pane, "Filtered");
    tm.shows(&pane, "> Alpha");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> default");
    tm.keys(&pane, &["/", "jq:", "C-b", "%"]);
    tm.run(&[
        "send-keys",
        "-t",
        &pane,
        "-l",
        "\x1b[200~j:q\n\r東京\x1b[201~",
    ]);
    tm.shows(&pane, "/jq:%j:q東京");
    tm.shows(&pane, "Showing []");
    tm.shows(&pane, "> default");
    tm.keys(&pane, &["Escape"]);
    tm.shows(&pane, "/ filter");
    tm.shows(&pane, "> default");

    tm.keys(&pane, &["/Studio", "Enter"]);
    tm.shows(&pane, "Showing [Studio]");
    tm.shows(&pane, "> Alpha");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> default");
    tm.keys(&pane, &["/", "C-u", "Alpha"]);
    tm.shows(&pane, "/Alpha");
    tm.keys(&pane, &["C-c"]);
    tm.shows(&pane, "q close");
    tm.shows(&pane, "Showing [Studio]");
    tm.shows(&pane, "> default");

    tm.keys(&pane, &["/", "C-u", "none", "Enter", "Enter"]);
    tm.shows(&pane, "No matching threads");
    tm.keys(&pane, &["Enter", "/", "C-u", "Alpha", "Enter"]);
    tm.shows(&pane, "Showing [Alpha]");
    tm.shows(&pane, "> Alpha");
    assert!(!tm.capture(&pane).contains("private reply"));
    tm.keys(&pane, &["Enter"]);
    tm.shows(&pane, "Other body");
    tm.keys(&pane, &["BSpace"]);
    tm.shows(&pane, "Showing [Alpha]");
    tm.shows(&pane, "> Alpha");
    tm.keys(&pane, &["q", "i", " kept"]);
    tm.shows(&pane, "› private reply kept");
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}

#[test]
fn splits_keep_separate_filters_across_resize_and_refresh() {
    let (orb, tm) = setup("split");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "48"]);
    tm.command(&pane, "Filtered");
    tm.shows(&pane, "> Alpha");
    tm.keys(&pane, &["/Alpha", "Enter"]);
    tm.shows(&pane, "Showing [Alpha]");
    tm.command(&pane, "Filtered");
    tm.shows(&pane, "▶ Pane 3");
    tm.shows(&pane, "Showing []");
    tm.keys(&pane, &["/Studio", "Enter"]);
    tm.shows(&pane, "Showing [Studio]");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> default");
    tm.run(&["resize-window", "-t", &pane, "-x", "50"]);
    tm.shows(&pane, "Showing [Alpha]");
    tm.shows(&pane, "> Alpha");
    tm.shows(&pane, "Showing [Studio]");
    tm.shows(&pane, "> default");
    orb.run(&["rename-thread", "updated"]);
    tm.shows(&pane, "> updated");
    tm.shows(&pane, "> Alpha");
    tm.keys(&pane, &["C-b", "Up", "/", "C-u", "none", "Enter"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "No matching threads");
    tm.shows(&pane, "Showing [Studio]");
    tm.shows(&pane, "> updated");
}

#[test]
fn failed_filter_keeps_the_query_out_of_diagnostics_and_can_be_cleared() {
    let (orb, tm) = setup("current");
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Filtered");
    tm.shows(&pane, "> Alpha");
    tm.keys(&pane, &["/!private-query", "Enter"]);
    tm.shows(&pane, "Original notes");
    assert!(!tm.capture(&pane).contains("private-query"));
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "filter.lua · regions");
    assert!(!tm.capture(&pane).contains("private-query"));
    tm.keys(&pane, &["q", "/"]);
    tm.shows(&pane, "/!private-query");
    tm.keys(&pane, &["C-u", "Enter"]);
    tm.shows(&pane, "Showing []");
    tm.shows(&pane, "> Alpha");
}
