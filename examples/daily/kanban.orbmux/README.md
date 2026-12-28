# kanban.orbmux

Run `:Kanban` to see the current pane’s threads grouped by status. Waiting
shows approvals and questions. Working and Review show active turns and
submitted results. Other includes parked, finished and offline threads.

## Install from a local checkout

Save this declaration as `lua/plugins/kanban.lua` under the profile shown by
`orbmux plug health`. Set `dir` to this repository. An existing `init.lua`
needs `{ import = "plugins" }` in its Plug setup list.

```lua
return {
  { dir = "~/src/kanban.orbmux", name = "kanban" },
}
```

Run `:Plug install`, review the local source and open `:Kanban`. To place it
below your reader, add `require("plug").place({ kanban = "split" })` to your
configuration or add the entry to your existing placement table.

## Inspect a thread

- Press `h` or `l` to change lanes, skipping empty lanes. Press `j` or `k`
  to move through the cards in one lane. Below 100 columns lanes stack.
- Press `/` to filter by public name, workspace, session, provider, displayed
  status or full `host/id`. Enter applies the filter and Esc cancels it.
  Press `/`, Ctrl-U and Enter to clear it. The board groups the first 60
  matches. Narrow the filter to reach later threads.
- Enter opens the selected online thread without answering a question or
  approving a request. Backspace in reader navigation mode returns to the
  board. Press `q` there to close it. If the selection disappears, use a
  movement key to select another card.

Search uses literal text and ignores ASCII case. An optional grant with
`:Plug previews kanban` lets the filter match available user and agent
message tails. The board never displays or saves the tails. Unsent drafts
stay private.

Run `python3 tests/check.py` with `orbmux` on PATH to check the layouts,
filters and synthetic agent transitions offline.
