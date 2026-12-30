# ORB-63 · Style views and map keys

## Context

Change highlights, status lines and local keys in user configuration. Reload at two widths without changing a plugin.

## Decisions

- Resolve a user highlight against the current terminal theme with readable fallback when color is unavailable. Reuse grapheme-safe clipping and sanitized cells. Scope status callbacks to the visible window and retain existing formatter behavior.
- Apply user bindings for the specific view before plugin defaults. Preserve reserved host controls, tmux handoff, Ctrl+G, protected confirmation input and literal paste. Report conflicts with their origin. Do not send private editing keys to ordinary mapping callbacks.
- Activate a valid override set at reload. Keep the prior configuration if invalid. Preserve local document and selection state. Show resolved bindings in help.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
