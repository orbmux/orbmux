# Lua dashboard implementation plan

> **For agentic workers:** Follow the ORB-52 OpenSpec checklist. Use separate workers for the runtime, author workflow and terminal tests, with one client integration owner.

**Goal** — From tmux, enter a selected Lua dashboard directly and read a waiting thread without losing the filtered selection.

**Architecture** — The client window owns navigation, workspace refresh and the reader. It chooses the native list or a registered Lua factory before painting. Plug owns callback lifetimes and approval checks.

**Tech stack** — Rust 2024, Tokio, mlua, Crossterm and private tmux tests.

**Spec** — [ORB-52](../../../openspec/changes/archive/2026-12-21-mount-lua-dashboard/specs/plugin-placement/spec.md) and [design](../specs/2026-12-21-replaceable-interfaces-design.md).

## Global constraints

Keep v1 commands and keys, terminal handoff, external Ctrl+G, explicit readers, clean recovery and unconfigured launches working. A Lua root never needs a hidden list. Keep the existing Plug trust checks and public thread metadata.

## Review focus

- A pending registration must never expose the default list for a frame.
- Duplicate thread IDs require full addresses. Disconnected hosts stay inactive.
- A failed reload must leave working callbacks usable. Revocation must unload them.
- Late view replies cannot replace another pane or steal focus from an editor.
- A failed first load must offer usable recovery even when the script cannot run.

## 1. Register and select a dashboard · Max effort Yes (`ultra`)

- [x] In `src/plugins/runtime/tests.rs`, cover factory registration, approval, activation and failed reload. Run `cargo test --locked dashboard` before and after the change.
- [x] In `src/plugins/config.rs`, support `require("plug").dashboard({ plugin = "dashboard.lua", view = "home" })`. In `src/plugins/runtime.rs` and its modules, add `orb.ui.dashboard(name, factory)` returning a buffer and optional view options. Expose `Callbacks::dashboard(&self, name: &str) -> Result<buffers::Declaration>`. Reject navigation during factory execution.
- [x] Mount through `Job::Dashboard(Route)` and `Reply::Dashboard(Route, u64, Box<BufferSpec>)`. Verify that a stale generation cannot open a view and a missing approval never runs code.

## 2. Mount a root in the client · Max effort Yes (`ultra`)

- [x] Reproduce the first-frame failure with `cargo test --locked --test terminal_switch lua_dashboard_owns_the_first_frame`. Check the first rendered text and exact pane return.
- [x] Separate the optional native presenter from `ClientWindow` in `src/ui/client.rs`, `panes.rs` and `refresh.rs`. Assert that initial and repeated scoped snapshots never allocate a native list for Lua.
- [x] In `src/ui/client/plug.rs` and its submodules, keep a root alive across dialogs and reader visits. Route activation through the existing checked region path. Test offline, explicit and clean launches, split, broken startup and invalid reload.
- [x] Run `cargo test --locked --test terminal_switch --test plugin_live_regions --test plug_client`. Verify no request was answered by navigation.

## 3. Exercise the public API · Max effort No (`default`)

- [x] In `tests/plug_test.rs`, assert that `--dashboard home` resolves the fixture's bound addresses. Extend `src/plugins/cli.rs` and `src/plugins/runtime/fixture.rs` to invoke the same factory.
- [x] Publish `examples/dashboard.orbmux/plugin/dashboard.lua`, `docs/plugins.md`, `docs/lua/orb.lua` and offline help. Run the fixture and try the example in a fresh profile.
- [x] Run `cargo test --locked` and strict OpenSpec validation. Archive only ORB-52 and update the roadmap.

## Reproduce the round trip

1. Run `orbmux plug test examples/dashboard.orbmux --fixture examples/fixtures/pane.json --dashboard home`. The filtered selection is `devbox/review`, bound to the second row in the original fixture.
2. Run `python3 examples/dashboard_demo.py --dashboard`. Filter with `/linux` and Enter. Press Enter to inspect the pending approval, then Backspace to restore the filter. Quit with `q`. This uses a temporary profile.
3. Run `cargo test --locked --test terminal_switch lua_dashboard_owns_the_first_frame`. The test captures the first frame, opens the remote match, checks the pending request and verifies the exact tmux return pane.
