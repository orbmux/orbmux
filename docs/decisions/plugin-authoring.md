# ORB-25 · What should a plugin author be able to build next?

**Recommendation — ship a Lua status line for each Orbmux pane, with a way to test it outside a live session.** At the time of this experiment, closing the picker removed the counts. [ORB-26 added the status line](../plugins.md#show-counts-while-reading) while preserving Plug, the restricted Lua environment and the existing daemon permissions.

## What worked in a clean client

The experiments used the [author guide](../plugins.md), [LuaLS definitions](../lua/orb.lua) and public CLI with a fresh config, Neovim 0.13.0 and a private tmux 3.8a server. The three examples run as personal scripts on the ORB-24 client. [Try them together](../plugins.md#try-three-plugins-in-a-temporary-config) with a temporary orb and a scripted provider.

### Find a thread and get back to a draft

**Expected** — Search visible threads, preview a match, visit it and return to the original draft without disturbing another pane.

**Observed** — [`:Find`](../../examples/finder.orbmux/plugin/finder.lua) matched `[DR` literally inside `OAuth [draft]`. The preview showed session, status and execution address. Enter opened the reader, Backspace restored the query and Esc returned to the parked draft. In a split, the preview moved below the list and the other pane kept its draft. Archiving and restoring the match updated the filtered list with the query intact.

**Gap in the library and guide** — Even plain `string.find` is absent. The guide mentioned patterns, so it was easy to expect literal search to work. A short loop over `string.sub` works with ASCII case folding. Lua needs no new thread data or navigation permissions.

### Keep working and waiting counts visible

**Expected** — Show counts immediately, keep them current as work changes and shorten the text when the pane shrinks.

**Observed** — [`:Counts`](../../examples/statusline.orbmux/plugin/statusline.lua) recomputed totals from visible online threads. Pausing the scripted provider before its approval request showed 0 working, then 1 working, then 1 waiting, all in the same picker. The preview moved from the right at 100×32 to below the rows at 40×12. It still fit at 26×9. At 16×7 the label clipped to `0 working  1`. With no matching row the preview disappeared. Lua had neither a persistent place to draw nor the width available for a shorter label.

**Runtime gap** — A `ThreadStatusChanged` listener saw zero changes when the client opened with a pending approval. Archiving that thread and restoring it changed the live panel’s waiting count from 1 to 0 to 1. The event count stayed at zero. Events also span visible panes, so replaying them into one Lua counter would mix workspaces. Use a fresh snapshot scoped to the pane.

**Implemented in ORB-26** — The client now supplies zero counts for absent statuses, clips the result to fit and applies the user’s theme. The example keeps `:Counts` for browsing individual threads.

```lua
orb.ui.statusline(function(counts, width)
  local working, waiting = counts.working, counts.waiting_for_you
  if width < 24 then return "W" .. working .. " ?" .. waiting end
  return working .. " working · " .. waiting .. " waiting"
end)
```

### Propose a pair

**Expected** — Recreate the developer and reviewer preview entirely from a personal Lua file and find where a launch would need extra authority.

**Observed** — [`:Teams`](../../examples/teams.orbmux/plugin/teams.lua) and `prefix T` produced the same screen as [`:Team`](../../examples/team.orbmux/plugin/team.lua). Orbmux filled in the session, host and provider. Enter, y, F5 and Esc left the drafts, sessions, threads, peers and turns unchanged. A disposable proposal with `launch = true` failed with `unknown field launch`.

**Deliberate runtime boundary** — Lua can propose work. A launch would need separate, explicit grants to park drafts, pair threads and send prompts. Preserve each placement receipt so a retry can recover the reviewer without duplicating the developer. Keep approvals and acceptance of a specific result with the user. See [launch permissions and recovery](../plugins.md#future-launch-permissions-and-recovery).

## What the author sees

| Check | Observation | Implication |
| --- | --- | --- |
| Neovim completion | With LuaLS 3.18.2-dev in an empty workspace, `orb.` returned only a word match. Adding [docs/lua](../lua) to the workspace library exposed all seven top-level members in the Ctrl-X Ctrl-O menu. Nested completions included both team roles, 13 provider IDs and eight statuses. | Document the [editor setup](../plugins.md#completion-in-neovim). The current namespaces are discoverable once configured. |
| Picker row completion | LuaLS suggested `workspace_name` inside the picker callback. It offered no row fields inside an inline return table. A local variable annotated with `---@type OrbPickerRow` exposed all four fields. | Give authors a typed example. |
| Sandbox mismatch | LuaLS offered `string.find` in both configurations. Calling it from the picker failed on line 15. | Completion describes more of Lua than the client permits. Document the exception and test in the actual runtime. |
| Syntax error | Removed the closing parenthesis from `function()` in `finder.lua`. At 120 columns `:Plug reload` clipped the line number. The previous `:Find` still worked. In-client `:Plug health` showed `finder.lua:11: ')' expected near '.'`. | The author can recover a load error without a restart. The shell health command cannot report this client’s reload history. |
| Callback error | The bad `string.find` call loaded successfully. Invoking `:Find` produced a clipped `thread_picker.items` error, which disappeared on closing the picker. Health showed no error. Restoring the file, reloading and running `:Find` worked in the same client. | Keep the latest callback failure available in the client. A successful reload alone cannot verify behavior. |

**Implemented in ORB-27** — [`:Plug health`](../plugins.md#debug-a-callback) now keeps the failing line available in the same client after the picker closes.

**Implemented in ORB-28** — [`orbmux plug test`](../plugins.md#test-a-local-plugin-without-a-daemon) runs the three examples against a [sample pane](../../examples/fixtures/pane.json) without starting an orb.

**Implemented in ORB-29** — [`:help`](../plugins.md#find-help-offline) searches bundled topics and examples even in a clean client. Try `:help string.find` and press **e** to read the finder.

## Priorities

Ranked by which experiment each option unlocks, the Lua it removes and the additional access it requires. The [follow-up tasks](../tasks/programmable-orbmux.md#next-milestone) cover the first four.

| Rank | Option | Effect on the examples | Additional access |
| --- | --- | --- | --- |
| 1 | A read-only status segment | Unblocks the one missing display. A formatter can replace the picker, filtering and per-row previews. | Per-pane totals and a cell budget. The client owns layout, style and input. |
| 2 | Callback diagnostics | Makes failures in all three examples inspectable without adding logging to each callback. | Client-local diagnostics. No new Lua reads. |
| 3 | Plugin tests with fixtures | Replays queries, resizes and proposals without starting a daemon or driving tmux for every edit. | Synthetic inputs in the existing sandbox. |
| 4 | Searchable `:help` | Finds allowed functions, callback inputs and working examples from the client. Saves trial and error, with no change to plugin code. | Bundled text only. |
| 5 | Consistent API names | Keep `orb.ui`, `orb.thread` and `orb.team` for their current jobs. Renaming them would change working files without shortening any example. | None. |
| 6 | Interactive `:lua` | Could probe which functions exist, but would still need a sample pane and lifecycle to test a renderer. | Requires a choice of execution context and which plugin state a prompt could inspect or mutate. |
| 7 | Launch teams from Lua | Would shorten a future launch workflow. All the requested preview behavior already works. | Cross-host creation, pairing, prompt delivery and recovery after partial failure. |

During ORB-25, both `:help` and `:lua` returned “Unknown command” in the test client. ORB-29 added offline help. Defer a Lua console, broad UI drawing primitives and agent execution until a concrete example needs those permissions. Revisit literal search if more plugins repeat the finder’s loop.
