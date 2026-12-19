# Programmable Orbmux

Orbmux should feel familiar to people who use Neovim inside tmux. A useful shortcut can start as a few lines of Lua in someone’s dotfiles. The author should be able to test it in a running client, share it through Git and maintain it using only the public API and documentation.

## Roadmap

| Phase | What users should be able to do | Status |
| --- | --- | --- |
| 1. Plugin management | Install, review, reload and restore extensions with [Plug](../plugins.md). | ORB-19 complete |
| 2. Programmable actions | Reach the same client action through a command, a mapping or Lua. Preview a team before starting work. | ORB-20 through ORB-24 complete |
| 3. Plugin author experience | Write, debug and test a live status line from Neovim and tmux. | [ORB-25](../decisions/plugin-authoring.md) through [ORB-29](#next-milestone) complete |
| 4. Native editing and custom interfaces | Edit prompts and plugin buffers with Vim keys. Place custom views in the terminal. | [ORB-30 through ORB-36 complete, ORB-37 next](#native-editing-and-custom-interfaces) |
| 5. Community plugins | Share compatible extensions and curated configurations that work on a second machine. | Candidate direction |

The [current Lua API](../plugins.md#client-api-v1) supports [editable buffers](../plugins.md#edit-a-scratchpad), live lists, pickers, commands, mappings, team previews and a status line that stays visible while you read a thread. Authors can [browse offline help](../plugins.md#find-help-offline) and [inspect callback failures](../plugins.md#debug-a-callback) in the client and [test plugins with sample data](../plugins.md#test-a-local-plugin-without-a-daemon) from the shell.

Effort recommendations follow the [assignment queue](../superpowers/plans/2026-12-03-parallel-agent-tasks.md#assignment-queue). **Yes** means use maximum Codex reasoning effort (`ultra` in this backlog). **No** means keep the session’s usual effort (`default`).

## Thread navigation

You’re editing code in Neovim while several agents run. Press your tmux prefix and `a` to return to Orbmux. Type `:NextWaiting` to open a pending question or approval. Repeat to visit the next one. Switch back to the same editor pane when you’re done.

The [`:Waiting` example](../../examples/waiting.orbmux/plugin/waiting.lua) opens a list. The [`:NextReview` example](../../examples/review.orbmux/plugin/review.lua) uses [`orb.thread.next`](../plugins.md#jump-to-the-next-thread) to jump directly to a submitted result.

- [x] **ORB-20 · Ship `:NextWaiting` with no configuration** — Max effort **No** (`default`)

  Depends on ORB-19. Start in the [command line](../../src/ui/client/command_line.rs) and [reader navigation](../../src/ui/client.rs). Give the Rust client one action for moving to the next thread with a given status. Use it for `:NextWaiting` with `waiting_for_you`. Show the command in Tab completion and `?` even in `--clean` mode. Leave default keybindings unchanged.

  **Done when** a list opens the first matching online thread in the pane’s workspace. From a reader, continue after the open thread in dashboard order and wrap once. Skip the current thread. With no other match, keep the current view and show a short notice. Recheck visibility and status before opening by execution host and thread ID.

  **Test** two identically named threads on different hosts, a hidden workspace, an offline host and a request resolved during navigation. Returning to the original reader restores its parked draft and scroll position. Opening a request never answers it. Cover this in [thread_client](../../tests/thread_client.rs).

- [x] **ORB-21 · Let users create their own navigation commands** — Max effort **Yes** (`ultra`)

  Depends on ORB-20. Expose `orb.thread.next({ status = … })` through the [Lua API](../../src/plugins/runtime/api.rs). A command or key callback requests the same Rust action in the invoking pane. Validate the status against [OrbStatus](../lua/orb.lua). Discard stale requests after a pane closes, changes workspace or reloads its plugins. Background callbacks cannot move focus.

  **Done when** this personal script works after `:Plug reload`, with no new Rust command for reviews.

  ```lua
  -- ~/.config/orbmux/plugin/review.lua
  orb.command("NextReview", function()
    orb.thread.next({ status = "ready_for_review" })
  end, { desc = "Open the next submitted result" })

  orb.keymap.set("<prefix>R", "<cmd>NextReview<cr>", {
    desc = "Next review",
  })
  ```

  **Test** `:NextReview` and the mapping on equivalent starting views with a remapped tmux prefix. Both open the same result once and leave it pending. Check invalid statuses, background callbacks and stale replies in [runtime tests](../../src/plugins/runtime/tests.rs) and [plug_client](../../tests/plug_client.rs). Update LuaLS definitions and the plugin guide.

- [x] **ORB-22 · Make available commands searchable** — Max effort **No** (`default`)

  Depends on ORB-20. Add [`:Commands`](../plugins.md#find-a-command) to search built-in and plugin commands by name or description. Show each command’s source and effective shortcut when available. Reuse the same command information for help, completion and execution. Preserve `:Plug` subcommands and existing plugin names. Report collisions with both owners.

  **Done when** typing `wait` finds both the built-in `:NextWaiting` and an installed `:Waiting` example. Enter runs the selected command once. Esc returns to the previous view. Listing a deferred command leaves its plugin unloaded. Reloading updates the list. Test narrow panes, a conflicting shortcut and a literal colon in a prompt in [plug_client](../../tests/plug_client.rs).

**Milestone check** — Run `cargo test --locked --bin orbmux` and `cargo test --locked --test thread_client --test plug_client --test workspace_chooser --test tmux_roundtrip`. Demonstrate the default flow with user Lua disabled, then the review shortcut in one of two splits with a draft parked in the other.

Keep this milestone inside the client. Plug continues to install and load code. The daemon continues to own agent processes and task state.

## From navigation to orchestration

- [x] **ORB-23 · Open a new thread from a command or Lua** — Max effort **No** (`default`)

  Depends on ORB-21 and ORB-22. Route `prefix c`, `:ThreadNew` and [`orb.thread.compose()`](../plugins.md#open-the-thread-composer) through the existing composer. Keep provider and host selection visible. Cancel must leave the session and its running agents unchanged. The [composer example](../../examples/compose.orbmux/plugin/compose.lua) and [tmux tests](../../tests/plug_client.rs) cover opening without sending and returning to a parked reply.

- [x] **ORB-24 · Preview a two-agent team** — Max effort **Yes** (`ultra`)

  Depends on ORB-23. The [`:Team` example](../../examples/team.orbmux/plugin/team.lua) uses [`orb.team.preview`](../plugins.md#preview-a-team) to propose a developer and reviewer pair. The preview shows the session, hosts, providers and work for both roles. [Client tests](../../tests/plug_client.rs) cover cancellation, a parked draft, missing and disconnected hosts, reconnection and an empty workspace. They verify that previewing the team creates no threads, pairs or turns.

  [Future launch permissions and recovery](../plugins.md#future-launch-permissions-and-recovery) describes how to request access, retry a failed second creation without duplicates and keep approvals and result acceptance under user control.

## Next direction

- [x] **ORB-25 · Choose the next direction for plugin authors** — Max effort **Yes** (`ultra`)

  Depends on ORB-24. The [decision note](../decisions/plugin-authoring.md) records three experiments with fresh Neovim and tmux configurations, completion, reload and error recovery. It ranks the options for authors by what they unlock, how much code they save and what access they require.

  | Experiment | Result |
  | --- | --- |
  | [finder.orbmux](../../examples/finder.orbmux/plugin/finder.lua) | Search, preview and return to a parked draft work across splits. |
  | [statusline.orbmux](../../examples/statusline.orbmux/plugin/statusline.lua) | The experiment needed a picker to show counts. ORB-26 added a persistent line in the reader. |
  | [teams.orbmux](../../examples/teams.orbmux/plugin/teams.lua) | A Lua command and mapping reproduce the ORB-24 preview. Launch remains outside the API. |

## Next milestone

**Write and test a live status line in Lua.** All four tasks in this milestone are complete.

- [x] **ORB-26 · Show working and waiting counts while reading** — Max effort **Yes** (`ultra`)

  Depends on ORB-25. [statusline.orbmux](../../examples/statusline.orbmux/plugin/statusline.lua) registers a read-only [`orb.ui.statusline`](../plugins.md#show-counts-while-reading) formatter. It receives [per-status counts](../lua/orb.lua) for visible online threads in this pane’s workspace and the available width in terminal cells. Orbmux places and styles the text inside its own pane.

  [tmux tests](../../tests/plug_client.rs) cover separate workspaces, a pending approval, an empty pane, working-to-waiting transitions, archive, reconnect, 16-column resize, wide characters, draft input and timeouts. [Pane tests](../../src/ui/client/plug/statusline.rs) cover stale replies after workspace changes, reload and pane closure.

- [x] **ORB-27 · Keep callback errors available in Plug health** — Max effort **No** (`default`)

  Depends on ORB-26. [`:Plug health`](../plugins.md#debug-a-callback) shows the plugin, callback, relative file and line, error and repeat count. Each client keeps [32 entries in memory](../../src/plugins/runtime/diagnostics.rs) and omits callback arguments and drafts.

  The [50-column tmux test](../../tests/plug_client.rs) breaks the finder’s `items` function and the status formatter, dismisses the notice and checks both failing lines. After repair and reload, both examples run, the errors clear and the parked draft survives. [Runtime tests](../../src/plugins/runtime/tests.rs) cover client isolation, repeated errors, eviction and partial reloads.

- [x] **ORB-28 · Run a plugin against sample data from the shell** — Max effort **Yes** (`ultra`)

  Depends on ORB-26 and ORB-27. [`orbmux plug test`](../plugins.md#test-a-local-plugin-without-a-daemon) runs a local plugin directory or one Lua file using the client’s [callback handling](../../src/plugins/runtime/callbacks.rs). A [JSON fixture](../../examples/fixtures/pane.json) supplies visible summaries, picker text and pane width. The runner prints rows, status text or a proposed action and stops before applying the action.

  [CLI tests](../../tests/plug_test.rs) run all three experiments without a daemon. They check a literal query across hosts, counts at two widths, a team proposal from a command and mapping, isolated loading and callback errors with file and line.

- [x] **ORB-29 · Find plugin help from the command line** — Max effort **No** (`default`)

  Depends on ORB-28. [`:help`](../plugins.md#find-help-offline) searches the public API, restricted Lua library, Neovim setup and fixture workflow. Each [topic](../../src/ui/client/plug/help/topics.rs) embeds an example from the checkout. Press **e** to read it and **Esc** to return to the same draft.

  [Client tests](../../tests/plug_client.rs) find the formatter and literal search in a clean 50-column reader, preserve the draft, leave deferred plugins unloaded and reload the event example. [Catalog tests](../../src/ui/client/plug/help.rs) check topic names against the guide and LuaLS definitions. Following the displayed instructions in clean Neovim produced all three `orb.ui` completions. The fixture commands returned `devbox/review` and `W2 ?1`, and the formatter worked after `:Plug reload`.

## Native editing and custom interfaces

**Next up is ORB-37.** Build a compact read-only agent board with the public API, try it alongside Scratch in real tmux and record what still gets in a plugin author’s way.

Use one OpenSpec change per ORB. Run `openspec list` to find active work. Write the proposal, spec, design and tasks before implementation. Check off each task as its tests pass, then validate and archive the change.

**ORB-30 is complete.** The [Rust buffer](../../src/editor/mod.rs) and [tests](../../src/editor/tests.rs) cover multiline edits, cursor placement and exact reversal. The archive contains the [proposal](../../openspec/changes/archive/2026-12-19-add-native-buffer-core/proposal.md), [design](../../openspec/changes/archive/2026-12-19-add-native-buffer-core/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-native-buffer-core/tasks.md).

**ORB-31 is complete.** The [Vim command engine](../../src/editor/vim/mod.rs) applies motions and operators to the [text buffer](../../openspec/specs/text-buffer/spec.md). The [command spec](../../openspec/specs/vim-commands/spec.md) and [tests](../../src/editor/vim/tests.rs) show how `cw`, `2d3w` and backward Visual selections work. See the [archived design](../../openspec/changes/archive/2026-12-19-add-vim-commands/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-vim-commands/tasks.md).

**ORB-32 is complete.** The [history](../../src/editor/history.rs) groups typing and operators for `u` and Ctrl+R. The [put commands](../../src/editor/vim/put.rs) preserve register shape. The [command spec](../../openspec/specs/vim-commands/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-add-vim-history-and-put/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-vim-history-and-put/tasks.md) cover counts, cursor restoration and shared views.

**ORB-33 is complete.** Press F3 in a new prompt, reply or answer to open the [native editor](../../src/ui/client/native.rs). F3 returns to review, F5 parks the draft and Ctrl+G still opens the external editor from the composer. The [prompt editor spec](../../openspec/specs/prompt-editor/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-add-native-prompt-editor/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-native-prompt-editor/tasks.md) cover history, pane navigation and safe delivery.

**ORB-34 is complete.** The [scratchpad plugin](../../examples/scratch.orbmux/plugin/scratch.lua) opens a named document with a local task toggle. Two panes share edits and undo history with independent cursors. [Real tmux tests](../../tests/plugin_buffers.rs) cover private drafts, reload and recovery via `:Plug buffers`. See the [plugin buffer spec](../../openspec/specs/plugin-buffers/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-add-plugin-buffers/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-plugin-buffers/tasks.md).

**ORB-35 is complete.** The [Worklog plugin](../../examples/worklog.orbmux/plugin/worklog.lua) draws live agent counts around editable notes. The [author guide](../plugins.md#draw-around-a-buffer) covers coordinates, named highlights and the fixture runner. See the [canvas spec](../../openspec/specs/plugin-canvas/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-add-plugin-canvas/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-plugin-canvas/tasks.md).

**ORB-36 is complete.** [Placement rules](../plugins.md#choose-where-a-plugin-opens) let users open the same plugin in the current pane, below, to the right or in a popup. The [tmux tests](../../tests/plugin_placement.rs) cover resizing, local keys, focus, zoom, drafts and recovery. See the [placement spec](../../openspec/specs/plugin-placement/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-add-plugin-placement/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-plugin-placement/tasks.md).

The [milestone design](../superpowers/specs/2026-12-19-native-editing-design.md) covers the shared Rust engine, editing a prompt safely and opening the same plugin in different placements. The following sequence is the roadmap.

| Task | First observable result | Max effort |
| --- | --- | --- |
| ORB-30 · Complete | Paste, edit and reverse multiline Unicode text in a Rust test. | **Yes** (`ultra`) |
| ORB-31 · Complete | Use Normal, Insert and characterwise Visual modes, counted motions and operators in memory. | **Yes** (`ultra`) |
| ORB-32 · Complete | Undo and redo grouped changes and put yanked text back before or after the cursor. | **Yes** (`ultra`) |
| ORB-33 · Complete | Edit new prompts and replies with Vim keys in a real terminal and return without sending. | **Yes** (`ultra`) |
| ORB-34 · Complete | Open `:Scratch` with a Lua-owned buffer and local mappings. | **Yes** (`ultra`) |
| ORB-35 · Complete | Combine text buffers and direct cell drawing with named highlights. | **Yes** (`ultra`) |
| ORB-36 · Complete | Place the same plugin in the current pane, a split or a popup through user configuration. | **Yes** (`ultra`) |
| ORB-37 | Try the scratchpad and agent board in real tmux, publish the examples and review author feedback. | **No** (`default`) |

**Long-term success** means a developer outside the Orbmux team can write, debug and publish a useful plugin from the public documentation alone, and a second user can install and run it without either person reading or modifying Orbmux’s Rust source.
