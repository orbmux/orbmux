# ORB-35 · Plugin canvas and named highlights

## Context

The client already owns the text, cursor, selection, history and viewport. The worker keeps each plugin's Lua state and callbacks. The current status formatter refreshes asynchronously when a pane changes.

## Goals / Non-Goals

Support direct cell drawing and a single native editor region in the invoking pane. Keep the editor usable during pending and failed renders. Leave user-configured placement to ORB-36 and additional example applications to ORB-37.

## Decisions

- Extend `orb.view.open(buffer, { render = function(canvas, counts) ... end })`. The callback receives online counts and dimensions, with no draft or document contents. Normal editing and local keys keep their existing routes.
- Expose one-based `canvas:text(row, column, text, highlight)` and `canvas:buffer(row, column, width, height)`. Require exactly one visible region. Reserve the last row for the mode and controls when possible. Clip on the right and bottom.
- Scope the userdata to one Lua call. Limit a frame to 256 text calls and 64 KiB of input text. Reject unknown names, invalid coordinates and navigation. Send only plain drawing data to the client.
- Use the existing terminal theme for semantic highlights. Compose whole graphemes and let the editor occupy its rectangle last. Translate the native cursor into the pane.
- Keep one outstanding request per view and cache by dimensions and status counts. Use a separate revision, panel ID, pane ID and generation. Release renderers along with local mappings on reload or close.
- Use the same callback path for fixture reports. A plain buffer retains its existing JSON shape.

## Risks / Trade-offs

- A stale or failing callback could obscure notes. Use the standard buffer viewport during layout changes and after errors. Cache failures until inputs change.
- Large or malicious drawings could block input or disturb a neighboring pane. Bound work before allocation, strip controls, and let Rust alone emit terminal styling.
- ANSI sequences do not occupy cells. Compute widths before styling and pad editor rows before combining them with the surrounding drawing.
