# Programmable Orbmux

Orbmux should feel familiar to people who use Neovim inside tmux. A useful shortcut can start as a few lines of Lua in someone’s dotfiles. The author should be able to test it in a running client, share it through Git and maintain it using only the public API and documentation.

## Roadmap

| Phase | What users should be able to do | Status |
| --- | --- | --- |
| 1. Plugin management | Install, review, reload and restore extensions with [Plug](../plugins.md). | ORB-19 complete |
| 2. Programmable actions | Reach the same client action through a command, a mapping or Lua. Preview a team before starting work. | ORB-20 through ORB-24 complete |
| 3. Plugin author experience | Write, debug and test a live status line from Neovim and tmux. | [ORB-25](../decisions/plugin-authoring.md) through [ORB-29](#next-milestone) complete |
| 4. Native editing and custom interfaces | Edit plugin buffers with Vim keys. Place custom views in the terminal. | [ORB-30 through ORB-37 complete](#native-editing-and-custom-interfaces) |
| 5. Interactive plugin views | Navigate a read-only Kanban board and open a thread directly from a card. | [ORB-38 through ORB-42 complete](#interactive-plugin-views) |
| 6. Public protocol and CLI | Use the same daemon from a shell, editor or external application. | [ORB-43 through ORB-51 complete](#public-protocol-and-cli) |
| 7. Replaceable interfaces | Choose a Lua dashboard, reader and composer independently and connect views in user configuration. | [ORB-52 through ORB-64 complete](replaceable-interfaces.md) |
| 8. Plugin development and storage | Reload a Lua view in place, test it with simulated agents, debug it and share persistent data across clients. | [ORB-65–79 complete](plugin-development.md) · [ORB-80 awaits independent trial](../decisions/plugin-author-trial.md) |
| 9. Community plugins and distributions | Copy one plugin declaration or combine complete Git configurations. Keep personal Lua overrides through updates and restore exact versions elsewhere. | [ORB-81 complete](../plugins.md#install-from-one-copied-lua-file) · [ORB-82 resolver complete](../plugins.md#how-plug-combines-settings) · [ORB-83 selection complete](../plugins.md#resolve-plugin-source-and-version-conflicts) · [ORB-84 install complete](../plugins.md#install-a-git-configuration) · [ORB-85 interfaces complete](../plugins.md#combine-interfaces-from-distributions) · [ORB-86 inspection complete](../plugins.md#explain-plugin-settings) · [ORB-87 review complete](../plugins.md#review-distribution-updates) · [ORB-88 tracking complete](../plugins.md#update-one-plugin-independently) · [ORB-89 recovery complete](../plugins.md#recover-a-complete-selection) · [ORB-90 guide complete](../distribution-sharing.md) · [ORB-91 acceptance complete](../decisions/distribution-workflow.md) · [Design](../superpowers/specs/2026-12-27-community-plugins-design.md) |
| 10. Daily Lua workspace | Install a ready-to-use dashboard, search threads, browse Kanban and optionally return after a Wayland alert. | [ORB-92 through ORB-98 complete · v0.0.1 candidate](daily-workspace.md) |
| 11. Client sessions | Save named layouts and choose independent or synchronized navigation. | [Deferred beyond v0.0.1](../superpowers/specs/2026-12-28-daily-workspace-design.md#deferred-beyond-v001) |
| 12. Remote collaboration | Join a remote workspace with its plugins and host-enforced permissions. | [Deferred beyond v0.0.1](../superpowers/specs/2026-12-28-daily-workspace-design.md#deferred-beyond-v001) |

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

**Milestone complete.** [Try Scratch beside AgentBoard](../plugins.md#read-the-agent-board) or read the [author trials](../decisions/plugin-interfaces.md). The next milestone brings thread selection directly into custom views.

Use one OpenSpec change per ORB. Run `openspec list` to find active work. Write the proposal, spec, design and tasks before implementation. Check off each task as its tests pass, then validate and archive the change.

**ORB-30 is complete.** The [Rust buffer](../../src/editor/mod.rs) and [tests](../../src/editor/tests.rs) cover multiline edits, cursor placement and exact reversal. The archive contains the [proposal](../../openspec/changes/archive/2026-12-19-add-native-buffer-core/proposal.md), [design](../../openspec/changes/archive/2026-12-19-add-native-buffer-core/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-native-buffer-core/tasks.md).

**ORB-31 is complete.** The [Vim command engine](../../src/editor/vim/mod.rs) applies motions and operators to the [text buffer](../../openspec/specs/text-buffer/spec.md). The [command spec](../../openspec/specs/vim-commands/spec.md) and [tests](../../src/editor/vim/tests.rs) show how `cw`, `2d3w` and backward Visual selections work. See the [archived design](../../openspec/changes/archive/2026-12-19-add-vim-commands/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-vim-commands/tasks.md).

**ORB-32 is complete.** The [history](../../src/editor/history.rs) groups typing and operators for `u` and Ctrl+R. The [put commands](../../src/editor/vim/put.rs) preserve register shape. The [command spec](../../openspec/specs/vim-commands/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-add-vim-history-and-put/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-vim-history-and-put/tasks.md) cover counts, cursor restoration and shared views.

**ORB-33 is complete.** Press Ctrl+G to edit a prompt, reply or answer in your [external editor](../../src/ui/prompt_editor.rs). Save and close to review the draft in the composer. Enter sends it and F5 parks it. The [prompt editor spec](../../openspec/specs/prompt-editor/spec.md) covers draft recovery, pane navigation and delivery. Plugin buffers use the [native viewport](../../src/ui/client/native/viewport.rs).

**ORB-34 is complete.** The [scratchpad plugin](../../examples/scratch.orbmux/plugin/scratch.lua) opens a named document with a local task toggle. Two panes share edits and undo history with independent cursors. [Real tmux tests](../../tests/plugin_buffers.rs) cover private drafts, reload and recovery via `:Plug buffers`. See the [plugin buffer spec](../../openspec/specs/plugin-buffers/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-add-plugin-buffers/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-plugin-buffers/tasks.md).

**ORB-35 is complete.** The [Worklog plugin](../../examples/worklog.orbmux/plugin/worklog.lua) draws live agent counts around editable notes. The [author guide](../plugins.md#draw-around-a-buffer) covers coordinates, named highlights and the fixture runner. See the [canvas spec](../../openspec/specs/plugin-canvas/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-add-plugin-canvas/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-plugin-canvas/tasks.md).

**ORB-36 is complete.** [Placement rules](../plugins.md#choose-where-a-plugin-opens) let users open the same plugin in the current pane, below, to the right or in a popup. The [tmux tests](../../tests/plugin_placement.rs) cover resizing, local keys, focus, zoom, drafts and recovery. See the [placement spec](../../openspec/specs/plugin-placement/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-add-plugin-placement/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-add-plugin-placement/tasks.md).

**ORB-37 is complete.** The [agent board](../../examples/board.orbmux/plugin/board.lua) uses a read-only title and live counts. [Real tmux tests](../../tests/plugin_examples.rs) exercise resizing, remapped keys and the parked reply. See the [example requirements](../../openspec/specs/plugin-examples/spec.md), [archived design](../../openspec/changes/archive/2026-12-19-verify-plugin-author-workflows/design.md) and [completed checklist](../../openspec/changes/archive/2026-12-19-verify-plugin-author-workflows/tasks.md).

The [milestone design](../superpowers/specs/2026-12-19-native-editing-design.md) covers the shared Rust engine, editing a prompt safely and opening the same plugin in different placements.

| Task | First observable result | Max effort |
| --- | --- | --- |
| ORB-30 · Complete | Paste, edit and reverse multiline Unicode text in a Rust test. | **Yes** (`ultra`) |
| ORB-31 · Complete | Use Normal, Insert and characterwise Visual modes, counted motions and operators in memory. | **Yes** (`ultra`) |
| ORB-32 · Complete | Undo and redo grouped changes and put yanked text back before or after the cursor. | **Yes** (`ultra`) |
| ORB-33 · Complete | Edit drafts with Ctrl+G and return to the composer without sending. | **Yes** (`ultra`) |
| ORB-34 · Complete | Open `:Scratch` with a Lua-owned buffer and local mappings. | **Yes** (`ultra`) |
| ORB-35 · Complete | Combine text buffers and direct cell drawing with named highlights. | **Yes** (`ultra`) |
| ORB-36 · Complete | Place the same plugin in the current pane, a split or a popup through user configuration. | **Yes** (`ultra`) |
| ORB-37 · Complete | Try the scratchpad and agent board in real tmux, publish the examples and record authoring friction. | **No** (`default`) |

## Interactive plugin views

The [approved design](../superpowers/specs/2026-12-20-interactive-plugin-views-design.md) uses one Kanban board to exercise movement, live data and filtering. A separate finder example is deferred. Keep the existing picker and examples available.

**ORB-42 is complete.** Try [Kanban](../plugins.md#navigate-the-kanban-board) with `python3 examples/dashboard_demo.py --kanban`. The [author trial](../decisions/kanban-authoring.md) covers a Lua-only change to horizontal movement, two layouts and a return to a private reply. See the [terminal tests](../../tests/plugin_kanban.rs), [requirements](../../openspec/specs/plugin-examples/spec.md#requirement-interactive-kanban-example) and [completed checklist](../../openspec/changes/archive/2026-12-20-publish-plugin-kanban/tasks.md).

**ORB-41 is complete.** [Filter a live view](../plugins.md#filter-a-live-view) with `/` and let Lua match names, workspaces, sessions and providers. [Conversation excerpts](../plugins.md#allow-conversation-excerpts) require permission for one loaded plugin in one client. [Filter tests](../../tests/plugin_region_filter.rs), [permission tests](../../tests/plugin_preview_access.rs) and [remote reads](../../tests/plugin_excerpts.rs) cover independent panes, cancellation, reload, revocation and offline behavior. See the [requirements](../../openspec/specs/plugin-regions/spec.md#requirement-view-local-filtering) and [completed checklist](../../openspec/changes/archive/2026-12-20-add-plugin-view-filtering/tasks.md).

**ORB-40 is complete.** [Live views](../plugins.md#open-a-thread-from-a-region) bind cards to thread addresses. Enter opens the selected online thread and Backspace in reader navigation mode restores the view. [Terminal tests](../../tests/plugin_live_regions.rs) cover same-ID threads on different hosts, reordering, focus changes during loading, parked replies and reload. See the [requirements](../../openspec/specs/plugin-regions/spec.md#requirement-live-thread-regions) and [completed checklist](../../openspec/changes/archive/2026-12-20-add-live-plugin-regions/tasks.md).

**ORB-39 is complete.** The [Steps example](../../examples/regions.orbmux/plugin/regions.lua) binds local keys to [selectable rows](../plugins.md#select-rows-and-cards). [Private tmux tests](../../tests/plugin_regions.rs) exercise two-line cards, independent splits, reflow at 50 and 120 columns, errors and draft recovery. See the [requirements](../../openspec/specs/plugin-regions/spec.md) and [completed checklist](../../openspec/changes/archive/2026-12-20-add-selectable-plugin-regions/tasks.md).

**ORB-38 is complete.** The [Lua summary](../plugins.md#client-api-v1) uses a public title or a neutral label such as `Thread 227d24b0`. The built-in reader and dashboard keep their original titles. [Client tests](../../tests/plug_client.rs) cover F5, reload, sending edited text and concurrent renames. [Host tests](../../tests/host_tree.rs) cover remote placement, restarts and offline caches. See the [requirements](../../openspec/specs/plugin-thread-summaries/spec.md) and [completed checklist](../../openspec/changes/archive/2026-12-20-protect-plugin-thread-titles/tasks.md).

| Task | First observable result | Max effort |
| --- | --- | --- |
| [ORB-38 · Complete](../../openspec/changes/archive/2026-12-20-protect-plugin-thread-titles/proposal.md) | Park a new prompt and keep its first line out of Lua thread names. | **Yes** (`ultra`) |
| [ORB-39 · Complete](../../openspec/changes/archive/2026-12-20-add-selectable-plugin-regions/proposal.md) | Move between read-only rows and multiline cards using plugin-defined local keys. | **Yes** (`ultra`) |
| [ORB-40 · Complete](../../openspec/changes/archive/2026-12-20-add-live-plugin-regions/proposal.md) | Open a thread from a card and return to the same selection across refreshes. | **Yes** (`ultra`) |
| [ORB-41 · Complete](../../openspec/changes/archive/2026-12-20-add-plugin-view-filtering/proposal.md) | Filter the board by metadata and permitted conversation excerpts. Keep drafts private. | **Yes** (`ultra`) |
| [ORB-42 · Complete](../../openspec/changes/archive/2026-12-20-publish-plugin-kanban/proposal.md) | Publish and try the Kanban example with offline help, fixtures and real tmux. | **No** (`default`) |

Use one OpenSpec change per task. The [further projects](../superpowers/specs/2026-12-20-interactive-plugin-views-design.md#further-projects) cover dashboard replacement, notification behavior and trusted automation with persistent daemon storage.

## Public protocol and CLI

The [protocol design](../superpowers/specs/2026-12-20-public-protocol-design.md) starts with a headless client finding a waiting thread. By the end of the milestone a notification service can follow remote threads while the dashboard is closed, and an editor can prepare a draft through stdin. Keep the existing CLI and Ctrl+G behavior intact.

**ORB-43 is complete.** Operators can [find waiting threads](../public-protocol.md#find-waiting-threads) through the [v1 API](../../openspec/specs/public-protocol/spec.md). Remote rows reflect the daemon's last observation. The [design](../../openspec/changes/archive/2026-12-20-define-public-protocol-v1/design.md) and [checklist](../../openspec/changes/archive/2026-12-20-define-public-protocol-v1/tasks.md) cover the read-only contract and compatibility checks.

**ORB-44 adds integration permissions.** [Grant access to one workspace](../public-protocol.md#grant-access-to-one-workspace) and revoke it while the daemon is running. The [design](../../openspec/changes/archive/2026-12-20-add-integration-permissions/design.md) and [checklist](../../openspec/changes/archive/2026-12-20-add-integration-permissions/tasks.md) cover the credential lifecycle and permission checks.

**ORB-45 adds the universal CLI.** Scripts can [filter thread summaries](../public-protocol.md#find-waiting-threads), read conversations and [prepare drafts from stdin](../public-protocol.md#compose-from-stdin). The [design](../../openspec/changes/archive/2026-12-20-add-universal-cli/design.md) and [checklist](../../openspec/changes/archive/2026-12-20-add-universal-cli/tasks.md) cover scoped access, separate submission and script exit codes.

**ORB-46 adds event subscriptions.** An observer can [follow a scoped snapshot and resume from a cursor](../public-protocol.md#follow-thread-events). The [design](../../openspec/changes/archive/2026-12-20-add-event-subscriptions/design.md) and [checklist](../../openspec/changes/archive/2026-12-20-add-event-subscriptions/tasks.md) cover replay, idle revocation and the 1,024-change window.

**ORB-47 adds mesh discovery and routing.** [Connect trusted orbs](../public-protocol.md#connect-two-orbs) and use `orbmux routes --host devbox` to see which path serves a thread. A [direct profile](../public-protocol.md#connect-directly-with-a-profile) pins a separate connection. The [design](../../openspec/changes/archive/2026-12-20-add-mesh-routing/design.md) and [checklist](../../openspec/changes/archive/2026-12-20-add-mesh-routing/tasks.md) cover identity, per-hop grants and stale routes.

**ORB-48 adds failover and deduplication.** [Retry a prompt safely](../public-protocol.md#retry-a-prompt-safely) with the original operation ID. The [design](../../openspec/changes/archive/2026-12-20-add-mesh-failover/design.md) and [checklist](../../openspec/changes/archive/2026-12-20-add-mesh-failover/tasks.md) cover durable acceptance, a second authorized path and resuming events.

**ORB-49 adds offline queues.** [Queue a remote submission](../public-protocol.md#queue-work-while-offline) and review it after reconnecting. The [design](../../openspec/changes/archive/2026-12-20-add-offline-queues/design.md) and [checklist](../../openspec/changes/archive/2026-12-20-add-offline-queues/tasks.md) cover per-host policies, expiry, cancellation and lost replies.

**ORB-50 adds project and thread bindings.** [Bind a checkout to a thread](../public-protocol.md#bind-a-checkout-to-a-thread) for all editors or pin another thread in a single buffer. The [design](../../openspec/changes/archive/2026-12-20-add-project-bindings/design.md) and [checklist](../../openspec/changes/archive/2026-12-20-add-project-bindings/tasks.md) cover checkout identity, selection order and stale destinations.

**ORB-51 completes this milestone.** Try [Wayland notifications](../public-protocol.md#get-wayland-notifications) and [editor selections](../public-protocol.md#pipe-an-editor-selection-into-a-draft), then [repeat the multi-host checks](../public-protocol.md#repeat-the-external-integration-checks). The [design](../../openspec/changes/archive/2026-12-21-publish-external-integrations/design.md) and [checklist](../../openspec/changes/archive/2026-12-21-publish-external-integrations/tasks.md) cover scoped access, reconnects and review.

| Task | First observable result | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-43 · Public protocol v1 · Complete](../../openspec/changes/archive/2026-12-20-define-public-protocol-v1/proposal.md) | An authenticated operator discovers supported reads and lists safe thread summaries across the current host tree. Existing clients keep working. | ORB-42 | **Yes** (`ultra`) |
| [ORB-44 · Integration permissions · Complete](../../openspec/changes/archive/2026-12-20-add-integration-permissions/proposal.md) | A scoped observer can see one workspace's statuses. Conversation reads and approvals are denied. Revocation stops access. | ORB-43 | **Yes** (`ultra`) |
| [ORB-45 · Universal CLI · Complete](../../openspec/changes/archive/2026-12-20-add-universal-cli/proposal.md) | An external script uses scoped credentials, consumes JSON, prepares an unsent prompt from stdin and distinguishes failures by exit code. Conversation reads and prompt actions require separate permissions on the execution orb. | ORB-44 | **No** (`default`) |
| [ORB-46 · Event subscriptions · Complete](../../openspec/changes/archive/2026-12-20-add-event-subscriptions/proposal.md) | A client can start live, resume after a saved cursor or follow a snapshot. Expired cursors and revoked grants produce distinct failures. | ORB-45 | **Yes** (`ultra`) |
| [ORB-47 · Mesh discovery and routing · Complete](../../openspec/changes/archive/2026-12-20-add-mesh-routing/proposal.md) | A local client sees one destination through two authorized paths, inspects the route and can explicitly configure direct access. | ORB-46 | **Yes** (`ultra`) |
| [ORB-48 · Failover and deduplication · Complete](../../openspec/changes/archive/2026-12-20-add-mesh-failover/proposal.md) | Lose a relay after a remote turn starts. Retry through another authorized route, observe a single turn and resume the event stream. | ORB-47 | **Yes** (`ultra`) |
| [ORB-49 · Offline queues · Complete](../../openspec/changes/archive/2026-12-20-add-offline-queues/proposal.md) | Restart while disconnected. Review queued work by default, select automatic delivery or rejection per host, and test expiry and cancellation. | ORB-48 | **Yes** (`ultra`) |
| [ORB-50 · Project and thread bindings · Complete](../../openspec/changes/archive/2026-12-20-add-project-bindings/proposal.md) | Two editors resolve the same checkout to the same thread. A buffer can override it. A stale binding never sends to a different target. | ORB-45 | **No** (`default`) |
| [ORB-51 · External integration examples · Complete](../../openspec/changes/archive/2026-12-21-publish-external-integrations/proposal.md) | Run a Wayland notification example and a portable editor workflow from the public guide. Repeat the multi-host [acceptance exercise](../superpowers/specs/2026-12-20-public-protocol-design.md#acceptance-exercise). | ORB-49, ORB-50 | **No** (`default`) |

## Replaceable interfaces

**ORB-52 through ORB-64 are complete.** [Customize the default Lua dashboard](../plugins.md#customize-the-bundled-dashboard), [choose another dashboard](../plugins.md#start-in-a-lua-dashboard) or [arrange several views in resizable windows](../plugins.md#arrange-windows). Choose your [conversation reader](../plugins.md#customize-the-conversation-reader) and [prompt composer](../plugins.md#customize-the-prompt-composer) independently. [Customize highlights, status lines and dashboard keys](../plugins.md#customize-a-view) in `init.lua`. [Install the three replacements](../plugins.md#replace-all-three-roles) in a fresh profile and [repeat the two-host trial](../decisions/interface-replacement.md). Press your tmux prefix and `a`, open a thread and return to the same selection. Use [client tabs](../plugins.md#switch-client-tabs) to compare workspaces without losing your layout. A [personal Lua script](../plugins.md#connect-plugin-views) can route a selection to several plugins. [Choose what opens on attachment](../plugins.md#choose-what-opens-on-attachment) and use `:Tab resume` to return to a suspended draft. Share a reply across windows and [recover private drafts](../plugins.md#recover-and-discard-private-drafts) after a restart. [Grant a plugin access to one draft](../plugins.md#grant-a-plugin-access-to-a-draft) and choose read, edit and submit permissions separately. [Manage sessions from a Lua dashboard](../plugins.md#manage-sessions-from-a-lua-dashboard) with host-rendered titles, forms and confirmations. The [design](../superpowers/specs/2026-12-21-replaceable-interfaces-design.md) covers programmable attachment, durable drafts and replacement of all three bundled roles. Keep [Kanban](../plugins.md#navigate-the-kanban-board) as a reference for terminal interaction. Editor-specific clients and autonomous daemon plugins remain future projects.

**Long-term success** means a developer outside the Orbmux team can write, debug and publish a useful plugin from the public documentation alone, and a second user can install and run it without either person reading or modifying Orbmux’s Rust source.
