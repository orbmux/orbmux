# ORB-37 · Plugin author workflows

## Context

Scratch already covers typing, mappings and history. Worklog combines counts and notes. A read-only overview tests how far authors can go with a custom layout using only the published Lua interface.

## Goals / Non-Goals

Give users a compact view of online thread states and a repeatable way to try both examples. Leave orchestration, prompt delivery, external tmux layout and new public primitives out of scope.

## Decisions

- Use a read-only native buffer for the title. Draw counts directly from the current pane's snapshot. Use one list on narrow screens and paired columns when there is room. Keep labels useful with color disabled.
- Let users place both examples in init.lua. Keep the plugin independent of layout, tmux bindings and the composer.
- Compare the same shipped scripts in the fixture runner, real tmux and embedded help. Verify LuaLS against the bundled definitions.
- Record observations as internal author trials and distinguish them from external user feedback.

## Risks / Trade-offs

A canvas receives counts, so it cannot identify individual threads. Direct authors to a picker when selection matters. A short view can clip rows, so put waiting work first and check the smallest canvas. Protect drafts and pending requests by testing against a private local test orb.
