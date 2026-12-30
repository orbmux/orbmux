# ORB-42 · A Lua board for live threads

## Context

The [interactive view design](../../../../docs/superpowers/specs/2026-12-20-interactive-plugin-views-design.md) asks for one board built with the public API from ORB-38 through ORB-41.

## Goals / Non-Goals

Demonstrate navigation, search and safe return with ordinary terminal text. Keep placement under user control. Leave task changes, automation, desktop notifications and extra finder examples outside this trial.

## Decisions

- Group waiting, working and ready-for-review threads separately. Keep the other statuses and offline hosts visible with explicit labels. Preserve snapshot indices and identify cards by the execution host and thread ID.
- Use two-line cards. Stack groups in a narrow pane and place them side by side in a wide pane. Use the same movement rules in both layouts.
- Derive movement from the current view's regions. Keep matching and the choice of destination in Lua. Include granted excerpts in search without printing them.
- Use the existing sample pane and a separate, synthetic board fixture. Run the existing dashboard walkthrough with `--kanban` to prepare two waiting and two parked threads in a private orb. Give the client a temporary copy of the script and isolated config, state and data directories so the author can edit it in place.

## Risks / Trade-offs

Canvas calls and bytes are bounded. Limit the displayed matches, report omitted cards and let a narrower filter find them. Lua measures bytes, so leave grapheme clipping to the client. A local author exercise provides reproducible evidence, while feedback from an external author remains separate.
