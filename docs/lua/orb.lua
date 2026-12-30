---@meta

---@alias OrbStatus
---| '"parked"'
---| '"working"'
---| '"waiting_for_you"'
---| '"turn_finished"'
---| '"failed"'
---| '"interrupted"'
---| '"ready_for_review"'
---| '"done"'

---Optional assertions on the addressed synthetic thread after an event.
---@class OrbPlayExpect
---@field status? OrbStatus
---@field online? boolean
---@field pending? "question"|"approval"|"none"

---Return an ordered OrbPlayStep[] from a playground scenario file.
---@class OrbPlayStep
---@field action "agent.start"|"agent.question"|"agent.finish"|"host.disconnect"|"host.reconnect"
---@field target string Full synthetic host/thread address, including for host events.
---@field after_ms? integer Virtual delay after the previous step, from 0 to 60000 ms.
---@field expect? OrbPlayExpect

---A copy of a visible thread summary. Identify a thread by execution_host and thread_id together.
---@class OrbThread
---@field execution_host string
---@field thread_id string
---@field session_host string
---@field session_id string
---@field thread_name string Public title or "Thread " followed by up to eight ID characters. Labels can repeat.
---@field session_name string
---@field provider? string
---@field status OrbStatus
---@field pending_request? "question"|"approval" Request kind only.
---@field online boolean

---@class OrbDashboardWorkspace
---@field name string Empty for Unassigned.

---@class OrbDashboardHost
---@field host string
---@field online boolean

---@class OrbDashboardSession
---@field session_host string Owning host.
---@field session_id string Unique within the owning host.
---@field session_name string
---@field workspace_name string Empty for Unassigned.
---@field online boolean Whether the owning host is online.
---@field archived boolean
---@field deletion_pending boolean

---@class OrbDashboardThread: OrbThread
---@field workspace_name string Workspace of the owning session.

---Use these exact rows in the callback that obtained them. See :help orb.dashboard.
---@class OrbDashboardSnapshot
---@field workspace? string Nil for All sessions, empty for Unassigned.
---@field selected_session? string Full session_host/session_id address.
---@field workspaces OrbDashboardWorkspace[]
---@field hosts OrbDashboardHost[]
---@field sessions OrbDashboardSession[] Includes empty sessions.
---@field threads OrbDashboardThread[] Public titles only.

---One entry in display order. Use the ID for lookups while rendering this thread.
---@class OrbReaderEntry
---@field id string Opaque identity retained when a streaming reply grows.
---@field kind "user"|"assistant"|"tool"|"question"|"approval"|"answer"|"result"|"peer"|"notice"|"failed"|"interrupted"

---A snapshot for one reader callback. Drafts and queued messages are omitted.
---@class OrbReaderView
---@field address string Full execution_host/thread_id address.
---@field revision string Opaque snapshot revision.
---@field width integer Terminal columns.
---@field height integer Terminal rows.
---@field following boolean Whether this window follows the tail.
---@field anchor? string Entry ID at the scroll position, when available.
---@field line integer Zero-based line within the anchored entry.
---@field pending? "question"|"approval" Pending request kind.
---@field review boolean Whether a result awaits review.
---@field target? string Entry ID of the selected request or result, when present.
---@field entries OrbReaderEntry[] Ordered handles. May be empty.
---@field text fun(id: string): string? Valid during this callback. Returns nil without a reader grant or for an ineligible entry.

---Return a dense array of up to 12 items. Include "transcript" exactly once.
---Each named region may appear once. Plain text rows may repeat.
---@alias OrbReaderRegion "header"|"divider"|"transcript"|"status"|{ text: string }

---The complete input to a composer layout. Orbmux keeps the editor and draft private.
---@class OrbComposerView
---@field kind "new"|"prompt"|"reply"|"answer" New thread, first prompt in a reader, follow-up or answer.
---@field width integer Terminal columns.
---@field height integer Terminal rows.

---@alias OrbComposerControl "send"|"draft"|"provider"|"external"|"commands"|"close"
---@alias OrbComposerRow "editor"|"controls"|{ text: string }|{ control: OrbComposerControl }

---@class OrbComposerLayout
---@field rows OrbComposerRow[] Up to 12 items. Include "editor" exactly once and "controls" at most once.
---@field vim? boolean Set true for native Vim editing. Defaults to ordinary typing.

---Delivered before the first frame to the personal script selected by plug.attach.
---@class OrbAttached
---@field reason "initial"|"tmux" First launch or a successful return from tmux.
---@field can_resume boolean Whether this client has a suspended view.
---@field waiting? integer Online threads waiting in the focused workspace's active list. Absent when the snapshot is unreliable.

---Choose the previous view, the configured dashboard or a layout named in plug.attach.
---@alias OrbAttachChoice "resume"|"dashboard"|{ layout: string }

---A plain value copied between Lua states. Tables are dense arrays or string-keyed records.
---@alias OrbValue nil|boolean|number|string|table

---The originating tab and window in this client.
---@class OrbUIEvent
---@field tab string
---@field window string

---@class OrbThreadSelected: OrbUIEvent
---@field thread OrbThread Verified highlight, without conversation excerpts.

---@class OrbBufferChanged: OrbUIEvent
---@field buffer string Name of the ordinary document.
---@field revision integer New document revision.

---@class OrbCustomEvent: OrbUIEvent
---@field data OrbValue

---An export or result callback receives the original host event's context.
---@class OrbCallContext: OrbUIEvent
---@field thread? OrbThread Present when a highlight triggered the call.
---@field buffer? string Present when an ordinary edit triggered the call.
---@field revision? integer Revision of the edited document.

---@class OrbDescription
---@field desc? string

---Opaque handle for this command, prefix callback or view factory. Opening or returning it consumes it.
---@class OrbBuffer

---@class OrbBufferOptions
---@field text? string Initial text for a new document only.
---@field editable? boolean Defaults to true. Set false for read-only text or a selectable region view.

---@class OrbBufferMapping: OrbDescription
---@field buffer OrbBuffer

---@class OrbBufferCursor
---@field line string Current logical line without its newline.
---@field row integer One-based logical line number.
---@field column integer One-based grapheme position in the line.

---@alias OrbBufferCallback fun(cursor: OrbBufferCursor): string?

---One replacement relative to the original draft. Use zero-based UTF-8 byte offsets.
---@class OrbDraftEdit
---@field start integer Inclusive grapheme boundary.
---@field finish integer Exclusive grapheme boundary.
---@field text string UTF-8 replacement. Use an empty string to delete.

---Valid only in this foreground callback for this draft revision. See :help orb.draft.
---Missing permission returns nil and an error. Invalid or stale operations abort the callback.
---Text edits use the original byte offsets and commit together as one undo step.
---@class OrbDraft
---@field read fun(self: OrbDraft, start?: integer, finish?: integer): string?, string? With read, fetch a range or omit both offsets for the whole draft. Up to 64 KiB.
---@field selection fun(self: OrbDraft): integer?, integer|string With read, get start and finish. Equal offsets indicate the caret.
---@field select fun(self: OrbDraft, start: integer, finish: integer): boolean?, string? With edit, move the selection in this view.
---@field insert fun(self: OrbDraft, at: integer, text: string): boolean?, string? With edit, insert at a grapheme boundary.
---@field replace fun(self: OrbDraft, start: integer, finish: integer, text: string): boolean?, string? With edit, replace a half-open range.
---@field edit fun(self: OrbDraft, edits: OrbDraftEdit[]): boolean?, string? With edit, apply disjoint ranges. Up to 64 edits and 64 KiB of replacements per callback.
---@field submit fun(self: OrbDraft): boolean?, string? With submit, request a send for an existing thread's first prompt or reply. Use a separate callback from edits.

---@alias OrbHighlight
---| '"Normal"'
---| '"Title"'
---| '"Accent"'
---| '"Comment"'
---| '"Visual"'
---| '"Success"'
---| '"Warning"'
---| '"Error"'

---Valid during one render. Rows and columns start at one and use terminal cells.
---@class OrbCanvas
---@field width integer Width of the drawing area.
---@field height integer Height of the drawing area excluding the mode line.
---@field text fun(self: OrbCanvas, row: integer, column: integer, text: string, highlight?: OrbHighlight) Draw one clipped line. The default highlight is Normal.
---@field buffer fun(self: OrbCanvas, row: integer, column: integer, width: integer, height: integer) Place the native editor exactly once.

---One selectable rectangle in logical terminal cells. See :help regions.
---@class OrbRegion
---@field id string Stable ID. Bound items use the full execution_host/thread_id address.
---@field thread? integer One-based index into the view's original threads array for a bound item.
---@field row integer One-based top row.
---@field column integer One-based left column.
---@field width integer
---@field height integer
---@field highlight OrbHighlight Applied while selected.

---A fresh copy for one local mapping. Return a listed ID to select it or nil to stay.
---@class OrbRegionContext
---@field selected? string Nil when no item is selected.
---@field regions OrbRegion[] In declaration order, including off-screen items.
---@field threads? OrbPickerThread[] A fresh copy of the summaries used to draw this layout when threads = true.
---@field query? string Committed filter text when filter = true.
---@field width integer Visible columns.
---@field height integer Visible rows excluding the mode line.

---@alias OrbRegionCallback fun(view: OrbRegionContext): string?

---Valid during one draw. Items may extend beyond the visible area.
---@class OrbRegionCanvas
---@field width integer Visible columns.
---@field height integer Visible rows excluding the mode line.
---@field text fun(self: OrbRegionCanvas, row: integer, column: integer, text: string, highlight?: OrbHighlight) Draw one line at a one-based cell position.
---@field title fun(self: OrbRegionCanvas, thread: OrbDashboardThread, row: integer, column: integer, width: integer, highlight?: OrbHighlight) Ask Orbmux to draw the operator title for a dashboard snapshot row. Returns no text.
---@field region fun(self: OrbRegionCanvas, id: string, row: integer, column: integer, width: integer, height: integer, highlight?: OrbHighlight): boolean Register a rectangle and return whether it is selected. Live views reserve slash in IDs for thread addresses.

---Only available with threads = true. Press Enter to open a selected online thread.
---@class OrbLiveCanvas: OrbRegionCanvas
---@field thread fun(self: OrbLiveCanvas, index: integer, row: integer, column: integer, width: integer, height: integer, highlight?: OrbHighlight): boolean Bind a one-based snapshot index. Returns whether the thread is selected.

---@alias OrbRegionDraw fun(canvas: OrbRegionCanvas)
---@alias OrbLiveDraw fun(canvas: OrbLiveCanvas, threads: OrbPickerThread[], query?: string)

---@alias OrbPanelMode "active"|"hosts"|"sessions"|"members"
---@alias OrbPanelAction "next"|"previous"|"new"|"pairs"|"sessions"|"panels"|"archives"|"back"
---@class OrbPanelPage
---@field empty string Empty page label, up to 256 bytes.
---@field title? string Heading for this page.
---@field empty_session? string Empty session or host label.
---@field keys? table<string, OrbPanelAction> Up to 32 individual characters, Tab or Esc.
---@field hints? string[] Ordered shortcut labels. See :help bundled-dashboard.
---@field activity? boolean Include activity on thread rows.
---@field model? boolean Include the model when it fits.

---@class OrbPanelOptions
---@field panels fun(mode: OrbPanelMode, archived: boolean): OrbPanelPage Compiled once per page during dashboard setup.

---Choose at most one drawing callback. Drafts are always private.
---@class OrbViewOptions
---@field render? fun(canvas: OrbCanvas, counts: OrbStatusCounts) Draw on open, resize or a change to the pane's online counts.
---@field regions? OrbRegionDraw|OrbLiveDraw Draw on open, resize, movement and changes to live summaries. Requires editable = false.
---@field threads? boolean Only with regions. Set true to pass the pane's visible thread summaries and enable canvas:thread.
---@field filter? boolean Requires threads = true. Reserve / for a local filter. Enter applies and Esc cancels.

---@class OrbThreadNext
---@field status OrbStatus

---@alias OrbProvider
---| '"command"'
---| '"codex"'
---| '"pi"'
---| '"claude-code"'
---| '"opencode"'
---| '"grok"'
---| '"muse"'
---| '"deepseek-harness"'
---| '"qwen-code"'
---| '"zcode"'
---| '"antigravity"'
---| '"hermes-agent"'
---| '"mimo-code"'

---@class OrbTeamMember
---@field work string One nonblank line of up to 512 characters.
---@field host? string Execution host ID. Defaults to the local orb.
---@field provider? OrbProvider Defaults to the chosen host's provider.

---@class OrbTeamPreview
---@field developer OrbTeamMember
---@field reviewer OrbTeamMember

---@class OrbThreadPanel
---@field title string
---@field filter fun(thread: OrbThread): boolean

---Counts of visible online threads in this pane's workspace. Absent statuses have count zero.
---@class OrbStatusCounts
---@field parked integer
---@field working integer
---@field waiting_for_you integer
---@field turn_finished integer
---@field failed integer
---@field interrupted integer
---@field ready_for_review integer
---@field done integer

---@class OrbPickerThread: OrbThread
---@field workspace_name string Workspace of the owning session, empty if unassigned.
---@field last_user_message? string Tail of the last user prompt that started a turn. Requires :Plug previews and an online thread.
---@field last_agent_message? string Tail of an ordinary agent message from a completed turn. Same permission, at most 256 Unicode code points.

---@class OrbPickerTab
---@field id string Opaque ID in this client.
---@field name string
---@field workspace_name string Empty if unassigned or unavailable to the invoking pane.
---@field session_name string Focused window's session, empty if unavailable to the invoking pane.
---@field active boolean
---@field windows integer Number of windows in this tab.

---@class OrbPickerEntry
---@field label string
---@field highlights? integer[] One-based Unicode code point positions in the label.
---@field preview? string[] Up to 32 lines. A thread row defaults to the thread address.

---@class OrbPickerRow: OrbPickerEntry
---@field index integer One-based index into the original threads or tabs array.

---@class OrbPickerChoice: OrbPickerEntry
---@field id string Stable, unique, nonblank UTF-8 string of up to 256 bytes without control characters.

---@class OrbPickerOptions
---@field title string
---@field prompt? string Defaults to "> ".
---@field query? string Initial editable query, empty by default.

---@class OrbThreadPicker: OrbPickerOptions
---@field items fun(threads: OrbPickerThread[], query: string): OrbPickerRow[]

---@class OrbTabPicker: OrbPickerOptions
---@field items fun(tabs: OrbPickerTab[], query: string): OrbPickerRow[]

---@class OrbPicker: OrbPickerOptions
---@field items fun(threads: OrbPickerThread[], query: string): OrbPickerChoice[] Up to 4096 choices.
---@field on_select fun(id: string) Enter closes the picker and calls this once. A canceled picker skips it.

---Plain data copied between eligible instances during a named reload.
---@class OrbSnapshot
---@field version integer Positive schema version chosen by the plugin.
---@field [string] OrbValue

---@class OrbLifecycle
---@field on_load? fun() Run after setup, before restoration.
---@field on_save? fun(): OrbSnapshot? Return a bounded snapshot or nil for a clean start.
---@field on_restore? fun(old: OrbSnapshot) Restore a copy before rebuilding views.
---@field on_unload? fun() Clean up a retired instance once.

---Plain UTF-8 data, finite numbers, booleans, dense arrays or string-keyed objects.
---@alias OrbStoredValue boolean|number|string|table

---@class OrbStorageRead
---@field status "present"|"missing"|"deleted"|"unavailable"|"loading"
---@field fresh boolean False while loading, unavailable, stale or awaiting a shared receipt.
---@field offline? boolean Shared reads use a previously authorized local snapshot during a connection failure.
---@field pending? integer Ordered local edits for this key, including any blocked edits.
---@field blocked? "access"|"conflict"|"uncertain"|"rejected" Reason delivery stopped for this key.
---@field stale? boolean Shared copy is at least 200 ms old or needs a new snapshot after a revision gap.
---@field revision integer Last confirmed revision. Missing starts at zero. Pending edits keep their base revision.
---@field error? string Explanation of an unavailable read.

---@class OrbStorageWrite
---@field status "committed"|"pending"|"conflict"|"rejected" Only shared writes can be pending.
---@field fresh boolean Only "committed" confirms a save.
---@field revision integer Confirmed base while pending, new revision on success or winning revision on conflict.
---@field error? string

---@alias OrbStorageCancel fun()

---@alias OrbConflictPolicy "manual"|"local"|"remote"|"custom"

---Immutable input for one conflicting key. A missing base has revision zero.
---@class OrbStorageConflict
---@field key string
---@field pending integer Number of unconfirmed edits after receipt recovery.
---@field base? OrbStoredValue Last confirmed value.
---@field local_value? OrbStoredValue Result of the entire local sequence.
---@field remote_value? OrbStoredValue Current daemon value.
---@field base_revision integer
---@field remote_revision integer
---@field base_deleted boolean
---@field local_deleted boolean
---@field remote_deleted boolean

---@class OrbStorageDelete
---@alias OrbConflictResolver fun(conflict: OrbStorageConflict): OrbStoredValue|OrbStorageDelete|nil

---@class Orb
---@field api_version integer The supported major version, currently 1.
orb = { buf = {}, dashboard = {}, dev = {}, draft = {}, keymap = {}, log = {}, storage = { workspace = {}, daemon = {} }, team = {}, thread = {}, ui = {}, view = {} }

---Read a copy from this profile and plugin source. A stored false is present.
---Drawing and watch callbacks see the cached snapshot.
---@param key string UTF-8, 1 to 128 bytes, no control characters.
---@return OrbStoredValue? value
---@return OrbStorageRead meta
function orb.storage.get(key) end

---Save one local preference. Up to eight writes per invocation. Read again on conflict.
---@param key string
---@param value OrbStoredValue Up to 16 KiB of JSON, 256 values and depth 8.
---@param expected_revision? integer Defaults to the last observed revision or zero for an unseen key.
---@return OrbStorageWrite result
function orb.storage.set(key, value, expected_revision) end

---Record a deletion using the same revision check as set.
---@param key string
---@param expected_revision? integer Zero requires a never-written key.
---@return OrbStorageWrite result
function orb.storage.delete(key, expected_revision) end

---Observe the initial snapshot and ordered changes asynchronously. Bursts may coalesce.
---Register at load, in a view factory or in an action. View-local watches stop on close.
---Keep this callback read-only. Call stop() to cancel. Repeated stops are safe.
---@param key string
---@param callback fun(value: OrbStoredValue?, meta: OrbStorageRead)
---@return OrbStorageCancel? stop
---@return string? error
function orb.storage.watch(key, callback) end

---Read the reviewed named workspace in a dedicated :Plug storage view.
---A factory or mapping refreshes the key. Drawing and watch callbacks use the cached copy.
---Before the first watched snapshot arrives, a cached read returns nil with status "loading".
---Unbound or mismatched scopes return nil with status "unavailable".
---@param key string
---@return OrbStoredValue? value
---@return OrbStorageRead meta
function orb.storage.workspace.get(key) end

---Requires read/write access for this named workspace and a view-local mapping.
---A pending result confirms local persistence only. Call get to display the pending value.
---@param key string
---@param value OrbStoredValue
---@param expected_revision? integer Defaults to the last observed revision or zero.
---@return OrbStorageWrite result
function orb.storage.workspace.set(key, value, expected_revision) end

---Delete a key in this named workspace with the same checks as set.
---@param key string
---@param expected_revision? integer
---@return OrbStorageWrite result
function orb.storage.workspace.delete(key, expected_revision) end

---Watch a key in the reviewed workspace from the named view factory or a local mapping.
---The initial snapshot, newer revisions and changes to offline or pending state redraw the view.
---Callbacks can read cached values and cancel watches. Call stop() to cancel early.
---@param key string
---@param callback fun(value: OrbStoredValue?, meta: OrbStorageRead)
---@return OrbStorageCancel? stop
---@return string? error
function orb.storage.workspace.watch(key, callback) end

---Return this sentinel from a resolver to request a deletion. Nil defers to the operator.
---@type OrbStorageDelete
orb.storage.workspace.DELETE = {}

---Choose the workspace default or override one key. Register during setup or in a view factory.
---@param policy OrbConflictPolicy Defaults to manual.
---@param key? string An explicit key takes precedence over the namespace.
---@return boolean? ok
---@return string? error
function orb.storage.workspace.conflict_policy(policy, key) end

---Set the workspace resolver and select custom as the default. Use a pure Lua function
---without captured variables. Return one plain value, orb.storage.workspace.DELETE or nil.
---@param callback OrbConflictResolver
---@return boolean? ok
---@return string? error
function orb.storage.workspace.on_conflict(callback) end

---Read the reviewed daemon-wide namespace in a dedicated :Plug storage view.
---A factory or mapping refreshes the key. Drawing and watch callbacks use the cached copy.
---Before the first watched snapshot arrives, a cached read returns nil with status "loading".
---Unbound or mismatched scopes return nil with status "unavailable".
---@param key string
---@return OrbStoredValue? value
---@return OrbStorageRead meta
function orb.storage.daemon.get(key) end

---Requires read/write access for this daemon-wide namespace and a view-local mapping.
---A pending result confirms local persistence only. Call get to display the pending value.
---@param key string
---@param value OrbStoredValue
---@param expected_revision? integer Defaults to the last observed revision or zero.
---@return OrbStorageWrite result
function orb.storage.daemon.set(key, value, expected_revision) end

---Delete a key in this daemon-wide namespace with the same checks as set.
---@param key string
---@param expected_revision? integer
---@return OrbStorageWrite result
function orb.storage.daemon.delete(key, expected_revision) end

---Watch a key in the reviewed daemon from the named view factory or a local mapping.
---The initial snapshot, newer revisions and changes to offline or pending state redraw the view.
---Callbacks can read cached values and cancel watches. Call stop() to cancel early.
---@param key string
---@param callback fun(value: OrbStoredValue?, meta: OrbStorageRead)
---@return OrbStorageCancel? stop
---@return string? error
function orb.storage.daemon.watch(key, callback) end

---Return this sentinel from a resolver to request a deletion. Nil defers to the operator.
---@type OrbStorageDelete
orb.storage.daemon.DELETE = {}

---Choose the daemon namespace default or override one key. Register during setup or in a view factory.
---@param policy OrbConflictPolicy Defaults to manual.
---@param key? string An explicit key takes precedence over the namespace.
---@return boolean? ok
---@return string? error
function orb.storage.daemon.conflict_policy(policy, key) end

---Set the client-side resolver and select custom as the default. Use a pure Lua function
---without captured variables. Return one plain value, orb.storage.daemon.DELETE or nil.
---@param callback OrbConflictResolver
---@return boolean? ok
---@return string? error
function orb.storage.daemon.on_conflict(callback) end

---Expose 1 to 32 plain data tables or Lua functions once during loading or setup.
---Use :Lua NAME in an approved local development plugin or the playground.
---Edits affect the running instance. Expose only public state and helpers. See :help orb.dev.expose.
---@param exports table<string, table|function> Names available directly inside the live console.
function orb.dev.expose(exports) end

---Record a public detail in this client's :Messages history. See :help orb.log.
---@param message string
function orb.log.debug(message) end

---Record a public milestone in :Messages. Private callbacks cannot publish text.
---@param message string
function orb.log.info(message) end

---Record a recoverable issue in :Messages. Omit callback inputs and secrets.
---@param message string
function orb.log.warn(message) end

---Record a public failure in :Messages and continue running the callback.
---@param message string
function orb.log.error(message) end

---Register optional hooks once per plugin instance while loading or in setup.
---Named reloads transfer state, including saves watched by :Plug dev NAME. See :help orb.lifecycle.
---@param hooks OrbLifecycle
function orb.lifecycle(hooks) end

---Register during plugin loading or setup. Built-ins such as Inspect and Messages take priority.
---Use desc to make the command searchable in :Commands.
---@param name string
---@param callback fun()
---@param options? OrbDescription
function orb.command(name, callback, options) end

---Declare a named document for this plugin in the current client.
---Scratch shares text and undo history across views. See :help scratch.
---@param name string
---@param options? OrbBufferOptions
---@return OrbBuffer
function orb.buf.get_or_create(name, options) end

---Read the pane's scoped rows from a dashboard renderer, mapping or command.
---@param mode? "active"|"archived" Defaults to active.
---@return OrbDashboardSnapshot
function orb.dashboard.snapshot(mode) end

---Stage one request from a foreground dashboard command or mapping. Orbmux handles input and confirmation.
---@overload fun(action: "workspace.select"|"workspace.rename", target: OrbDashboardWorkspace): boolean
---@overload fun(action: "session.select"|"session.rename"|"session.membership"|"session.archive"|"session.restore"|"session.delete", target: OrbDashboardSession): boolean
---@overload fun(action: "thread.create", target: OrbDashboardSession, host?: OrbDashboardHost): boolean
---@overload fun(action: "thread.open"|"thread.rename"|"thread.pair"|"thread.archive"|"thread.restore", target: OrbDashboardThread): boolean
---@param action "workspace.browse"|"workspace.create"|"session.create"
---@return boolean staged
function orb.dashboard.request(action) end

---Get the current private draft from a granted command or prefix callback.
---The user reviews read, edit and submit permissions independently with :Plug draft.
---@return OrbDraft? draft
---@return string? error
function orb.draft.current() end

---Open from a command or prefix callback after declaring local mappings. See :help placement.
---@param buffer OrbBuffer
---@param options? OrbViewOptions
function orb.view.open(buffer, options) end

---Register a plugin-local view at load time. Return a fresh buffer and optional view options.
---Orbmux calls the factory for each open window on named reload without replaying the opening command.
---@param name string Stable factory name, independent of the document name.
---@param factory fun(): OrbBuffer, OrbViewOptions?
function orb.view.define(name, factory) end

---Call inside a named view or dashboard factory to key per-view state.
---@return string id Opaque identity stable across named reloads of this open view.
function orb.view.id() end

---Open this plugin's named view from a command or prefix callback. The user controls placement.
---@param name string Name registered with orb.view.define.
function orb.view.show(name) end

---Map a prefix key at load time or a local Normal key before opening a view.
---Return a replacement line in an editable buffer, a region ID in a selectable view or nil to stay.
---@param lhs string Example `<prefix>W` or one local Normal mode character.
---@param rhs OrbBufferCallback|OrbRegionCallback|string|fun() Prefix keys accept a command like `<cmd>Waiting<cr>` or a function with no arguments.
---@param options? OrbBufferMapping|OrbDescription Set buffer for a local mapping.
function orb.keymap.set(lhs, rhs, options) end

---The three original client events keep their v1 callback signatures.
---Use the personal script chosen by plug.connect for scoped events.
---Only the personal script chosen by plug.attach can decide what opens on attachment.
---@overload fun(event: "DashboardEnter", callback: fun())
---@overload fun(event: "OrbAttached", callback: fun(event: OrbAttached): OrbAttachChoice)
---@overload fun(event: "ThreadSelected", callback: fun(event: OrbThreadSelected))
---@overload fun(event: "WindowFocused", callback: fun(event: OrbUIEvent))
---@overload fun(event: "BufferChanged", callback: fun(event: OrbBufferChanged))
---@overload fun(event: string, callback: fun(event: OrbCustomEvent))
---@param event "ThreadEnter"|"ThreadStatusChanged"
---@param callback fun(thread: OrbThread)
function orb.on(event, callback) end

---Register one operation inside a dashboard factory. The callback runs in the provider's Lua state.
---@param name string
---@param callback fun(value: OrbValue, event: OrbCallContext): OrbValue
function orb.export(name, callback) end

---Queue an operation on a named window in the originating tab.
---@param window string
---@param operation string
---@param value OrbValue
---@param callback? fun(result: OrbValue, event: OrbCallContext) Optional asynchronous result handler.
function orb.call(window, operation, value, callback) end

---Publish a custom event to the configured personal script.
---@param event string Exact plugin name followed by a colon and a topic, e.g. "notes.lua:Saved".
---@param data OrbValue
function orb.emit(event, data) end

---From a command or key callback, open the next matching thread in this pane's workspace.
---The client navigates after the callback succeeds. The current thread is skipped.
---@param options OrbThreadNext
function orb.thread.next(options) end

---Open an empty composer in the invoking pane from a command or key callback.
---The user chooses the provider and host and decides whether to save or send.
function orb.thread.compose() end

---Preview a proposed pair in the current session from a command or key callback.
---Read only. Creates no threads, pairs or turns.
---@param proposal OrbTeamPreview
function orb.team.preview(proposal) end

---Open a live panel in the invoking pane from a command or key callback.
---@param panel OrbThreadPanel
function orb.ui.threads(panel) end

---Register a dashboard during plugin loading or setup. See :help dashboard.
---Read the default with :help bundled-dashboard. In init.lua select a view with
---require("plug").dashboard({ plugin = "mine.lua", view = "dashboard" }) or disable the dashboard with require("plug").dashboard(false).
---The factory returns a fresh buffer handle and optional view options. Orbmux opens the view.
---@param name string Name selected by the user's Plug configuration.
---@param factory fun(): OrbBuffer, (OrbViewOptions|OrbPanelOptions)?
function orb.ui.dashboard(name, factory) end

---Register a conversation reader. See :help orb.ui.reader and :help bundled-reader.
---Select it independently in init.lua with require("plug").reader({ plugin = "mine.lua", view = "reader" }).
---Orbmux renders the transcript and owns decisions. A separate :Plug reader grant
---enables view.text for verified prompts, completed ordinary replies and submitted results.
---Each granted render uses a fresh Lua state. Handle nil and empty entries on every call.
---@param name string Name selected by the user's Plug configuration.
---@param render fun(view: OrbReaderView): OrbReaderRegion[]
function orb.ui.reader(name, render) end

---Register a prompt composer. See :help orb.ui.composer and :help bundled-composer.
---Select it in init.lua with require("plug").composer({ plugin = "write.lua", view = "composer" }).
---A layout can request control hints. Orbmux handles input, external edits and submission.
---@param name string Name selected by the user's Plug configuration.
---@param render fun(view: OrbComposerView): OrbComposerLayout
function orb.ui.composer(name, render) end

---Register at load time. Return one line of plain text for the pane width in terminal cells.
---The client calls the formatter when counts or width change. It cannot change focus.
---@param formatter fun(counts: OrbStatusCounts, width: integer): string
function orb.ui.statusline(formatter) end

---Open an interactive panel. Return one row per match in display order.
---Check for this function before use on older v1 clients.
---@param panel OrbThreadPicker
function orb.ui.thread_picker(panel) end

---Search this client's open tabs. Enter switches to the layout at the original tab index.
---Check for this function before use on older v1 clients.
---@param panel OrbTabPicker
function orb.ui.tab_picker(panel) end

---Pick a plugin-defined choice. The selection callback can open another picker or view.
---Check for this function before use on older v1 clients.
---@param panel OrbPicker
function orb.ui.picker(panel) end
