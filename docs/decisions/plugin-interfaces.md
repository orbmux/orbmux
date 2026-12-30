# ORB-37 · What can a plugin author build with buffers and a canvas?

**Scratch and AgentBoard work with the public Lua API.** They cover two different jobs. Scratch lets you edit a checklist while a reply stays parked. AgentBoard shows how many threads need attention without taking an action on them. The main gap appears when you want to select a particular thread inside a custom drawing.

These findings come from internal trials with synthetic threads, a private tmux 3.8a server and a clean Neovim 0.13.0 session. We have no external author feedback yet. [Try the examples](../plugins.md#read-the-agent-board) or run the [tmux tests](../../tests/plugin_examples.rs).

## What worked

| Trial | Result |
| --- | --- |
| Draw the [sample pane](../../examples/fixtures/pane.json) | [AgentBoard](../../examples/board.orbmux/plugin/board.lua) counted three online threads. Two were working and one was waiting. The offline builder stayed out of the total. |
| Change the layout | At 50 × 16, Waiting and Working occupied consecutive rows. At 120 × 24 they shared a row. Parking a second thread updated the live total from one to two. Edit keys and a bracketed paste left the pending request unchanged. |
| Move [Scratch](../../examples/scratch.orbmux/plugin/scratch.lua) | At 50 columns we parked a reply and checked a task in a popup. At 120 we reopened the same notes in the current pane with the board on the right. Ctrl+A then Left switched back to Scratch. Undo recovered the unchecked task. Closing both views restored the unsent reply. The tmux window still contained one pane. |
| Discover the interface | In a clean client, `:help board` then `e` showed the shipped source. With the [bundled definitions](../lua/orb.lua), LuaLS 3.18.2-dev offered the two canvas methods, both dimensions, all eight counts and the Scratch cursor fields. Both scripts had zero diagnostics. |

## Where we got stuck

**Can the board show which thread is waiting?** A trial using only the public guide, scripts and fixture runner could rename Waiting to Attention, change its highlight and compute a new total. Trying `counts.threads[1]` failed because the renderer receives counts. Opening a picker from the renderer failed because only commands and keys can change views. Adding a local key to the read-only buffer also failed. Each error identified the relevant source line.

A separate [picker command](../../examples/statusline.orbmux/plugin/statusline.lua) works today. Run this from a checkout.

```sh
orbmux plug test examples/statusline.orbmux --fixture examples/fixtures/pane.json --command Counts --query Review
```

The results distinguish `laptop/review` from `devbox/review`. The picker gives authors thread identity and selection. The board gives authors control of the layout. Switching between them costs a command and a change of view.

**How much fits?** A fixed column for the online total clipped the last letter at 24 cells and overlapped a longer title. The example now positions the total after the ASCII title and hides it if the full value cannot fit. Short panes can still hide the last status rows. The total includes those rows. Authors using wide or combining characters need to account for terminal cell width because Lua’s `#` measures bytes.

**Why was completion incomplete?** In a copy of the board without the two `---@param` lines, Ctrl-X Ctrl-O at the first `counts.` omitted `waiting_for_you`. Restoring the annotations exposed all eight fields. The [guide](../plugins.md#completion-in-neovim) now shows where to keep these types.

## Next experiment

Ask an independent author to open a waiting thread from a custom layout and return to the same selection and draft. First try the existing picker. Record whether switching views matters, what row data the author needs and which actions should remain under host control. Use that evidence to decide whether a selectable read-only view belongs in the API.
