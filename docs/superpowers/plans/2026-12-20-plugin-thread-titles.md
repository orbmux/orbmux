# ORB-38 · Plugin Thread Titles Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Keep an unsent prompt's first line out of live Lua summaries while retaining searchable public titles.

**Architecture:** The execution host records public names at creation and rename. Host discovery transmits evidence for the current name. The client projects each visible thread into one safe summary before dispatching any plugin callbacks.

**Tech Stack:** Rust 1.89, serde, Lua 5.1, tmux and OpenSpec.

**Spec:** [Interactive plugin views](../specs/2026-12-20-interactive-plugin-views-design.md#protect-the-first-line-of-a-draft) and the [archived OpenSpec change](../../../openspec/changes/archive/2026-12-20-protect-plugin-thread-titles/design.md).

## Global Constraints

- Preserve the full execution host and thread ID, workspace filtering, operator titles, F5, Ctrl+G, CLI output and the existing Lua schema.
- Keep the pinned core dependency. Use additive fields that older peers may omit. Never read a draft to guess whether a title is safe.
- Use synthetic markers, temporary configs and private tmux sockets. No new finder example.

## Review Focus

1. Replaying a placement with a different name flag must leave the original decision intact.
2. Sending edited text must keep the original private title hidden.
3. Missing metadata in a saved catalog or old host cache must yield neutral labels.
4. A cached name must never authorize a different title or the same ID on another host.
5. A user rename must remain public after restart and disappear on deletion.

## 1. Record public names · Max effort Yes (`ultra`)

**Files:** `src/catalog.rs`, `src/hosts.rs`, `src/main.rs`, `src/tmux.rs`, `src/ui/client.rs`, `src/runtime.rs`, `src/provider/commands/codex.rs`.

- [x] Add catalog tests for an explicit CLI name, a private placement retried with a public flag, legacy records, rename, restart and deletion. Check that the old title never becomes public on a status change.
- [x] Run `cargo test --locked --bin orbmux catalog::tests` and confirm missing public name tracking fails the new checks.
- [x] Add a default-private `Placement.public_name` boolean. Set it for explicit CLI names and fixed empty-thread labels. Keep the composer private for generated titles. In `Catalog`, store `public_thread_names: BTreeMap<String, String>` keyed by full address. Seed known names only for fresh records. Handle receipt retries before recording a name.
- [x] Route normal and Codex renames through one catalog operation, keeping command validation and the name update in the same transaction. Record an actual change of name. Remove the entry in `remove_members`.
- [x] Repeat the catalog checks and run `cargo test --locked --test catalog_migration --test delete_session --test codex_protocol`. Check for zero failures.

## 2. Protect Lua callbacks · Max effort Yes (`ultra`)

**Files:** `src/hosts.rs`, `src/sessions/delete.rs`, `src/ui/client/refresh.rs`, `src/ui/client.rs`, `src/ui/client/plug.rs`, `tests/plug_client.rs`, `tests/host_tree.rs`.

- [x] Park a new prompt with a unique marker in tmux. Test filter, picker and thread event input, reload, a changed draft and an explicit rename. Verify that only the built-in view shows the private title. Test stale host evidence and duplicate IDs on different hosts.
- [x] Run `cargo test --locked --test plug_client --test host_tree plugin_title`. Confirm the marker reaches Lua before the fix.
- [x] Add an optional public name map to `HostPanel` for full and summary-only discovery. Keep cache updates and deletions consistent. Match the exact current name and full address within the publishing host.
- [x] Pass verified names from `refresh::List` to `plug::summary`. Fall back to `Thread ` and up to eight ID characters. Sort plugin rows within each host using safe fields. Keep native ordering intact.
- [x] Repeat the targeted tests. Verify the same neutral label across callbacks, unchanged navigation and a public name after rename.

## 3. Verify and publish the contract · Max effort No (`default`)

**Files:** `docs/plugins.md`, `docs/lua/orb.lua`, `docs/tasks/programmable-orbmux.md`, the OpenSpec checklist and this plan.

- [x] Document title visibility and how to identify a thread when labels collide.
- [x] Run `cargo test --locked` and check for zero failures. Verify formatting on changed Rust files and inspect the scoped diff.
- [x] Check off passing tasks, run `openspec validate protect-plugin-thread-titles --strict`, archive the change, update roadmap links and run `openspec validate --all --strict`.
