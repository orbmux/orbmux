# Developing Orbmux plugins

**ORB-65 through ORB-69 support [manual reload](../../plugins.md#reload-one-local-plugin), [named views](../../plugins.md#rebuild-an-open-view), [state transfer](../../plugins.md#keep-collapsed-columns-across-reload), [automatic reload](../../plugins.md#watch-a-local-plugin), an [isolated playground](../../plugins.md#open-a-plugin-in-the-terminal-playground) and [scenario replay](../../plugins.md#replay-a-question-and-a-reconnect).** ORB-70 adds [source navigation](../../plugins.md#trace-a-key-to-its-lua-registration) and [filtered logs](../../plugins.md#filter-logs-and-failures). ORB-71 adds an [isolated Lua console](../../plugins.md#try-lua-in-the-client). ORB-72 adds [live debugging](../../plugins.md#debug-a-live-plugin). ORB-73 adds [project generation](../../plugins.md#generate-a-local-plugin). ORB-74 adds an [offline author guide](../../plugin-authoring.md) and [health checks](../../plugins.md#check-plugin-health). ORB-75 adds [persistent local preferences](../../plugins.md#save-local-preferences). ORB-76 adds [reviewed shared storage](../../plugins.md#open-a-shared-storage-view). ORB-77 adds [shared watches](../../plugins.md#follow-shared-changes). ORB-78 adds [offline edits](../../plugins.md#edit-shared-records-offline). ORB-79 adds [conflict review and client-side merges](../../plugins.md#resolve-competing-edits). The [ORB-80 scripted trial](../../decisions/plugin-author-trial.md) passed at both widths. Independent verification with a published revision remains open. The [task index](../../tasks/plugin-development.md) maps each change to working examples, dependencies and verification.

## A first successful edit

An author opens a local Kanban plugin in one tmux pane and Orbmux in another. Saving a Lua file changes how the next card is drawn. The board keeps its filter and selected thread. A broken edit leaves the previous board usable. The author can see which binding handled `j`, jump to its source, reproduce a waiting thread with synthetic data and share the same scenario with someone installing a pinned version.

The [ORB-64 trial](../../tasks/replaceable-interfaces.md) documented in `docs/decisions/interface-replacement.md` already exercised separate providers, approval, remote selection and recovery. It also exposed two obstacles. First launch can say “Dashboard unavailable” while waiting for local approval. Offline reader and composer reports show the kind of layout without letting an author interact with it. Both become acceptance cases here.

**Agreed direction.** Keep Plug, Lua and the Rust terminal client. Make development work with any editor. Support opt-in hot reload with lifecycle hooks, an isolated playground, interactive inspection of a running plugin, authoring tools, persistent plugin data, live subscriptions, offline edits and custom conflict resolution. A plugin defines its UI, users control placement and Orbmux owns rendering and lifecycle.

**Proposed design choices.** I propose seven phases with some overlap where the dependencies allow it. The exact CLI spellings, state boundaries, default policies and examples below are proposals. The implementation can choose the file watcher, storage engine, transport encoding, internal worker scheduling and numerical limits, subject to the isolation and failure tests in the linked changes.

## 1. Save a file and keep working · ORB-65 to ORB-67

Start with an approved local checkout. Run `:Plug reload kanban` after saving an edit. Lifecycle hooks can carry Lua state through the reload. Run `:Plug dev kanban` to watch for saves in this client.

```lua
require("plug").setup({
  { dir = "~/src/kanban.orbmux", name = "kanban" },
})
```

| Entry point | Behavior and availability |
| --- | --- |
| `:Plug reload kanban` | Rebuild this local source and the loaded plugins that depend on the changed code. |
| `:Plug dev kanban` | Watch this approved directory in the current client. |
| `:Plug dev kanban off` | Stop watching for this session, including a configured watch. |
| `dev = true` | Request watching on launch after normal Plug approval. Omitted by default. |
| `:Plug reload` | Keep the existing whole-profile reload and explicit configuration review. |

The [runtime](../../../src/plugins/runtime.rs) advances the registry generation and clears panels on full reload. [Named reload](../../../src/plugins/runtime/reload.rs) keeps the generation and replaces only affected instances and panel IDs. The [dependency graph](../../../src/plugins/graph.rs) identifies shared modules and transitive consumers. Unchanged dependencies keep their VMs, deferred plugins remain lazy and unrelated grants and pending work survive. The worker checks the source root, dependencies and approval again before activation. A changed declaration or a retargeted path requires normal review.

Coalesce temp-file renames and bursts into one stable source snapshot. Watch only plugin source and module paths inside the approved root. Include creates and deletes, ignore editor artifacts and stop on loss of trust. Serialize overlapping reloads. If a newer edit arrives while staging, discard the stale result and evaluate the newest snapshot. Report the responsible plugin, relative path and line when safe. Recovery after a syntax error should take one more save.

### Rebuild a view without repeating its command

The [Kanban example](../../../examples/kanban.orbmux/plugin/kanban.lua) registers its buffer, mappings and draw setup with `orb.view.define("board", factory)`. The command calls `orb.view.show("board")`. Like a dashboard factory, the named factory returns a buffer and view options. Rust records the owner and factory name for each open window. During reload it invokes the new factory once per window without replaying the opening command, key or event.

Existing `orb.view.open` calls continue to work. If an affected open view has no matching factory, leave the eligible group running and explain how to close the view and retry or register a factory. A missing factory cannot block revocation.

### Transfer state deliberately

```lua
local collapsed = {}
orb.lifecycle({
  on_save = function() return { version = 1, collapsed = collapsed } end,
  on_restore = function(old)
    if old.version == 1 then collapsed = old.collapsed end
  end,
})
```

The optional lifecycle belongs to one plugin instance in one client. Once shared storage is available, all transfers must preserve the instance’s scope and grant epoch. Rust retains each window’s document, cursor, scroll, filter, selection by stable ID and private draft independently. Inside a named view or dashboard factory, use `orb.view.id()` as the key for that open view. The [Columns board](../../../examples/columns.orbmux/plugin/columns.lua) keeps independent folds in two tabs. A missing selection cannot activate a different thread. Closing a composer keeps the draft. Ctrl+G, literal paste, tmux handoff and host confirmations continue to use their existing paths.

1. Pause affected callback delivery at a safe boundary. Call `on_save` on each eligible old instance. Copy bounded plain values only. Keep functions, handles, grants and protected data out of snapshots. A plugin can return no state for a clean start.
2. Load fresh isolated Lua states in dependency order, run setup and optional `on_load`, then `on_restore` when a snapshot exists. Validate registrations, active view factories and first draws against the current layout. Buffer side effects until commit. A hook cannot send prompts, write durable data or move focus.
3. Switch the group atomically. Invalidate replaced callbacks, subscriptions, routes and debug handles. Run `on_unload` once for each retired eligible instance in reverse order. A teardown error is diagnostic. Newly staged hooks must never receive user input before commit.
4. On failure discard the staged group, keep eligible old code and present a retry path. A failed transfer must leave the live UI usable. Old Lua hooks should treat save as read-only. Revoke a source or private grant immediately even during rollback. Retire affected privileged contexts and skip state transfer from them. Never reinstate lapsed permission through a reload.

## 2. Try the real terminal with invented data · ORB-68 and ORB-69

```sh
orbmux plug playground .
orbmux plug playground examples/kanban.orbmux --command Kanban --fixture examples/interfaces/pane.json
```

The [Plug CLI](../../../src/plugins/cli.rs) and [fixture loader](../../../src/plugins/runtime/fixture.rs) support an interactive playground alongside the existing `plug test` JSON output. The playground loads only the named local source and explicitly selected local dependencies. With no fixture it supplies a small synthetic workspace. If several entry points are available, choose one with the keyboard or pass an explicit target. The playground indicator stays visible and Ctrl+C exits even after a broken draw.

Use the real renderer, layout, key handling, Lua limits and reload logic. A private backend owns simulated hosts, agents, summaries, history, prompts, permissions and later storage. No personal config, credentials, approvals, recovered drafts, live daemon requests or provider launches. Simulated actions change only the exercise. Treat the specified checkout as read-only from Lua. An explicit editor jump is a host action and may open only a verified source requested by the author. Simulate Ctrl+G return and failure inside the playground. Outside it Ctrl+G is unchanged.

`:Play agent start`, `:Play agent question`, `:Play agent finish` and `:Play host disconnect` or `reconnect` act on the selected synthetic address. Make ambiguous or invalid transitions visible. `:Play reset` restores the initial fixture, clock, subscriptions and temporary data, discarding late work. Pass a [restricted Lua scenario](../../../examples/playground/question.lua) with `--scenario FILE` to replay ordered events and assertions. Add `--headless` for JSON checkpoints on a virtual clock. Report the failing step and a safe diff. Preserve full host and thread identity across disconnection. Never record real operator input to create a fixture.

## 3. Find the callback and experiment · ORB-70 to ORB-72

| Command | What the author gets |
| --- | --- |
| [`:Inspect`](../../plugins.md#trace-a-key-to-its-lua-registration) | The focused window’s owner, buffer, grants, effective mappings, handlers and source locations. Enter opens verified local code in the configured editor. |
| [`:Messages`](../../plugins.md#filter-logs-and-failures) | Filter reloads, callback failures and `orb.log` entries by plugin, level and source. Each client retains up to 128 entries, with a limit of 32 per owner. |
| [`:lua =orb.api_version` or `:lua print(...)`](../../plugins.md#try-lua-in-the-client) | One expression or chunk in a restricted scratch environment with visible results. |
| [`:Lua`](../../plugins.md#try-lua-in-the-client) | Edit with Vim motions and press Enter on a line or Visual selection. Browse results with Ctrl+P and Ctrl+N. Run `:Lua reset` to clear globals and history while preserving text. |
| [`:Lua debug`](../../plugins.md#debug-a-live-plugin) | Attach to the Counter instance in the playground. Edit fields of exported tables or call exported functions. The heading identifies the plugin and its instance number. |

The [command parser](../../../src/ui/client/command_line.rs) distinguishes the two spellings. Both appear in help and completion. Check `:Plug health` for conflicting plugin commands. Paste stays literal. The [scratch interpreter](../../../src/plugins/console.rs) only receives public window metadata and up to 256 thread summaries. The [client console](../../../src/ui/client/plug/console.rs) keeps the last 32 runs in memory and isolates the worker from drafts, plugin handles and storage. The playground uses synthetic data. Try [context.lua](../../../examples/console/context.lua) with `:help console`.

An author opts in with `orb.dev.expose` during loading. The [Counter](../../../examples/debug.orbmux/plugin/debug.lua) registers three names.

```lua
orb.dev.expose({ state = state, bump = bump, render = render })
```

The [live console](../../../src/ui/client/plug/console/live.rs) targets one approved, watched local instance or the playground entry. A fresh interpreter evaluates each chunk. Only explicitly exported functions run in the target VM. Its host calls remain blocked throughout nested calls. Live edits can change the next draw, even when a helper later fails.

A private read, grant change, reload or stop retires the attachment and clears the editor and history. After evaluation, the instance cannot pass a reload snapshot or log arbitrary text. Press `q` and use `:Plug reload NAME` to restore the plugin. Breakpoints, stepping and profiling remain follow-up work.

**Privacy across all phases.** Preserve private-read tracking in `src/plugins/runtime/payload.rs` and the separate draft, excerpt and reader grants. Treat any VM that has seen protected content as ineligible to export state, log arbitrary values, persist data or attach a console. Invalidate existing access on transition. Use isolated private callbacks or a fresh unprivileged instance to resume. Keep diagnostic metadata without raw callback arguments, message text from private contexts, hidden titles, typed secrets, console chunks, credentials or unsent drafts. Authorizing shared storage never grants thread access.

## 4. Go from an empty directory to a second installation · ORB-73 and ORB-74

[`orbmux plug new my-board`](../../plugins.md#generate-a-local-plugin) creates a runnable Lua plugin, module, synthetic fixture, setup snippet and README. Run the two commands in the README to test the named view and edit it in the playground using only Orbmux and a text editor. The generator refuses to replace an existing path, including a symlink. Version control, publication and edits to personal configuration remain with the author.

Run `orbmux plug guide` or `:help authoring` for the [board walkthrough](../../plugin-authoring.md). The installed binary exports [orb.lua](../../lua/orb.lua) with `orbmux plug types orb` and [plug.lua](../../lua/plug.lua) with `orbmux plug types plug`. The [help tests](../../../src/ui/client/plug/help.rs) check the generated plugin's public calls against the embedded help and type declarations.

Use `:checkhealth` or `:Plug health` to see optional tools, source ownership, approvals, registrations and conflict remedies. Opening the report leaves deferred code unloaded and permissions unchanged. All three role recovery screens show `:Plug install` for an unapproved local checkout. The [installed binary trial](../../../openspec/changes/archive/2026-12-24-guide-plugin-authors/design.md#installed-binary-trial-on-2026-12-24) covered editing, reload, scenario replay and a pinned installation in a second profile.

## 5. Persist plugin data · ORB-75 to ORB-77

### Available in ORB-75

A plugin can use [local storage](../../plugins.md#save-local-preferences) to keep preferences across restarts and update another open client. The [Preferences example](../../../examples/preferences.orbmux/plugin/preferences.lua) subscribes inside a view factory. Closing the view stops that watch. A fixture or playground uses temporary data.

```lua
orb.command("Night", function()
  local _, meta = orb.storage.get("theme")
  if not meta.fresh then return orb.log.warn(meta.error or "Refresh the theme") end
  local result = orb.storage.set("theme", "night", meta.revision)
  if result.status == "conflict" then
    orb.log.warn("Theme changed in another client")
  elseif result.status == "rejected" then
    orb.log.warn(result.error)
  end
end)
```

### Available in ORB-76

Use `:Plug storage NAME VIEW PROFILE` to open a [shared storage view](../../plugins.md#open-a-shared-storage-view). The operator chooses an explicit direct profile, even in a combined workspace view. The [cards example](../../../examples/shared.orbmux/plugin/cards.lua) uses `get`, `set` and `delete` with expected revisions.

| API | Authority | Examples |
| --- | --- | --- |
| `orb.storage` | Private profile on this machine, shared by that profile’s clients | Theme, detail visibility |
| `orb.storage.workspace` | One named workspace on an explicitly selected daemon | Cards, saved columns |
| `orb.storage.daemon` | One explicitly selected daemon independent of workspace | Shared calendar preferences |

The [granting daemon](../../public-protocol.md#authorize-shared-plugin-storage) issues stable authority and workspace IDs. Existing workspace membership survives the first grant. The daemon checks the exact name and UUID, namespace, source and grant epoch on each operation. A recycled name cannot inherit another destination’s work. A separate local checkout needs a separate owner-approved binding to a shared namespace. Approved Git upgrades retain their canonical repository identity. Mesh discovery supplies no implicit destination. Credentials remain outside Lua.

A view has a private Lua instance and cache. Changing focus leaves it pinned. Choosing another profile clears it before the new review. Losing write permission stops writes and resolution. Losing read access retires that instance, drops its output and rejects late replies. Other pinned instances with valid grants keep working. General logs, the debugger, local preferences and reload snapshots cannot receive shared values from this VM. The playground and fixture runner cannot open a live authority.

### Available in ORB-77

A [shared watch](../../plugins.md#follow-shared-changes) follows one key from a reviewed view factory or mapping. The initial result arrives asynchronously. A new revision redraws the same view. Keep the filter in the factory and use stable region IDs so rebinding a row to a different position keeps it selected.

```lua
local reviewed, revision
local stop, err = orb.storage.workspace.watch("reviewed", function(value, meta)
  reviewed, revision = value, meta.revision
end)
```

The [direct protocol](../../public-protocol.md#watch-shared-keys) checks up to eight keys together about every 200 ms. Bursts can coalesce. A gap marks the cached result stale until the next complete snapshot. A renderer or callback can inspect the cache with `get`. A callback cannot write, start another watch or request an agent action. The operator can close the view to stop every watch. The plugin can call `stop()` to cancel one. A source change that retires the owner or a loss of read access cancels pending delivery.

## 6. Work offline and resolve conflicts · ORB-78 and ORB-79

### Available in ORB-78

An [offline board](../../plugins.md#edit-shared-records-offline) can change previously observed keys while local permissions remain valid. A pending result confirms durable local storage. Read metadata shows the confirmed base revision, pending count and any blocking reason. Closing the view preserves the sequence. Reopen the same profile with write access to resume.

After reauthentication, the client checks [the original receipt](../../public-protocol.md#recover-a-lost-plugin-receipt) before comparing revisions. A missing reply can be recovered even after an independent edit. Expired or mismatched evidence stops replay. A conflict freezes the affected sequence while other keys continue. Remote revocation is learned on reconnect. Local expiry and identity checks continue during an outage.

The [operator](../../plugins.md#review-blocked-edits) can list pending sequences, release eligible blocked work to the same destination or discard a sequence. Reapproval alone leaves blocked work in place. Local preferences remain usable. Synchronization has no agent actions or access to private drafts.

### Available in ORB-79

The [operator commands](../../plugins.md#resolve-competing-edits) work without the plugin. If a board goes from A to B to C offline and a peer writes D, review shows A, both local edits and D. If B already committed, recovering its receipt advances the base to B and leaves C pending. Choosing D retires the remaining edits. Choosing C or a merge replaces them with one conditional write against D. A new edit, a changed daemon record or loss of access invalidates the decision.

[Manual review is the default](../../plugins.md#choose-a-conflict-policy). The plugin can choose `manual`, `local`, `remote` or `custom` for its namespace. An explicit key policy takes precedence. The [counter example](../../../examples/merge.orbmux/plugin/merge.lua) applies a three-way merge to one key and leaves another key for manual review.

```lua
local board = orb.storage.workspace
assert(board.on_conflict(function(c)
  if c.local_deleted or c.remote_deleted then return nil end
  if c.remote_value == c.base then return c.local_value end
  return nil
end))
assert(board.conflict_policy("manual", "owners"))
```

The client runs the resolver in a fresh restricted Lua instance. It receives immutable copies of the key, base, final local value, remote value, deletion flags, revisions and pending count. A plain value requests one write. The explicit `orb.storage.workspace.DELETE` or `orb.storage.daemon.DELETE` result requests deletion. A missing resolver, `nil`, an invalid result or a timeout leaves the versions available for review. The [recovery tests](../../../tests/plugin_storage_views/conflicts.rs) exercise receipt loss, restart and changed permissions. No Lua runs on the storage daemon.

## 7. Prove the public workflow · ORB-80

An author outside the implementation team uses the released tools and public guide to build a small board from a generated project. Exercise a failed save, a recovered selection, a simulated remote question, debugging, two clients, a disconnected edit and an unresolved conflict. A second operator installs the pinned repository through Plug with independent approvals. Repeat at 50 and 120 columns in private tmux servers with a remapped prefix and verify exact pane return, Ctrl+G, draft recovery and explicit discard. Use a private marker and check all unprivileged outputs.

Run the repeatable install against an isolated Git fixture in CI. Record the separate human trial with consent and an authorized repository. Never publish a repository, contact another person or claim independent evidence as part of an automated test. Report any missing human or published-source trial explicitly. Record commands, versions, friction, failures and the next recommendation before closing the milestone.

## Boundaries for every change

- Keep `--clean` and the current editor-independent client usable. Preserve existing `:Plug` operations, `plug test` fixtures, approvals, input isolation and published Lua contracts. Account for new reserved commands in diagnostics and migration notes.
- Add coverage before changing behavior. Exercise late replies, failure recovery and private markers where applicable. Keep terminal tests in fresh profiles with private sockets and scripted providers. Ship offline help, public examples and matching LuaLS definitions alongside each public addition.
- Exclude automatic plugin publication, a hosted registry, a mandatory editor extension, cross-daemon replication and autonomous daemon execution. Persistent data can support future automation, while action grants and scheduling require their own design.
