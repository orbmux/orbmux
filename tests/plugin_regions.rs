//! Synthetic region views in the real client, each on a private tmux server.
mod common;
#[path = "common/plug.rs"]
mod plug;
#[allow(dead_code)]
#[path = "common/tmux.rs"]
mod tmux;

use common::Orb;
use std::fs;
use tmux::Tmux;

const CARDS: &str = r#"
local function draw(c)
  local stacked = c.width < 80
  local function card(id, row, col)
    local active = c:region(id, row, col, 24, 2, "Accent")
    c:text(row, col, (active and "> " or "  ") .. id)
    c:text(row + 1, col, (stacked and "stacked " or "column ") .. id)
  end

  local count = c.width < 45 and 2 or 3
  c:text(1, 1, "Working (" .. count .. ")", "Title")
  for i = 1, count do card("Working " .. i, 3 * i, 1) end
  local top, col = stacked and 12 or 1, stacked and 1 or 61
  c:text(top, col, "Review", "Title")
  for i = 1, 2 do
    card("Review " .. (stacked and 3 - i or i), top + 3 * i - 1, col)
  end

  local active = c:region("last", 65000, 65000, 12, 1)
  c:text(65000, 65000, active and "> Last row" or "  Last row")
end

orb.command("Cards", function()
  local buf = orb.buf.get_or_create("cards", { editable = false, text = "Card notes" })
  orb.keymap.set("j", function(ctx)
    local first = ctx.regions[1]
    assert(ctx.width > 0 and ctx.height > 0 and ctx.line == nil)
    assert(first.row == 3 and first.column == 1 and first.highlight == "Accent")
    assert(first.width == 24 and first.height == 2)
    if ctx.selected == nil then return first.id end
    for i, card in ipairs(ctx.regions) do
      if card.id == ctx.selected then
        local below = ctx.regions[i + 1]
        if below and below.column == card.column and below.row == card.row + 3 then
          return below.id
        end
      end
    end
  end, { buffer = buf })
  orb.keymap.set("l", function(ctx)
    for i = 1, 3 do
      if ctx.selected == "Working " .. i then return "Review " .. math.min(i, 2) end
    end
  end, { buffer = buf })
  orb.keymap.set("G", function() return "last" end, { buffer = buf })
  orb.keymap.set("g", function(ctx) return ctx.regions[1].id end, { buffer = buf })
  orb.keymap.set("!", function() return "missing" end, { buffer = buf })
  orb.view.open(buf, { regions = draw })
end)
"#;

fn setup() -> (Orb, Tmux) {
    let mut orb = Orb::new();
    orb.start();
    fs::write(plug::config(&orb.dir).join("plugin/cards.lua"), CARDS).unwrap();
    let tm = plug::client(&orb, &orb.dir);
    (orb, tm)
}

fn open(tm: &Tmux, pane: &str) {
    tm.command(pane, "Cards");
    tm.shows(pane, "> Working 1");
}

#[test]
fn lua_moves_between_columns_and_keeps_the_same_card_across_reordering_and_scroll() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "24"]);
    open(&tm, &pane);
    tm.shows_row(&pane, "Working (3) Review");
    tm.keys(&pane, &["jj"]);
    tm.shows(&pane, "> Working 3");
    tm.keys(&pane, &["l"]);
    tm.shows_row(&pane, "Working 2 > Review 2");

    // Review 2 moves ahead of Review 1 and below the visible rows.
    tm.run(&["resize-window", "-t", &pane, "-x", "50", "-y", "12"]);
    tm.shows(&pane, "stacked Review 2");
    tm.shows(&pane, "> Review 2");
    tm.keys(&pane, &["lj"]); // At the right edge, l returns nil before j moves down.
    tm.shows(&pane, "> Review 1");
    tm.shows(&pane, "stacked Review 1");
    tm.keys(&pane, &["G"]);
    tm.shows(&pane, "> Last row");
    assert!(!tm.capture(&pane).contains("Review"));
    tm.keys(&pane, &["g"]);
    tm.shows(&pane, "> Working 1");
    assert!(!tm.capture(&pane).contains("Last row"));
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "n new thread");
}

#[test]
fn losing_the_selected_card_requires_explicit_reselection() {
    let (orb, tm) = setup();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    open(&tm, &pane);
    tm.keys(&pane, &["jj"]);
    tm.shows(&pane, "> Working 3");
    tm.run(&["resize-window", "-t", &pane, "-x", "40"]);
    tm.shows(&pane, "Working (2)");
    assert!(!tm.capture(&pane).contains("> "));
    tm.run(&["resize-window", "-t", &pane, "-x", "100"]);
    tm.shows(&pane, "column Working 3");
    assert!(!tm.capture(&pane).contains("> "));
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Working 1");
}

#[test]
fn split_views_of_one_document_keep_separate_selections_and_scroll_through_focus_changes() {
    let (orb, tm) = setup();
    fs::write(
        plug::config(&orb.dir).join("init.lua"),
        r#"require("plug").place({["cards.lua"]="split"})"#,
    )
    .unwrap();
    tm.run(&["set", "-g", "prefix", "C-a"]);
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.run(&["resize-window", "-t", &pane, "-x", "120", "-y", "48"]);
    open(&tm, &pane);
    tm.shows(&pane, "▶ Pane 2");
    tm.keys(&pane, &["jj"]);
    tm.shows(&pane, "> Working 3");
    open(&tm, &pane);
    tm.shows(&pane, "▶ Pane 3");
    tm.keys(&pane, &["G"]);
    tm.shows(&pane, "> Last row");
    tm.shows(&pane, "> Working 3");
    tm.keys(&pane, &["C-a", "Up", "l"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "> Review 2");
    tm.shows(&pane, "> Last row");
    tm.keys(&pane, &["C-a", "Down"]);
    tm.shows(&pane, "▶ Pane 3");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "▶ Pane 2");
    tm.shows(&pane, "> Review 2");
    tm.command(&pane, "Plug reload");
    tm.shows(&pane, "Reloaded");
    tm.shows(&pane, "Card notes");
    tm.keys(&pane, &["q"]);
    open(&tm, &pane);
    tm.shows(&pane, "▶ Pane 2");
    tm.keys(&pane, &["l"]);
    tm.shows(&pane, "> Review 1");
    tm.keys(&pane, &["q", "n", "back in dashboard"]);
    tm.shows(&pane, "back in dashboard");
    assert!(!tm.capture(&pane).contains("Pane 2"));
    assert!(!orb.dir.join("launches").exists());
}

#[test]
fn overlapping_cards_leave_the_popup_document_and_close_key_available() {
    let (orb, tm) = setup();
    let config = plug::config(&orb.dir);
    fs::write(
        config.join("init.lua"),
        r#"require("plug").place({["broken.lua"]="popup"})"#,
    )
    .unwrap();
    fs::write(
        config.join("plugin/broken.lua"),
        r#"
        orb.command("Broken", function()
          local buf = orb.buf.get_or_create("broken", { editable = false, text = "Original notes" })
          orb.view.open(buf, { regions = function(c)
            c:region("one", 1, 1, 10, 2)
            c:region("two", 2, 1, 10, 2)
          end })
        end)
        "#,
    )
    .unwrap();
    let pane = tm.all_threads(&orb, &[]);
    tm.shows(&pane, "n new thread");
    tm.command(&pane, "Broken");
    tm.shows(&pane, "┌");
    tm.shows(&pane, "Original notes");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "broken.lua · regions");
    tm.shows(&pane, "overlapping regions");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "Original notes");
    tm.keys(&pane, &["q", "n", "popup closed"]);
    tm.shows(&pane, "popup closed");
    assert!(!tm.capture(&pane).contains('┌'));
}

#[test]
fn paste_and_edit_keys_stay_out_of_mappings_and_the_parked_reply_even_after_a_bad_move() {
    let (orb, tm) = setup();
    orb.run(&["say", "Open command session"]);
    let pane = tm.dashboard(&orb, &["--thread", "devbox/default"]);
    tm.shows(&pane, "Turn finished");
    tm.keys(&pane, &["i", "private reply", "F5"]);
    tm.shows(&pane, "Local draft");
    open(&tm, &pane);
    assert!(!tm.capture(&pane).contains("private reply"));
    tm.run(&[
        "send-keys",
        "-t",
        &pane,
        "-l",
        "\x1b[200~jlq:ThreadNew\rliteral\x1b[201~",
    ]);
    tm.keys(&pane, &["i", "x", "dd", "u", "Enter", "j"]);
    tm.shows(&pane, "> Working 2");
    tm.keys(&pane, &["!"]);
    tm.shows(&pane, "unknown region ID");
    tm.command(&pane, "Plug health");
    tm.shows(&pane, "cards.lua · region key !");
    tm.shows(&pane, "unknown region ID");
    tm.keys(&pane, &["q"]);
    tm.shows(&pane, "> Working 2");
    tm.keys(&pane, &["j"]);
    tm.shows(&pane, "> Working 3");
    tm.keys(&pane, &["q", "i", " kept"]);
    tm.shows(&pane, "› private reply kept");
    assert!(!tm.capture(&pane).contains("literal"));
    assert_eq!(orb.run(&["status"])["turns"].as_array().unwrap().len(), 1);
}
