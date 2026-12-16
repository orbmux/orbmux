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

---@class OrbThreadPanel
---@field title string
---@field filter fun(thread: OrbThread): boolean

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
orb = { keymap = {}, ui = {} }

---Register during plugin loading or setup. Plug is reserved.
---@param name string
---@param callback fun()
---@param options? OrbDescription
function orb.command(name, callback, options) end

---Map a single key after the current prefix in navigation mode.
---@param lhs string Example `<prefix>W`
---@param rhs string|fun() Example `<cmd>Waiting<cr>` or a callback.
---@param options? OrbDescription
function orb.keymap.set(lhs, rhs, options) end

---Thread events span all visible panes in this client.
---@overload fun(event: "DashboardEnter", callback: fun())
---@param event "ThreadEnter"|"ThreadStatusChanged"
---@param callback fun(thread: OrbThread)
function orb.on(event, callback) end

---Open a live panel in the invoking pane from a command or key callback.
---@param panel OrbThreadPanel
function orb.ui.threads(panel) end

---Open an interactive panel. Return one row per match in display order.
---Check for this function before use on older v1 clients.
---@param panel OrbThreadPicker
function orb.ui.thread_picker(panel) end
