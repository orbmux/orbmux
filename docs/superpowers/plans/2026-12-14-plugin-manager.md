# Orbmux Plug Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Publish an unchanged personal Lua command as a Git repository, install it with one line of user config and reproduce its exact revision on another machine.

**Architecture:** A Rust manager reads client configuration, resolves dependencies and publishes reviewed snapshots. One runtime per interactive client owns isolated Lua states off the terminal loop. The dashboard renders validated results, and the shell and `:Plug` share disk operations.

**Tech Stack:** Rust 1.89, Cargo, Tokio, crossterm, clap, serde, Git, [mlua with lua51 and vendored](https://github.com/mlua-rs/mlua#feature-flags), tmux.

**Spec:** [Plug, the Orbmux plugin manager](../specs/2026-12-14-plugin-manager-design.md) at `3bb0ce2`. Read both documents. The spec supplies the example Lua, field names, action table and release checks.

## Global Constraints

- Embed Lua 5.1. Expose `orb.api_version = 1`. Accept a single `plugin/*.lua` with no manifest or build step.
- Use `${XDG_CONFIG_HOME:-~/.config}/orbmux`, `${XDG_DATA_HOME:-~/.local/share}/orbmux/plug` and `${XDG_STATE_HOME:-~/.local/state}/orbmux/plug`. Never use the current checkout or daemon `-c` to discover plugins.
- Keep provider `/plugins`, reviewer HTTP routes, remote orbs, tmux configuration and `orb.json` unchanged. The user owns all Lua files.
- Keep network operations off startup. Local review governs each exact Git source and commit or canonical development path. A lockfile grants no access.
- Preserve the built-in dashboard, drafts and `orbmux --clean` recovery even if plugin code fails.
- Run tests with temporary home and XDG directories, disposable Git repositories and private tmux sockets. Keep checks independent of public repositories and user credentials.

## Review Focus

1. A developer retargets a symlink after approving a checkout. Require review of the new canonical path (task 3).
2. A delayed filter completes after a pane was closed and its index reused. Drop that result (task 4).
3. Two sources share a basename. Report both declarations and allow an explicit alias (task 2).
4. The user changes an imported file during the review. Reject the obsolete installation plan (task 6).
5. A second client has never triggered its plugin. Keep its snapshot available during cleanup (task 9).

---

## File map and execution

Use the binary crate’s existing inline `mod plugins` in `src/main.rs`. Add modules beside `src/plugins/review.rs` and leave that file alone. In the tasks, **P** means `src/plugins` and **U** means `src/ui/client`.

| Responsibility | Files |
|---|---|
| Entry, paths and declarations | `src/main.rs`, `P/cli.rs`, `P/paths.rs`, `P/config.rs`, `P/graph.rs` |
| Restricted interpreters, registration and dispatch | `P/lua.rs`, `P/runtime.rs`, `P/events.rs` |
| Review, storage and lifecycle | `P/trust.rs`, `P/git.rs`, `P/manager.rs`, `P/store.rs`, `P/leases.rs` |
| Navigation and drawing | `src/ui/client.rs`, `U/panes.rs`, `U/plug.rs`, `U/command_line.rs`, `src/ui/terminal.rs` |
| Test fixtures and end-to-end checks | `tests/common/plug.rs`, `tests/plug_cli.rs`, `tests/plug_client.rs`, `tests/plug_sharing.rs` |
| Public contract | `examples/waiting.orbmux/plugin/waiting.lua`, `docs/plugins.md`, `docs/lua/orb.lua`, `README.md` |

For each task, add the named tests first. Run the stated command twice. Require a failure for the missing behavior or interface on the first run, then a passing result with a nonzero test count. Unit tests live beside the module under `#[cfg(test)]`. Use `anyhow::Result` throughout. Stage only that task’s changes and commit with the suggested message. Preserve concurrent changes to the client and tests.

## Milestone 1 — Run the one-file plugin locally

### Task 1 — Client entry and recovery

**Files** — Modify `src/main.rs` (`Cli`, `Action`, `main`), `src/ui/client.rs` (`run`, `run_view`), `src/tmux.rs` and `src/tmux/handoff.rs` (call sites). Create `P/cli.rs`, `P/paths.rs`, `tests/common/plug.rs` and `tests/plug_cli.rs`.

**Interfaces** — `Roots::discover() -> Result<Roots>` returns config, data and state roots as `PathBuf`. `cli::run(args: PlugArgs, roots: Roots) -> Result<()>` handles `orbmux plug`. Add `clean: bool` to `run` and `run_view`. Keep errors locating user directories local to Plug so an explicit `-c` still works without a home directory.

- [x] Add `health_without_orb` and `clean_skips_config`. Assert `health` prints the temporary config root even with a malformed `-c` file, creates no orb state and ignores a checkout’s `init.lua`. Assert a clean dashboard opens with a broken personal script. Use `common::Orb` and `common/tmux.rs` with XDG variables scoped to child processes.
- [x] Run `cargo test --locked --test plug_cli`. Expect missing commands.
- [x] Dispatch `Action::Plug` before config resolution and daemon startup. Reject `--thread` for manager actions. Implement `health` path and Git availability diagnostics. Resolve paths before the native reader changes directory. Pass clean mode from the dashboard entry and default ordinary tmux entry points to false.
- [x] Repeat the CLI tests and run `cargo test --locked --test tmux_roundtrip`. Expect both suites to pass.
- [x] Commit `feat(plug): add client paths, diagnostics and clean startup`.

### Task 2 — Lua declarations and dependency order

**Files** — Modify `Cargo.toml`, `Cargo.lock`, `src/main.rs` and `P/cli.rs`. Create `P/lua.rs`, `P/config.rs` and `P/graph.rs`.

**Interfaces** — `lua::restricted() -> Result<mlua::Lua>`. `config::read(roots: &Roots) -> Result<Declarations>` captures ordered specs and the bytes and paths of all inputs including import listings. `graph::resolve(input: &Declarations) -> Graph` returns ordered nodes, dependency groups, origins and per-node diagnostics. Each node has a unique name, source, requested ref, enabled/pin flags, dependency names, triggers, options and main module.

- [x] Add `config::tests::inline_and_split_specs` and `graph::tests::aliases_and_cycles`. Compare the spec’s string, table, module and import forms. Assert stable ordering, one shared dependency, both locations on basename conflict, success after aliasing, cycle paths, blocked disabled dependencies and a working unrelated node. Reject unknown keys, conflicting refs and attempted plugin access from config.
- [x] Run `cargo test --locked --bin orbmux plugins::`. Expect missing interfaces.
- [x] Add Rust 1.89-compatible `mlua` with `lua51` and `vendored`. Refresh the lockfile with `cargo check` and inspect the dependency diff. Use source-only loads, a restricted environment, memory ceiling and instruction hook for declarations from the outset.
- [x] Implement `require("plug").setup` in the config state, with imports confined to config Lua files. Normalize every spec field in the design. Resolve with an ordered depth-first traversal and report errors in `health`. Verify results include personal scripts even without `init.lua`.
- [x] Repeat the binary tests and run `cargo test --locked --test plug_cli`. Expect both to pass.
- [x] Commit `feat(plug): resolve Lua specs and dependency groups`.

### Task 3 — Personal code, local consent and reload

**Files** — Create `P/runtime.rs`, `P/trust.rs` and `examples/waiting.orbmux/plugin/waiting.lua`. Extend `P/lua.rs` and `src/main.rs`.

**Interfaces** — `trust::approved(roots: &Roots, identity: &Identity) -> Result<bool>` and `trust::record(roots: &Roots, identities: &[Identity]) -> Result<()>` use `Identity::Local(PathBuf)` or `Identity::Git { source: String, commit: String }`. `Runtime::start(roots: Roots, clean: bool) -> Runtime`, `submit(&self, job: Job) -> Result<()>`, `poll(&mut self) -> Vec<Reply>`. Jobs cover reload, invoke and filter. Replies carry registrations, diagnostics or thread view requests. Use a generation, stable pane ID and workspace revision to route interactive replies.

- [x] Copy the design’s first Lua block verbatim into the example. In `runtime::tests::personal_reload`, load it twice and assert exactly one `Waiting` command, then introduce a syntax error and retain the working registration. In `trust::tests::retargeted_dir`, assert a new symlink destination lacks consent.
- [x] Add `runtime::tests::restricted_and_bounded`. Deny bytecode, paths outside declared roots, raw system libraries and module ambiguity. Exercise an infinite loop and excess allocation. Another plugin and the client must remain usable. Make the clean startup fixture fail if any Lua executes.
- [x] Run `cargo test --locked --bin orbmux plugins::`. Expect missing runtime support.
- [x] Implement isolated Lua states on workers with bounded channels. Begin with 16 MiB per state and a 100 ms callback deadline checked every 10,000 instructions. Bound the total filter pass too. Treat a budget failure as a failed invocation. Keep Lua functions inside their worker. See [mlua’s Lua API](https://docs.rs/mlua/latest/mlua/struct.Lua.html).
- [x] Source approved entries in the spec’s order. Resolve modules inside the owner and declared libraries. Register `orb.command`, `orb.ui.threads` and the API major. Execute `setup(opts)` once when configured. Reserve `cmd` names before loading. On the first invocation resolve dependencies, activate the owner and invoke its promised command once. Report a missing promised command. Keep deferred code dormant until then. Load personal files automatically. Require a canonical local grant for `dir`, recheck the path before loading and exclude the managed store. Clean mode bypasses both interpreters.
- [x] Stage fresh caches and registrations by connected group. Preserve the prior graph on config evaluation failure. Otherwise remove disabled and removed declarations first and swap successful groups independently.
- [x] Repeat the binary and CLI tests. Expect both to pass.
- [x] Commit `feat(plug): load and reload restricted local Lua commands`.

### Task 4 — Command line and live waiting panel

**Files** — Modify `src/ui/client.rs` (`Dashboard`, `run_view`, `refresh_list`, `open`, `key`, `frame`), `U/panes.rs` and `P/runtime.rs`. Create `U/command_line.rs`, `U/plug.rs` and `tests/plug_client.rs`.

**Interfaces** — `command_line::parse(input: &str) -> Result<Invocation>` separates Plug actions from named commands for registry lookup. `plug::summary(row: &ThreadSummary, online: bool) -> Summary` constructs `runtime::Summary` with only the spec’s Lua fields. A filter reply returns addresses from its input set. `Dashboard::apply_plugin_reply(&mut self, reply: Reply)` rejects stale routing keys.

- [x] Add `waiting_in_a_split`, `colon_and_draft` and `stale_pane_reply`. Assert only waiting rows appear, same-named threads open by execution address, workspace changes hide old rows, offline rows explain failure, Backspace restores selection and a closed pane’s response never enters its replacement. Verify a declared `cmd` activates just once. Check `:` stays literal while editing and `/plugins` still reaches the Codex fixture.
- [x] Run `cargo test --locked --test plug_client`. Expect missing command handling.
- [x] Keep one runtime in `run_view` and an independent overlay per pane. Give each new pane a stable ID. Consume replies without waiting during draw. Handle Tab, Enter and Esc in navigation mode, preserve drafts and reserve `:Plug`. Implement `:Plug reload` and `:Plug health` even with no working plugins. On reload, present new `dir` paths for explicit local trust and use task 3’s grant store. Provide the same consent step in the later install preview.
- [x] Reuse the active workspace and archive filters before making summaries. Map `WaitingForYou` to `waiting_for_you` and the other seven statuses to snake case. Deduplicate addresses, render with the dashboard helpers, recheck visibility before `Dashboard::open` and remember the return view. Reject stale filter generations and strip control characters from plugin output.
- [x] Repeat the new tests and run `cargo test --locked --test thread_client --test dashboard_rows`. Expect all to pass.
- [x] Commit `feat(plug): open live plugin panels from client commands`.

## Milestone 2 — Share and install the same file

### Task 5 — Git review without activation

**Files** — Create `P/git.rs`, `P/manager.rs`, `P/store.rs` and `tests/plug_sharing.rs`. Extend `P/cli.rs`, `tests/common/plug.rs` and `src/main.rs`.

**Interfaces** — `store::read(roots: &Roots) -> Result<Lock>` reads format 1 with a sorted map of name to source, requested ref and full commit. `manager::preview(roots: &Roots, action: manager::Action, name: Option<&str>) -> Result<Plan>` captures declarations, old lock, proposed lock, staged candidates, diffs, approvals needed and removals. `git::stage(source: &str, requested: &str, scratch: &Path) -> Result<String>` returns a verified full commit.

- [x] Add `preview_does_not_run_code` and `replacement_requires_review`. Seed a disposable Git server with the waiting example and a failing Lua entry. Use a fixture SSH command serving only the local test repository. Assert review succeeds without activation, reveals dependencies, shows exact revisions and cannot write approvals. Cover explicit fork, moved tag, changed fixed commit and local path replacement.
- [x] Run `cargo test --locked --test plug_sharing`. Expect missing review output.
- [x] Implement GitHub shorthand, HTTPS and SSH through argument-based Git commands with prompts disabled. Validate refs and redact credentials. Stage outside the active store, disable hooks and submodules, and read ordinary source files from verified Git objects. Reject absolute paths, symlink escapes and unsupported transports. Bound Git output and render the diff as plain text.
- [x] Share `check` and `install` planning between the CLI and manager. Prefer matching locks and include required dependencies. Distinguish missing, unchanged, disabled, blocked and **Replacement pending**. Print pending decisions and exit unsuccessfully without confirmation in a noninteractive shell.
- [x] Repeat sharing tests. Expect successful previews and unchanged active files.
- [x] Commit `feat(plug): preview Git revisions and local replacements`.

### Task 6 — Reviewed installation and publication

**Files** — Modify `P/manager.rs`, `P/store.rs`, `P/trust.rs`, `P/runtime.rs`, `P/cli.rs` and `tests/plug_sharing.rs`.

**Interfaces** — `manager::apply(roots: &Roots, plan: Plan) -> Result<Lock>` consumes the exact reviewed candidate set. `store::publish(roots: &Roots, previous: &Lock, next: &Lock) -> Result<()>` publishes under an exclusive writer lock. `runtime::validate(plan: &Plan) -> Result<()>` checks approved candidates in temporary states without thread data.

- [x] Add `reviewed_commit_wins`, `edited_import_aborts` and `bad_dependency_preserves_lock`. Advance the branch between preview and consent. Require the originally displayed commit. Change a nested import during another preview and expect a stale-plan error. Fail one dependency in a two-plugin batch and compare the old lock byte for byte.
- [x] Run `cargo test --locked --test plug_sharing`. Expect no successful install yet.
- [x] After local review, lock the writer and re-read declarations, imported directory listings, canonical paths and old lock. Reject drift. Verify the staged source and commit, check all Lua syntax, then validate eager registration. Include the approved `dir` path or Git identity in local state. Retry a valid subset by name after a failed batch.
- [x] Store immutable snapshots under the source identity and commit. Publish sorted `plug-lock.json` using a same-directory temporary file, file sync, atomic rename and directory sync, following `src/store.rs::write_snapshot`. Keep grants and machine paths out of the lock. Save the previous recoverable lock in state. Only remove a Git lock entry for a local replacement after consent.
- [x] Prompt once in an interactive shell for the displayed batch. On cancellation preserve disk state. Suspend pending replacements and their dependents on reload until accepted or the old declaration returns. Load only matching approved snapshots on startup without fetching.
- [x] Confirm an offline restart opens `:Waiting` and an unapproved copied lock stays inactive. Repeat sharing, client and CLI tests.
- [x] Commit `feat(plug): publish reviewed plugin revisions atomically`.

### Task 7 — Built-in Plug screen and author-to-user test

**Files** — Extend `U/plug.rs`, `U/command_line.rs`, `src/ui/client.rs`, `P/manager.rs`, `tests/plug_client.rs` and `tests/plug_sharing.rs`.

**Interfaces** — `ManagerView::frame(&self, width: usize, height: usize, theme: Theme) -> Frame` uses the client’s existing `Frame`. `ManagerView::key(&mut self, key: KeyEvent) -> Choice` emits navigation, preview, confirm, cancel, reload or close. Use task 5’s plan and task 6’s apply operation.

- [x] Add `share_unchanged_waiting` with independent author and reader XDG roots. Start from the personal script, move it into a local development repo, approve its path, edit and reload. Publish the exact example to the fixture remote. Give the reader only its README spec. Assert `:Plug install` shows the source, commit and access summary, accepts one confirmation, then exposes `:Waiting` without restart. Verify a saved draft survives the trip.
- [x] Add `manager_narrow_and_cancel`. Check the empty setup hint, selection stability, resize to 25 columns, detail wrapping, malicious control text, cancelled review and return to the original pane.
- [x] Run `cargo test --locked --test plug_client --test plug_sharing`. Expect missing screen behavior.
- [x] Render grouped rows, details, diff, help and diagnostics per the spec. Dispatch manager work off the UI loop. Show that events span visible panes and local edits run on reload. On success refresh the invoking runtime only. Keep `q` and Esc local to the overlay. Wire install, check, health and reload now. Add remaining actions with their implementations below.
- [x] Repeat the two suites. Verify the remote orb and tmux settings have no plugin changes and startup with no declarations is unchanged.
- [x] Commit `feat(plug): review and install plugins in the dashboard`.

## Milestone 3 — Reproduce, update and recover

### Task 8 — Update, restore and rollback

**Files** — Extend `P/manager.rs`, `P/store.rs`, `P/cli.rs`, `U/plug.rs` and `tests/plug_sharing.rs`.

**Interfaces** — Extend `manager::Action` with `Update`, `Restore` and `Log`. `store::previous(roots: &Roots) -> Result<Option<Lock>>` provides the rollback candidate for the existing preview path.

- [x] Add `restore_on_second_machine`, `only_tracking_plugins_advance` and `recover_failed_update`. Transfer Lua and lock only. Verify fresh consent, exact revisions despite branch movement, unchanged tag, fixed commit, disabled and pinned entries, and clear errors for a missing object or wrong source. Restore the previous working lock after a delayed activation error.
- [x] Run `cargo test --locked --test plug_sharing`. Expect missing actions.
- [x] Implement `U/u`, `R/r` and `L` plus command equivalents. Advance only eligible installed branches on update. Restore only matching locked revisions. Record redacted outcomes newest first. Show failed lazy activation, remove its unusable registrations and offer the previous lock from the log through normal review. Preserve unrelated plugins.
- [x] Repeat sharing and client tests. Require successful recovery without a newer fallback commit.
- [x] Commit `feat(plug): restore and roll back locked revisions`.

### Task 9 — Cleanup and concurrent clients

**Files** — Create `P/leases.rs`. Modify `src/main.rs`, `P/store.rs`, `P/manager.rs`, `P/runtime.rs`, `P/cli.rs`, `U/plug.rs` and `tests/plug_sharing.rs`.

**Interfaces** — `leases::hold(roots: &Roots, lock: &Lock) -> Result<Leases>` acquires shared file locks by snapshot for the lifetime of a loaded generation. `store::collect(roots: &Roots, keep: &[Lock]) -> Result<Vec<PathBuf>>` requires the store writer lock and exclusive nonblocking leases.

- [x] Add `two_writers_one_winner` and `deferred_reader_survives_clean`. Race two plans against one lock, then advance two revisions while another client retains the first snapshot unopened. Assert exactly one writer succeeds for the initial race, the old reader can still load, and only its release permits collection. Verify a symlink outside the store and all development directories survive.
- [x] Run `cargo test --locked --test plug_sharing`. Expect missing cleanup behavior.
- [x] Add `X/x` and `S` to both command paths. Show removals separately. Combine sync into one reviewed transaction. Protect current and previous snapshots and all live client references, including staged activations and deferred triggers. Acquire leases while holding the store lock, and release old leases only after successful replacement or client exit. Clean only verified, unleased store entries after publication.
- [x] Inform other clients of a newer lock without changing their active code. Simulate interruption before publication and verify restart uses the last published lock. Repeat sharing and client tests.
- [x] Commit `feat(plug): coordinate sync and cleanup across clients`.

## Milestone 4 — Compose plugins and publish the author guide

### Task 10 — Events, keys and effective help

**Files** — Create `P/events.rs`. Extend `src/main.rs`, `P/runtime.rs`, `src/ui/client.rs` (`run_view`, `help_lines`), `src/ui/terminal.rs`, `U/plug.rs` and `tests/plug_client.rs`.

**Interfaces** — `events::Tracker::observe(&mut self, panes: &[Vec<Summary>]) -> Vec<Event>` consumes only the current, filtered pane observations. Add `Job::Event(Event)` and `Job::Key(String)` to runtime dispatch. Resolve mappings against current `Settings` when `Shortcuts::press` returns `Shortcut::Unbound`.

- [x] Add `one_delivery_across_panes` and `effective_help`. Verify two panes observing one transition cause one callback. A hidden workspace contributes zero. The initial snapshot and a repeated refresh emit no status changes. Assert a custom prefix, a collision with sessions, a missing promised command, and activation via key then command each have deterministic results.
- [x] Run `cargo test --locked --test plug_client`. Expect missing triggers and help.
- [x] Implement `orb.on` for `DashboardEnter`, `ThreadEnter` and `ThreadStatusChanged`. Track current observations by execution address. Emit entry events on navigation and status transitions only between observed versions. Permit focus changes solely from user commands or mappings.
- [x] Implement `orb.keymap.set`, `<prefix>W`, `<cmd>Waiting<cr>` and the spec’s trigger lists. Load dependencies once before replaying the triggering input exactly once. Give built-ins priority, then user mappings, then the earliest plugin registration. Refresh help and both-owner conflict diagnostics on reload and tmux return.
- [x] Repeat client tests and run `cargo test --locked --test terminal_switch --test tmux_roundtrip`. Verify disabled code, old callbacks and stale help disappear on reload.
- [x] Commit `feat(plug): dispatch lazy events and prefix mappings`.

### Task 11 — Verify the public author workflow

**Files** — Create `docs/plugins.md` and `docs/lua/orb.lua`. Update `README.md`, `tests/plug_sharing.rs` and `tests/plug_client.rs`.

**Interfaces** — Exercise only the published API, `orbmux plug` and `:Plug`. Import the checked-in example as fixture data with `include_str!` so the code users copy is the code the tests run.

- [x] Add `documented_install_and_opts` and `shared_dependency_reload`. Assert the one-line README spec loads the unchanged example. Add a module, supply `opts`, and verify one setup call. Break a shared dependency, disable another plugin and edit an unrelated one. Confirm the working group survives, the disabled command disappears and the independent edit takes effect.
- [x] Run `cargo test --locked --test plug_sharing --test plug_client`. Expect missing guide examples.
- [x] Document the actual tested snippet, modular specs, optional naming and discovery conventions, local path review, update and rollback, API limits, workspace scope, `--clean`, and the distinction between `:Plug` and provider `/plugins`. Add LuaLS annotations for all five API entries and the exported summary fields. Include the optional `lua/waiting/init.lua` example.
- [x] Repeat the targeted tests, then run `cargo fmt --check`, `cargo test --locked` and `git diff --check`. Require passing checks, including the existing reviewer API, dashboard, provider and tmux suites. Inspect one narrow pane and one normal terminal through the two-user workflow from the spec.
- [x] Commit `docs(plug): publish the tested one-file author workflow`.
