# Native Vim editing for Orbmux

Design for review · 19 December 2026 · ORB-30 through ORB-37

**Start with a multiline edit in memory.** Paste into the middle of a sentence, change a word on the second line, undo the change and recover the original cursor position. The same Rust engine should make this possible in a private agent prompt and a plugin scratchpad.

## Decisions from the brainstorm

- Plugins define their interface, users control where it appears, and Orbmux handles terminal rendering and lifecycle.
- Use a native Rust editing engine for both the built-in agent prompt composer and editable plugin buffers. It must work without installing Neovim.
- Give authors persistent text buffers and direct drawing within their allocated terminal cells. A plugin should work in a narrow split beside an editor, with the user's theme and prefix.

ORB-30 through ORB-36 are complete. The [prompt editor spec](../../../openspec/specs/prompt-editor/spec.md) covers the working composer. The [plugin buffer spec](../../../openspec/specs/plugin-buffers/spec.md) covers shared notes and local mappings. The [canvas spec](../../../openspec/specs/plugin-canvas/spec.md) covers custom drawing around the native editor. The [placement spec](../../../openspec/specs/plugin-placement/spec.md) covers user control over where the buffer appears.

## Edit an agent prompt

Start in `:ThreadNew` or an active reply. Type normally. Press **F3** to edit that same draft in a multiline viewport in the invoking pane. Show the mode and how to return in the existing hint area. Start in Normal mode on the last typed character, or at the start of an empty line.

| Context | Key | Result |
| --- | --- | --- |
| Ordinary composer | Enter, F5, Ctrl+G | Keep today's send, park and external editor behavior |
| Native editor | `i` in Normal | Enter Insert mode |
| Native editor | Enter | Insert a newline in Insert mode or move to the next line in Normal mode |
| Native editor | Esc | Cancel a pending operation or leave Insert or Visual for Normal. In idle Normal stay in the editor |
| Native editor | F3 | Return to the ordinary composer with the edited text ready for review |
| Native editor | F5 | Leave the editor and use the existing park flow, including any host selection |

Only the ordinary composer can submit a prompt. It still owns provider and host selection, question identity and send validation. Use F3 to return before using F2 or Ctrl+G. A bracketed paste is one text edit, even if it contains newlines, a colon command or key-like text. No editor keystroke can fall through to interrupt a running turn, answer a request or accept a result.

Keep the existing tmux prefix, pane switching and zoom controls available. Changing focus or resizing preserves text, cursor, selection and undo history. Switching to tmux and back preserves the unsent text through the existing draft path. A newly started client may reopen in ordinary composition with a fresh undo history. No new daemon storage is required.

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

**ORB-33 is complete.** F3 moves the [draft](../../../src/ui/client/native.rs) into a native buffer on first use. Later visits reuse its history until ordinary typing or a saved external edit changes the text. A failed external edit preserves the draft and history. The [viewport](../../../src/ui/client/native/viewport.rs) wraps visible text by terminal cell and highlights the selection without changing the document. The [client](../../../src/ui/client.rs) routes pane navigation before editor input and leaves parking, validation and delivery with the composer.

## Plugin use

**ORB-34 is complete.** A minimal plugin can open a scratchpad with the following command. The [full example](../../../examples/scratch.orbmux/plugin/scratch.lua) also maps `t` to toggle a task.

```lua
orb.command("Scratch", function()
  local notes = orb.buf.get_or_create("notes", { editable = true })
  orb.view.open(notes)
end, { desc = "Open my notes" })
```

The [client](../../../src/ui/client/plug/buffers.rs) scopes names to one plugin and source. Its [Rust document](../../../src/editor/vim/document.rs) shares text and history while keeping each view’s cursor, selection and mode independent. Closing a view hides its buffer. Reload detaches local mappings. Users can run the plugin command to restore them or recover notes with `:Plug buffers` even after a broken reload. Notes remain in memory until explicit discard or client exit. A mapping sees the current line of its own buffer. Private prompts, their registers, history and keystrokes remain inaccessible to plugins. See the [author guide](../../plugins.md#edit-a-scratchpad).

**ORB-35 is complete.** The [Worklog example](../../../examples/worklog.orbmux/plugin/worklog.lua) uses `orb.view.open(notes, { render = render })` to draw agent counts beside the buffer or above it. The [worker](../../../src/plugins/runtime/canvas.rs) scopes each canvas to one callback and accepts bounded, plain text. The [client](../../../src/ui/client/plug/canvas.rs) resolves named highlights through the terminal theme, handles overlapping graphemes and places the native editor and cursor. A resize, close, workspace switch or reload invalidates stale drawing. Render callbacks cannot steal focus or submit work. See the [canvas guide](../../plugins.md#draw-around-a-buffer).

**ORB-36 is complete.** A user can [configure placement](../../plugins.md#choose-where-a-plugin-opens) for each plugin in `init.lua`. The client opens `orb.view.open` views in the current pane, a split below or to the right, or a pane-local popup. The [tmux tests](../../../tests/plugin_placement.rs) check that closing a temporary split restores focus and that a parked reply survives a change of placement. Direct invocation from a separate tmux editor pane remains a later integration decision.

**ORB-37.** Try the same scratchpad in two placements and use a compact, read-only agent board to exercise custom drawing. Test in real tmux at 50 and 120 columns, including a remapped prefix and an unsent reply. Document the working examples in the plugin guide, LuaLS definitions and offline help. Record remaining friction before expanding the API.

## Release checks

- In a clean client edit a new prompt and a reply, paste multiple lines, undo, resize, park and resume. Confirm no thread starts or turn is sent during editing. Return and send once through the ordinary composer.
- During a running turn press Esc twice in the editor. Verify that the agent keeps running. Outside the editor preserve the reader's existing scroll and interrupt behavior.
- Keep a private draft in one pane and plugin notes in another. Close and reopen the notes, reload the plugin and check that neither pane loses or exposes the other’s text.
- Run the existing thread, plugin and tmux integration suites. Check narrow widths, terminal control characters in pasted text, stale callbacks and client-local isolation.
