# ORB-42 · Can a plugin author choose how a Kanban board moves?

**Yes.** The [board](../../examples/kanban.orbmux/plugin/kanban.lua) uses the public Lua API to group cards, match text and choose the next card. Orbmux draws the selection, scrolls and opens the bound thread. A user can put the same board in a split by changing one placement rule.

This was an internal authoring exercise with synthetic data. We have yet to observe an independent author using the guide.

## What changed in Lua

We ran [the temporary demo](../plugins.md#navigate-the-kanban-board) in private tmux. From **macOS checks**, the second waiting card, pressing `l` skipped two empty groups and selected **Scratch thread**. Replacing `target[math.min(position, #target)]` with `target[1]`, reloading and reopening selected **OAuth callback** instead. The same client stayed open throughout.

In the [terminal tests](../../tests/plugin_kanban.rs), a mapping returning an unknown ID kept the previous selection. At 50 columns the notice cut off the explanation. `:Plug health` showed the failing key and the full error. Restoring the original Lua file, reloading and reopening restored the original movement.

## Other checks

| Trial | Result |
| --- | --- |
| Inspect [the fixture](../../examples/fixtures/kanban.json) | The first displayed card was snapshot entry 2, `devbox/review`. The next was entry 1, `laptop/review`. The addresses stayed distinct at both widths. |
| Resize and refresh | The selected card survived the change from columns to a stack. A wide glyph on the column boundary disappeared as a whole. Two splits retained their own queries. Renaming a card after scrolling moved the selection with the thread. |
| Open the remote thread | When two hosts had a thread called `main`, Enter on the waiting card opened the question on devbox. Backspace restored that card. Disconnecting devbox moved it to Other with an offline label. Enter left the local reader closed. |
| Protect the reply | A request stayed pending after a filtered reader round trip. Granting access let the board find a submitted prompt and an ordinary reply. The parked draft never matched. After revocation, Ctrl+G edited the original unsent reply. |
| Discover the API | `:help kanban` then `e` opened the bundled source in a clean client. With the [public definitions](../lua/orb.lua), LuaLS reported no warnings and offered the live canvas methods, movement context and optional excerpt fields in clean headless Neovim. |

## What still takes care

- **A search can match a field the board omits.** Searching for `default` found every card in the session named default. Using `devbox/default` selected just the intended address.
- **Text width and byte length differ.** Lua lays out terminal cells and measures strings in bytes. This example covers title overflow before painting the next column, leaving whole-glyph clipping to Orbmux. It uses the thread ID for titles above 256 bytes. The drawing budget limits this example to 60 matches. Filtering happens before that limit.
- **Offline reports stop at the initial layout.** Use the [author exercise](../plugins.md#change-horizontal-movement) for actual key presses. To repeat the automated checks, run `cargo test --locked --test plugin_kanban --test plug_test`.

The [previous trial](plugin-interfaces.md) identified the need for direct navigation from a drawing. The next useful evidence would be an independent author's attempt to change the board using only the guide and offline help.
