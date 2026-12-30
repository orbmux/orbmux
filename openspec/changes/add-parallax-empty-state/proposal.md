# Parallax in empty conversations

## Why

The blank space above the first prompt can tell people they are starting a fresh conversation. Show a faint [Parallax](../../../assets/logo.svg) there, then give the space back as soon as they type.

## What Changes

- Center the Orbmux symbol above the empty new-thread prompt and in an untouched thread waiting for its first prompt. Keep the existing dashboard on launch.
- Use the Codex CLI technique of drawing Unicode Braille cells with a foreground blended 18% toward the logo color from the pane background.
- After 10 idle seconds in the focused pane, transform Parallax into Orbit. Keep the moon circling the ringed planet until focus, input or conversation state changes.
- Restore the mark when the user erases an unsent draft. Keep it out of conversations with history, saved drafts or live activity.
- Fit each pane independently. Protect the cursor, controls, notices and status line, even in narrow tmux splits.

## Capabilities

### New Capabilities

- `conversation-empty-state` — When to show Parallax, how to draw it, and how to remove it without affecting editing or history.

### Modified Capabilities

None.

## Impact

This is a client-side display change. The existing Rust frame builders and Crossterm output path own the drawing. It requires no plugin, image protocol, provider, new key binding, daemon change or stored state.

[Behavior and acceptance scenarios](specs/conversation-empty-state/spec.md) · [Terminal preview and rendering design](design.md) · [Implementation checklist](tasks.md)
