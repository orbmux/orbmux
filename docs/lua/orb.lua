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

---A copy of a visible thread summary. Identify a thread by execution_host and thread_id together.
---@class OrbThread
---@field execution_host string
---@field thread_id string
---@field session_host string
---@field session_id string
---@field thread_name string
---@field session_name string
---@field provider? string
---@field status OrbStatus
---@field pending_request? "question"|"approval" Request kind only.
---@field online boolean

---@class OrbDescription
---@field desc? string

---Opaque handle for the current command or prefix callback. Opening consumes it.
---@class OrbBuffer

---@class OrbBufferOptions
---@field text? string Initial text for a new document only.
---@field editable? boolean Defaults to true. Set false for a read-only view without local mappings.

---@class OrbBufferMapping: OrbDescription
---@field buffer OrbBuffer

---@class OrbBufferCursor
---@field line string Current logical line without its newline.
---@field row integer One-based logical line number.
---@field column integer One-based grapheme position in the line.

---@alias OrbBufferCallback fun(cursor: OrbBufferCursor): string?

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

---AgentBoard draws online totals around a read-only title. See :help board.
---The renderer cannot navigate or read the document. Use orb.ui.thread_picker for individual threads.
---@class OrbViewOptions
---@field render? fun(canvas: OrbCanvas, counts: OrbStatusCounts) Draw on open, resize or a change to the pane's online counts.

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

---@class OrbPickerRow
---@field index integer One-based index into the original threads array.
---@field label string
---@field highlights? integer[] One-based Unicode code point positions in the label.
---@field preview? string[] Up to 32 lines. Defaults to the thread address.

---@class OrbThreadPicker
---@field title string
---@field prompt? string Defaults to "> ".
---@field query? string Initial editable query, empty by default.
---@field items fun(threads: OrbPickerThread[], query: string): OrbPickerRow[]

---@class Orb
---@field api_version integer The supported major version, currently 1.
orb = { buf = {}, keymap = {}, team = {}, thread = {}, ui = {}, view = {} }

---Register during plugin loading or setup. Commands, help, NextWaiting, Plug and ThreadNew are reserved.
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

---Open where the user prefers after declaring any local mappings. See :help placement.
---@param buffer OrbBuffer
---@param options? OrbViewOptions
function orb.view.open(buffer, options) end

---Map a prefix key at load time or a Normal key before opening an editable buffer.
---A buffer callback returns a replacement line or nil to leave the line unchanged.
---@param lhs string Example `<prefix>W` or one local Normal mode character.
---@param rhs OrbBufferCallback|string|fun() Only buffer callbacks receive a cursor. Prefix keys accept a command like `<cmd>Waiting<cr>` or a function with no arguments.
---@param options? OrbBufferMapping|OrbDescription Set buffer for a local mapping.
function orb.keymap.set(lhs, rhs, options) end

---Thread events span all visible panes in this client.
---@overload fun(event: "DashboardEnter", callback: fun())
---@param event "ThreadEnter"|"ThreadStatusChanged"
---@param callback fun(thread: OrbThread)
function orb.on(event, callback) end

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

---Register at load time. Return one line of plain text for the pane width in terminal cells.
---The client calls the formatter when counts or width change. It cannot change focus.
---@param formatter fun(counts: OrbStatusCounts, width: integer): string
function orb.ui.statusline(formatter) end

---Open an interactive panel. Return one row per match in display order.
---Check for this function before use on older v1 clients.
---@param panel OrbThreadPicker
function orb.ui.thread_picker(panel) end
