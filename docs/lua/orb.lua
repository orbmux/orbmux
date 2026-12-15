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

---@class OrbStatusRight
---@field render fun(): string Return one line of plain text, up to 128 bytes.
---@field position? "top"|"bottom" Position of the status line. Defaults to "bottom".
---@field interval_ms? integer Refresh every 250–86400000 ms. Omit to render once.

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

---Register a right-aligned status item during plugin loading or setup.
---@param options OrbStatusRight
function orb.ui.status_right(options) end

---Open a live panel in the invoking pane from a command or key callback.
---@param panel OrbThreadPanel
function orb.ui.threads(panel) end
