# ORB-41 · Filterable views and private excerpts

## Context

The [interactive view design](../../../../docs/superpowers/specs/2026-12-20-interactive-plugin-views-design.md) leaves matching and ordering to authors. The pane already projects public thread summaries before narrowing to one session.

## Goals / Non-Goals

Support local filtering and optional conversation search. Keep drafts and hidden data out of Lua. Leave full history, persistent grants, automation and a published board outside this change.

## Decisions

- A live view opts in with `filter = true`. The client edits a separate query and commits it on Enter. Lua receives the committed string in draw and movement callbacks. Esc cancels edits.
- The operator grants one loaded instance access using a client-owned confirmation. Installation never grants access. The worker checks the instance again when supplying a picker or live view. A revoked instance unloads. Reload cannot fall back to a VM that has seen excerpts.
- Request only address-checked, bounded excerpts for visible online rows through the existing authenticated operator route. Keep them out of discovery caches, events, normal summaries and diagnostics. Missing or older servers yield metadata only.
- Take the last eligible user prompt and ordinary agent message from trusted turn records. Clip each tail at a grapheme boundary within 256 Unicode code points. Omit ambiguous material.

## Risks / Trade-offs

A plugin can remember strings during its lifetime. Tell users before they grant access. A slow host can delay excerpts, so refresh asynchronously with bounded concurrency while metadata remains usable.
