# Portable plugin configuration implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal** — ORB-81 should let users copy a single declaration into a fresh profile and open a board after Plug review.

**Architecture** — Choose the default directory only in the absence of the root file. Reuse the restricted configuration reader, dependency resolver and review snapshots in both CLI and client.

**Tech stack** — Rust, mlua, Lua 5.1, Git fixtures and private tmux sessions.

**Spec** — [ORB-81 scenarios](../../../openspec/changes/archive/2026-12-27-load-portable-plugin-configs/specs/portable-plugin-config/spec.md) and [Phase 9 design](../specs/2026-12-27-community-plugins-design.md).

## Global constraints

Each declaration file returns a list. Preserve existing explicit imports, `plugin/*.lua` scripts, `--clean`, review and Ctrl+G. No distribution fetching or merging in ORB-81.

## Review focus

- A dangling root symlink should fail closed.
- A directory with `init.lua` and alphabetically earlier files should evaluate each once in the established order.
- A bad copied file should identify the file without printing private Lua error text.
- A root added during review should invalidate that review.
- An update should leave the copied declaration byte-identical.

---

### Task 1 · Discovery and diagnostics · Max effort **No** (`default`)

**Files** — `src/plugins/config.rs`, `src/plugins/manager.rs` and `tests/plug_cli.rs`.

**Interface** — Preserve `config::read(roots: &Roots) -> Result<Declarations>`. Reuse `Reader::import("plugins")` with the same configuration globals and budget as an explicit import.

- [x] Add `portable_directory_matches_explicit_import` comparing raw declarations, order and review inputs. Check absent, empty, explicit and broken roots, dangling symlinks, invalid lists, cycles and escapes.
- [x] Run `cargo test --locked --bin orbmux portable_directory` and confirm the current reader misses the copied files.
- [x] Select the directory at profile read time, report safe file locations on evaluation errors and keep explicit root precedence.
- [x] Run the reader tests and `cargo test --locked --test plug_cli`. Confirm clean startup skips both scripts and declarations.

### Task 2 · Document and exercise one copied declaration · Max effort **No** (`default`)

**Files** — `examples/portable/lua/plugins/kanban.lua`, `tests/common/share.rs`, `docs/plugins.md` and `src/ui/client/plug/help/topics.rs`.

**Interface** — Read the shipped declaration from the file in the test and in `:help portable`. Use the existing `plug_sharing` fixture and `:Plug install` protocol.

- [x] Add `portable_board` coverage for a deferred board and library, interrupted review, command and prefix key, failed reload and a plugin update. Run `cargo test --locked --test plug_sharing portable_board`.
- [x] Ship the matching declaration and help. Confirm review shows both sources, the copied option takes effect and no root file is generated.
- [x] Run the [OpenSpec checklist](../../../openspec/changes/archive/2026-12-27-load-portable-plugin-configs/tasks.md) including the full suite, archive the accepted change and refresh links.
- [x] Commit only ORB-81 files after checking the diff.
