# Native Vim editing for Orbmux

Implemented · 19 December 2026 · ORB-30 through ORB-37

**Start with a multiline edit in memory.** Paste into the middle of a sentence, change a word on the second line, undo the change and recover the original cursor position. The Rust engine supports these operations in plugin scratchpads.

## Decisions from the brainstorm

- Plugins define their interface, users control where it appears, and Orbmux handles terminal rendering and lifecycle.
- Use a native Rust editing engine for plugin buffers so they work without installing Neovim. Keep prompt editing in the user’s preferred external editor.
- Give authors persistent text buffers and direct drawing within their allocated terminal cells. A plugin should work in a narrow split beside an editor, with the user's theme and prefix.

ORB-30 through ORB-37 are complete. The [prompt editor spec](../../../openspec/specs/prompt-editor/spec.md) covers the working composer. The [plugin buffer spec](../../../openspec/specs/plugin-buffers/spec.md) covers shared notes and local mappings. The [canvas spec](../../../openspec/specs/plugin-canvas/spec.md) covers custom drawing around the native editor. The [placement spec](../../../openspec/specs/plugin-placement/spec.md) covers user control over where the buffer appears.

## Edit an agent prompt

In `:ThreadNew`, a reply or an answer, press **Ctrl+G** to open the current draft in the [external editor](../../../src/ui/prompt_editor.rs). Save and close it to review the result. A failed edit leaves the previous draft intact. Press Enter to send or F5 to park the draft.

The composer owns provider and host selection, question identity and send validation. Switching panes, resizing and returning from tmux preserve unsent text.

## ORB-30 · Native text buffer

**Complete · Max effort Yes** (`ultra`). The [Rust buffer](../../../src/editor/mod.rs) stores an in-memory document with a separate caret for each view. [Unit tests](../../../src/editor/tests.rs) reverse a multiline paste and two Backspaces, then check the original bytes and caret. They also cover edits that join adjacent characters into one grapheme.

The [OpenSpec requirements](../../../openspec/specs/text-buffer/spec.md) define the editing behavior. The [roadmap](../../tasks/programmable-orbmux.md#native-editing-and-custom-interfaces) tracks the later milestones. ORB-30 leaves the composer and Ctrl+G unchanged.

## How the editor fits the client

| Owner | Responsibility |
| --- | --- |
| Buffer | Text, revision and bounded undo history shared by views of that buffer |
| View | Independent caret, preferred column, visual anchor, scroll, mode and pending keys |
| Rust client | Focus, prefix handling, layout, terminal output, draft ownership and authorized actions |
| Lua plugin | Its own buffers, local mappings, view content and responses to events |

A change updates all views of a buffer. Preserve positions before the edit, shift later positions with the text and move positions inside replaced text to the end of the replacement. Snap to valid grapheme boundaries. A resize changes wrapping and scrolling without modifying the document.

**ORB-31 is complete.** The [Vim command engine](../../../src/editor/vim/mod.rs) handles Normal, Insert and characterwise Visual modes. Each view keeps its cursor, selection and pending keys. The [command spec](../../../openspec/specs/vim-commands/spec.md) covers `h j k l`, `w b e`, `0 $`, `gg G`, `i a I A o O`, `x`, `v`, counted motions and `d c y` with motions, doubled keys or selections. The unnamed register belongs to the buffer and stays private to Rust.

**ORB-32 is complete.** Each buffer shares up to 100 [undo steps](../../../src/editor/history.rs) across its views. A continuous Insert session includes its opening change or new line. Paste and put each form a separate step. Normal `u` and Ctrl+R accept counts. A fresh edit clears redo. [Put commands](../../../src/editor/vim/put.rs) use the unnamed register's characterwise or linewise shape. In Visual mode `p` captures the replaced text and `P` retains the source register. The editor remains independent of the composer.

**ORB-33 is complete.** The [viewport](../../../src/ui/client/native/viewport.rs) wraps plugin buffer text by terminal cell and highlights the selection without changing the document. The [client](../../../src/ui/client.rs) routes pane navigation before plugin buffer input and keeps private drafts in the composer.

## Plugin use

**ORB-34 is complete.** A minimal plugin can open a scratchpad with the following command. The [full example](../../../examples/scratch.orbmux/plugin/scratch.lua) also maps `t` to toggle a task.

```lua
orb.command("Scratch", function()
  local notes = orb.buf.get_or_create("notes", { editable = true })
  orb.view.open(notes)
end, { desc = "Open my notes" })
```

The [client](../../../src/ui/client/plug/buffers.rs) scopes names to one plugin and source. Its [Rust document](../../../src/editor/vim/document.rs) shares text and history while keeping each view’s cursor, selection and mode independent. Closing a view hides its buffer. Reload detaches local mappings. Users can run the plugin command to restore them or recover notes with `:Plug buffers` even after a broken reload. Notes remain in memory until explicit discard or client exit. A mapping sees the current line of its own buffer. Private drafts and their keystrokes remain inaccessible to plugins. See the [author guide](../../plugins.md#edit-a-scratchpad).

**ORB-35 is complete.** The [Worklog example](../../../examples/worklog.orbmux/plugin/worklog.lua) uses `orb.view.open(notes, { render = render })` to draw agent counts beside the buffer or above it. The [worker](../../../src/plugins/runtime/canvas.rs) scopes each canvas to one callback and accepts bounded, plain text. The [client](../../../src/ui/client/plug/canvas.rs) resolves named highlights through the terminal theme, handles overlapping graphemes and places the native editor and cursor. A resize, close, workspace switch or reload invalidates stale drawing. Render callbacks cannot steal focus or submit work. See the [canvas guide](../../plugins.md#draw-around-a-buffer).

**ORB-36 is complete.** A user can [configure placement](../../plugins.md#choose-where-a-plugin-opens) for each plugin in `init.lua`. The client opens `orb.view.open` views in the current pane, a split below or to the right, or a pane-local popup. The [tmux tests](../../../tests/plugin_placement.rs) check that closing a temporary split restores focus and that a parked reply survives a change of placement. Direct invocation from a separate tmux editor pane remains a later integration decision.

**ORB-37 is complete.** [Scratch and AgentBoard](../../plugins.md#read-the-agent-board) run together using the public Lua API. The [tmux tests](../../../tests/plugin_examples.rs) use 50 and 120 columns, a remapped prefix, two Scratch placements and an unsent reply. The [author trials](../../decisions/plugin-interfaces.md) cover LuaLS, offline help and the difference between drawing counts and selecting a thread. See the [example requirements](../../../openspec/specs/plugin-examples/spec.md).

## Release checks

- In a clean client edit a new prompt and a reply with Ctrl+G, paste multiple lines, resize, park and resume. Confirm no thread starts or turn is sent during editing. Return and send once through the ordinary composer.
- While answering a question in the external editor, let a second question arrive. Verify that the draft still targets the first question when you return.
- Keep a private draft in one pane and plugin notes in another. Close and reopen the notes, reload the plugin and check that neither pane loses or exposes the other’s text.
- Run the existing thread, plugin and tmux integration suites. Check narrow widths, terminal control characters in pasted text, stale callbacks and client-local isolation.
