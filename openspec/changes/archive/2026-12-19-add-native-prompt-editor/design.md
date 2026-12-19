# ORB-33 · Native editing in the composer

## Context

The terminal client already owns new prompts, live reader questions, host selection and handoff. The Rust editor already handles graphemes, Vim commands and bounded history.

## Goals / Non-Goals

Keep F3 optional, pane-local and safe while an agent runs. Keep ordinary typing and Ctrl+G available as before. Plugin buffers, new Vim commands and persistent editing sessions are outside this change.

## Decisions

- Bind editor state to the draft. Keep a single text owner and reuse history only while the text remains unchanged. Enter each visit in Normal mode.
- Handle prefix navigation first, then consume native keys and paste before any reader, composer or plugin action. Delegate F5 to the existing park path after leaving editing.
- Render in the pane's frame using its current dimensions. Keep visual wrapping separate from logical lines and sanitize controls only for display.
- Let the existing composer retain question identity and validate delivery. Transfer only draft text through existing client handoff paths.

## Risks / Trade-offs

- Refresh can change reader context during an edit. Exercise overlapping requests and a running turn in terminal tests.
- Wrapped lines can push the insertion point past the pane edge. Exercise exact-width endings, small dimensions, tabs and wide graphemes.
- Keeping history across composer visits risks stale undo. Test both successful changes and failed external edits.
