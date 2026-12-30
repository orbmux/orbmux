# ORB-38 · Which names can Lua see?

## Context

The composer creates the title before the first send. A parked thread can also have an explicit CLI title. The core summary carries both kinds as plain strings. Status, current draft contents and placement receipts cannot reliably distinguish them.

## Reproduction before the fix

On 20 December 2026 a private tmux client with the existing picker reproduced the disclosure. Open `:ThreadNew`, enter the synthetic text `SYNTHETIC_38`, press F5 and run `:Find`. The plugin displayed `SYNTHETIC_38 · devbox` while the thread still had its saved draft and zero turns. After the fix the same test should show a neutral label in the picker and the original title on the built-in dashboard.

## Goals / Non-Goals

Keep the first line of unsent prompts private in all live Lua callbacks. Preserve explicitly public names, operator UI behavior, offline fixture inputs and the pinned core dependency. Conversation previews, new views and new sample plugins are separate work.

## Decisions

- Record positive evidence of a public name in the execution catalog. Missing evidence defaults to private. Mark explicit CLI placements through an optional query field. A composer supplies no such permission for generated names. Record known default labels at creation and update evidence on a deliberate change of name. Keep this atomic with the name change. Remove evidence when deleting a thread.
- Request `plugin_names=true` on parent discovery and client summary requests. Carry the public names separately in each host panel. Match the exact current name and full address. Older daemons and caches can omit the field. Plain host listings keep their existing JSON fields.
- Compare rename input with the title when the form opened. Skip unchanged input so a concurrent rename cannot turn an old prefilled title into a public name.
- Project safe summaries once before the pane sends its visible rows to the Lua worker. Use `Thread <first eight characters of thread ID>` as the fallback. Use only safe fields to order rows within each host. Continue opening threads by full address.
- Keep the dashboard, reader, CLI output, Ctrl+G, F5 and existing plugin test fixtures unchanged. No new endpoint, draft fetch or Lua permission is needed.

## Risks / Trade-offs

Users may see fewer searchable names for records created by earlier versions. An explicit rename to a new public title restores search by name. Short labels can collide, so the address remains the only identity. A client upgrade protects future callbacks and cannot erase text that plugins previously saw.
