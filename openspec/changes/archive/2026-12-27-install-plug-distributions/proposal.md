# ORB-84 · Install ordinary configuration repositories

Start after ORB-83. Max effort **Yes** (`ultra`).

## Why

A recipient needs the same setup the author uses, with updates isolated from personal Lua and with a chance to review every newly introduced source.

## What Changes

- Support ordered `{ distribution = "owner/repo" }` declarations and a first-install shortcut in the shell.
- Stage restricted configuration from regular Git snapshots and require consent before contacting sources introduced by downloaded Lua.
- Lock exact approved distribution revisions separately from plugins and load verified snapshots offline.

## Capabilities

### New Capabilities

- `distribution-installation` — Review and install a Git configuration without overwriting personal files.

### Modified Capabilities

None.

## Impact

Extend `src/plugins/cli.rs`, the configuration reader, Git staging, manager, store, trust records and Plug review. Keep v1 profiles usable. ORB-85 handles downloaded scripts and interface selection.

[Design](design.md) · [Requirements](specs/distribution-installation/spec.md) · [Tasks](tasks.md)
