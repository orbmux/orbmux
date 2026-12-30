# Replaceable Orbmux interfaces

**ORB-52 through ORB-64 are implemented.** The [task index](../../tasks/replaceable-interfaces.md) links the OpenSpec changes, dependencies and effort estimates. See the [current Lua guide](../../plugins.md#client-api-v1) for the available API. The [authoring report](../../decisions/interface-replacement.md) records the end-to-end checks and remaining gaps.

## The first useful change

You get a Wayland notification in Neovim. Press your tmux prefix and `a`. Your Lua dashboard fills the terminal. Find the waiting thread and press Enter. Backspace in reader navigation mode returns to the same selection. Press the prefix and `a` again to return to the exact tmux pane you left. No tmux window was created and the request is still pending.

This round trip uses the selected [Lua reader](../../plugins.md#customize-the-conversation-reader) and [Lua composer](../../plugins.md#customize-the-prompt-composer). Register a view with `orb.ui.dashboard(name, factory)` and select it in `init.lua` with [`require("plug").dashboard`](../../plugins.md#start-in-a-lua-dashboard). The final test will disable **all three** bundled interfaces and repeat the workflow with independently authored Lua plugins. An author must be able to do it using public documentation and Plug.

## Responsibilities

| Owner | Responsibility |
| --- | --- |
| Daemons | The execution orb owns agents, threads, requests and accepted operations. The session owner manages membership. Closing a view never stops an agent. |
| Rust client | Headless access to scoped data and actions, terminal cells, input, Vim editing, layout, private draft recovery, permissions, callback lifetimes and tmux handoff. |
| Lua plugins | Views, navigation, local mappings, presentation of conversations and prompts, custom events and named operations. The bundled roles use the same public APIs as replacements. |
| User | Plugin selection, grants, layout, connections between plugins, key overrides, theme and attach policy. |

Each [pane](../../../src/ui/client/panes.rs) holds a [ClientWindow](../../../src/ui/client.rs) that owns workspace data, target validation and navigation. The client resolves the user's dashboard choice before applying the first snapshot. The [dashboard mount](../../../src/ui/client/plug/dashboard.rs) installs the selected Lua view. The default [dashboard.lua](../../../src/plugins/bundled/dashboard.lua) uses [public panel slots](../../plugins.md#configure-dashboard-panels). Canvas and text views skip the row controller entirely. `--clean` runs the recovery interface in Rust.

## Windows and tabs

- A **buffer** holds content and edit history. A **window** is an Orbmux pane displaying a view. Two windows can share edits while keeping independent modes, cursors, selections and scroll positions. Preserve local filters and return stacks.
- A **tab** owns a split tree, focus, zoom, bindings and instances of its configured views. Each explorer owns its selection. Each reader owns its opened address and navigation history. Each window retains its workspace filter. A workspace still groups sessions. Tabs never change that membership.
- A **client** owns its tabs. A live tmux switch preserves them in memory. Closing a tab releases its handlers and windows, keeping agents and saved drafts. Each terminal navigates independently. Existing v1 plugins keep their client-wide state and event delivery. Newly mounted view instances have independent state per mount.

In ORB-53, [`plug.layout`](../../plugins.md#arrange-windows) describes a single tree of nested rows and columns in `init.lua`. Each named window selects an `orb.ui.dashboard` factory. Fixed sizes are in terminal cells. Flexible windows share the remainder. The example puts a 32-column thread list beside notes and activity. Use `:Window` or prefix mappings to split, focus, resize, zoom and close. Existing [placement preferences](../../plugins.md#choose-where-a-plugin-opens) govern ordinary opens.

In ORB-54, [`:Tab` and `plug.tabs`](../../plugins.md#switch-client-tabs) control up to 16 [client tabs](../../../src/ui/client/tabs.rs). Each new tab starts with the focused workspace and fresh instances of the configured views. Hidden tabs suspend drawing and refresh their thread data on return. The active windows supply a single set of visible threads to the v1 event tracker. A new selection is required if the old thread disappears. Until [shared drafts](../../tasks/replaceable-interfaces.md#persistent-drafts) ship, Orbmux keeps a tab with an unsent local draft open.

## Connecting independent plugins

In ORB-55, [`plug.connect`](../../plugins.md#connect-plugin-views) selects a personal script that routes events to named windows in the same tab. The [event tracker](../../../src/plugins/events.rs) still deduplicates status changes across windows. `DashboardEnter`, `ThreadEnter` and `ThreadStatusChanged` keep their v1 arguments. `ThreadSelected` reports a verified highlight. `ThreadEnter` follows a successful open.

The [example layout](../../../examples/connections/init.lua) names the explorer, preview and session windows. Only the [personal script](../../../examples/connections/plugin/links.lua) needs to know how they fit together.

```lua
orb.on("ThreadSelected", function(event)
  if event.window ~= "threads" then return end
  local thread = event.thread
  orb.call("conversation", "preview", thread)
  orb.call("session", "show", { host = thread.session_host, id = thread.session_id })
end)
```

The [Lua worker](../../../src/plugins/runtime/connections.rs) runs each export in the provider's restricted state. It checks visibility, permissions and the lifetime of the target window before delivery. A plugin that reads private excerpts retains those [restrictions](../../../src/plugins/runtime/payload.rs) across later calls, custom events and return values. The same personal script can subscribe to `WindowFocused`, `BufferChanged` and namespaced custom events.

Use `:Window pin` to hold a view on its current thread. Enter revalidates the full address, owning session, workspace and availability. The [reader](../../../src/ui/client/plug/reader.rs) opens in the configured following window when available. Otherwise it opens in the invoking window. Backspace in navigation mode returns focus to the originating explorer. Preview callbacks cannot move focus or retarget drafts.

## Returning from tmux

In ORB-56, [`plug.attach`](../../plugins.md#choose-what-opens-on-attachment) selects one personal script in `init.lua`. This [example](../../../examples/attachment) opens the configured dashboard when an agent needs attention.

```lua
-- init.lua
require("plug").attach({ script = "attach.lua" })

-- plugin/attach.lua
orb.on("OrbAttached", function(event)
  if (event.waiting or 0) > 0 then
    return "dashboard"
  end
  return "resume"
end)
```

The [client](../../../src/ui/client/plug/attachment.rs) asks once before the first frame on launch and on each successful return from tmux. The callback receives `reason` (`"initial"` or `"tmux"`), `can_resume` and the count of online threads waiting in the focused workspace. A notification alone never changes focus. Resizing, reconnecting, reloading and returning from Ctrl+G leave the handler idle. Explicit `--thread` targets, dedicated readers and `--clean` bypass it.

The [worker](../../../src/plugins/runtime/attachment.rs) accepts `"resume"`, `"dashboard"` or a named layout such as `{ layout = "inbox" }` declared in `plug.attach`. A failed decision, a timeout after 100 ms or an unavailable snapshot (`waiting = nil`) leaves the prior view in place. On first launch the fallback is the configured home with the last valid session. When a dashboard opens in another tab, `:Tab resume` restores the previous window, scroll position and unsent reply.

## Drafts and trust

In ORB-57 the [client](../../../src/ui/client/drafts.rs) saves [private drafts](../../plugins.md#recover-and-discard-private-drafts) on the operator's machine. Press `i` to continue a reply or `:Drafts` to review an uncreated prompt, a conflict or an uncertain submission. Use `:DraftDiscard` from the reader or `D` in the list to confirm removal of a specific revision. The [tmux tests](../../../tests/client_drafts.rs) exercise two views before and after a client and daemon restart.

In ORB-58 the [host review](../../../src/ui/client/plug/grants.rs) binds a [draft grant](../../plugins.md#grant-a-plugin-access-to-a-draft) to one loaded source, client, view and draft. Press `Ctrl+O` to run `Plug draft format.lua read edit` with the [example formatter](../../../examples/draft-format.orbmux/plugin/format.lua). The [private Lua state](../../../src/plugins/runtime/drafts.rs) runs only foreground commands and mappings. The [editor bridge](../../../src/ui/client/drafts/plugin.rs) checks the revision before committing a batch. [Integration tests](../../../tests/plugin_draft_access.rs) cover the separate submit permission, user decisions and live revocation.

One logical draft per target is shared by all windows and tabs in one client. Use the Rust buffer and undo machinery. Preserve the existing composer keys and [external editor contract](../../../openspec/specs/prompt-editor/spec.md). Ctrl+G delegates to the user's editor. Saving and closing returns text for review. A failed edit keeps the original. F3 stays unbound. F2, F5, literal paste, provider and host selection keep their existing meanings. Lua composers may opt into native Vim editing. The bundled composer keeps today's input behavior.

| Draft | Identity and recovery |
| --- | --- |
| Reply or first prompt on a thread | Local operator and orb, owning session and full execution address. Validate the original target before sending, even after a route or selection change. |
| Answer | Also bind the original turn and request. A resolved or replaced question leaves the text recoverable and unsendable to the new question. |
| New prompt before thread creation | Local draft ID, intended session, provider choices and any confirmed host. Recover without creating a thread. Once explicitly parked, link to the returned address. |

Autosave unsent text locally, including the last active caret. Restore after client exit, daemon restart and reboot. Keep autosave separate from F5, the daemon's parked prompts, external `compose`, the offline queue and submission. Acknowledging a send clears only the submitted revision. Preserve newer edits and retain uncertain sends for review without automatic retry. Switching thread, hiding a view, reloading or recovering a draft never submits it.

**Esc closes this composer view and keeps the draft.** Other views continue editing it. Esc still closes an active picker or leaves Vim Insert mode first. A separate discard command erases the shared draft from all views and local recovery, including undo history. Pending saves must never bring it back. Discarding an autosave leaves separately parked daemon records alone.

Give each trusted plugin explicit, separately revocable access to read, edit and submit within its grant. Support range reads, selection, insertion, replacement and grouped undoable edits with revision checks. Neither installing a plugin nor assigning it the composer role grants these powers. Provide a host-rendered private editor and host-handled user actions so any composer can work without seeing plaintext. A plugin-initiated send requires its own permission and validation. Approvals and decisions on specific requests stay distinct.

Use neutral names in Lua summaries. If an operator view needs a private title, let Rust draw it into an allocated field. Keep drafts, keys, private titles, registers and undo contents out of ordinary events, fixtures, logs, health reports, notifications and public protocol reads. Explain that code allowed to read text can remember it. Revocation blocks future access and invalidates outstanding handles.

## Dashboard data and actions

In ORB-59 the [Sessions example](../../../examples/dashboard-actions.orbmux/plugin/actions.lua) uses [public operations](../../plugins.md#manage-sessions-from-a-lua-dashboard) to manage threads, workspaces and empty sessions. The [projection](../../../src/ui/client/refresh/dashboard.rs) separates public names from private title slots. Lua can reserve terminal cells for an operator title without receiving its contents.

The [Lua API](../../../src/plugins/runtime/dashboard.rs) binds a request to the original row in the current callback. The [client](../../../src/ui/client/actions.rs) checks the focused view and workspace, resolves stable addresses and repeats the checks when the operator confirms. Opening a composer creates no agent. Only the host can supply a deletion decision, including after interrupted remote cleanup. [Terminal tests](../../../tests/plugin_dashboard_actions.rs) follow these flows with the native list disabled.

## Migrating the default interface

1. **Dashboard (ORB-60).** Plug resolves the ordinary root before preparing providers. A configured dashboard or layout replaces the embedded script. `plug.dashboard(false)` disables it. The [layout parser](../../../src/plugins/runtime/dashboard/panels.rs) checks every active and archived page before swapping generations. The [host](../../../src/ui/client/panels.rs) applies the declared keys and draws the private row fields. [Terminal checks](../../../tests/bundled_dashboard.rs) exercise offline startup, editing an approved copy and recovery.
2. **Reader (ORB-61).** The [bundled reader](../../../src/plugins/bundled/reader.lua) uses `orb.ui.reader`. Choose a replacement independently with `plug.reader`. Lua receives stable entry handles and arranges the live host transcript. [Reader grants](../../plugins.md#customize-the-conversation-reader) allow verified conversation text in an isolated callback for one focused thread. Ordinary pickers keep their bounded excerpt grants. Orbmux owns decisions, scrolling, commands and Backspace. [Terminal checks](../../../tests/bundled_reader.rs) exercise simultaneous readers, questions, text revocation and return to a filtered dashboard.
3. **Composer (ORB-62).** The [bundled composer](../../../src/plugins/bundled/composer.lua) uses `orb.ui.composer`. Select a replacement with `plug.composer` and opt into native Vim editing with `vim = true`. Lua receives the draft kind and pane dimensions. Rust owns the editor, destination, Ctrl+G handoff and submission. [Terminal checks](../../../tests/bundled_composer.rs) cover every reader and composer pairing, including a remote prompt with all three bundled providers unloaded. [Mode and recovery checks](../../../tests/composer_modes.rs) cover Vim editing, disabled roles and reloading the same draft.
4. **Customization (ORB-63).** [`plug.style`](../../plugins.md#customize-a-view) applies named highlights and status segments to each view. [User configuration](../../../examples/interface-style/init.lua) can remap the original dashboard keys. The host retains private input, confirmations and tmux shortcuts. [Terminal checks](../../../tests/interface_style.rs) cover two instances of one plugin, live counts, narrow windows, binding discovery and recovery from invalid settings.
5. **Author trial (ORB-64).** The [walkthrough](../../plugins.md#replace-all-three-roles) installs the dashboard first, then the reader, composer and personal script. [Terminal checks](../../../tests/interface_replacement.rs) run in two fresh profiles at 50 and 120 columns with Ctrl+A as the tmux prefix. They cover separate approvals, a pinned window, a waiting remote thread, a failed reload, reader revocation, draft recovery, stale requests and confirmed discard.

## Proposed defaults for review

These are design recommendations for points left open during the discussion.

- Route Enter to the configured following reader and its paired composer. If the reader is pinned or absent, open in the initiating window. Backspace restores that specific origin, including focus and filter. Other reader and composer pairs stay on their targets.
- Keep window geometry and undo history in memory. On a cold start rebuild the configured layout and restore saved drafts on demand. Persist each draft using private, atomic local storage with revision checks. If separate clients edit concurrently, keep both versions on conflict and require an explicit choice. Cross-client live editing is outside this milestone.
- Reopen the current reply from its thread. Use a host-owned `:Drafts` list for recovery, including new prompts with no thread yet, stale answers and conflicting versions. Name the discard command `:DraftDiscard`. Show the target and require confirmation for the current revision. Reject a stale confirmation if another view has edited the draft.
- Give a narrow terminal the focused window and restore the split tree when space returns. Reject invalid layout changes as a unit. Retain the last working setup on reload. Keep a usable final window when the user closes the last tab.
- Restrict privileged grants to a loaded instance in one client and an explicit target scope. Require fresh consent after replacement. Run user policy as a personal script selected in configuration. Prefer safe resume on missing, invalid or timed-out attach decisions.
- Keep `--clean` as an explicit Rust recovery path with user and bundled Lua disabled. Preserve its existing navigation, help and composer behavior. On normal startup failure offer visible diagnostics and recovery commands. Never silently activate a disabled dashboard. Keep recovery separate from normal rendering.

### Proposed permission boundaries

| Action | Who decides |
| --- | --- |
| Preview, focus or navigate | Background work can update a linked preview. Foreground navigation follows user configuration and checked targets. |
| Read a conversation as text | A separate reader grant covers verified started prompts, completed agent messages and submitted results, following the public conversation fields. Rust can draw streaming text, tools, questions, answers and approval details in host-owned regions without sending the text to Lua. |
| Send an ordinary draft | A user can send via the host editor. A plugin needs submit permission and a direct foreground key or command bound to the exact draft revision. A grant never carries through an indirect call. |
| Answer, approve, accept a result, stop a turn or delete a session | Rust captures a fresh user decision against the exact target and current state. Lua can request the appropriate host action. |

After a Lua state receives restricted content, keep that restriction for its whole lifetime. Reject arbitrary custom events, export arguments and results crossing to recipients without equivalent permission and scope, even on a later callback. Permit host-generated safe identity events. Redact sensitive diagnostic text and unload the affected instance on revocation. These measures limit accidental disclosure. Users still need to trust code that can read their text.

## Scope and handoff

No new plugin manager, tmux pane management, editor-specific adapter, background daemon plugin host or change to public v1 permissions is needed. A finder, Git client and notification service are examples of consumers. They are outside the deliverables. Builders choose internal Rust types, file boundaries, serialization and final additive Lua spellings. Keep one OpenSpec change per task. Update matching specs when a previously private operation becomes grantable, and keep unchanged clients covered throughout.
