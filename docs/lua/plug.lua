---@meta

---Personal or distributed Plug configuration. See :help distributions and :help sharing.
local plug = {}

---@class OrbDistributionSpec
---@field distribution string Git source for a configuration repository. See :help distributions.
---@field branch? string Choose at most one of branch, tag or commit.
---@field tag? string Git tag to review.
---@field commit? string Full Git commit ID.

---@class OrbPluginSpec
---@field dev? boolean Watch Lua edits in an approved local dir. Defaults to false. See :help dev.
---@field inherit? boolean Set false to replace this plugin's settings and dependencies from earlier configuration roots. Defaults to true.
---@field resolve? boolean Set true on a personal top-level declaration to select its source. For version conflicts also specify branch, tag or commit. See :help resolution.
---@field api? integer Required client API major, a positive integer matching orb.api_version.
---@field [1]? string Git source, for example "team/kanban".
---@field url? string Explicit Git URL instead of a positional source.
---@field dir? string Relative to the config directory, or an absolute path.
---@field name? string Local alias used by roles and Plug.
---@field main? string Lua module used for setup.
---@field opts? table Data passed to the module's setup function.
---@field cmd? string|string[] Commands that load the plugin.
---@field keys? OrbPluginKey[] Prefix mappings that load the plugin.
---@field event? string|string[] Events that load the plugin.
---@field dependencies? (string|OrbPluginSpec)[] Load before the declaring plugin.
---@field enabled? boolean Set false to disable a declaration.
---@field pin? boolean Keep the installed version on update.
---@field branch? string Tracking branch. Choose at most one of branch, tag or commit.
---@field tag? string Fixed Git tag.
---@field commit? string Full Git commit ID.

---@class OrbPluginKey
---@field [1] string Prefix chord such as "<prefix>K".
---@field [2] string Command target such as "<cmd>Kanban<cr>".
---@field desc? string Label for the mapping.

---@class OrbPluginImport
---@field import string Module directory relative to this configuration's lua/ directory.

---@param plugins string|(string|OrbPluginSpec|OrbDistributionSpec|OrbPluginImport)[]
function plug.setup(plugins) end

---@class OrbProvider
---@field plugin string Plug name or unique script filename under plugin/.
---@field view string Name registered by this plugin.

---@param role OrbProvider|false|"bundled" Use "bundled" to restore the built-in provider or false to disable the role.
function plug.dashboard(role) end

---@param role OrbProvider|false|"bundled" Use "bundled" to restore the built-in provider or false to disable the role.
function plug.reader(role) end

---@param role OrbProvider|false|"bundled" Use "bundled" to restore the built-in provider or false to disable the role.
function plug.composer(role) end

---@class OrbWindow: OrbProvider
---@field name string Unique within a layout.
---@field size? integer

---@class OrbSplit
---@field rows? (OrbWindow|OrbSplit)[]
---@field columns? (OrbWindow|OrbSplit)[]
---@field size? integer

---@class OrbLayout: OrbSplit
---@field focus? string Initial window.
---@field keys? table<string,string> Prefix chords and window actions.

---@param layout OrbLayout|OrbWindow
function plug.layout(layout) end

---@param rules table<string, "current"|"split"|"vsplit"|"popup">
function plug.place(rules) end

---@param tabs { name?: string, keys?: table<string,string> }
function plug.tabs(tabs) end

---@alias OrbStatusSegment string|{ count: OrbStatus }|{ formatter: true }

---@class OrbRoleStyle
---@field highlights? table<"Title"|"Accent"|"StatusLine",string>
---@field statusline? OrbStatusSegment[]|false

---@class OrbWindowStyle
---@field highlights? table<OrbHighlight|"StatusLine",string>
---@field statusline? OrbStatusSegment[]|false
---@field keys? table<string,string|false> Map a character to an original key, or false to unmap it.

---@class OrbInterfaceStyle
---@field dashboard? OrbWindowStyle
---@field windows? table<string,OrbWindowStyle>
---@field reader? OrbRoleStyle
---@field composer? OrbRoleStyle

---@param styles OrbInterfaceStyle
function plug.style(styles) end

---@class OrbConnections
---@field script string Filename under plugin/ in the configuration declaring this policy.
---@field reader? string Window that follows committed opens.
---@field allow? table<string,string[]>

---@param connections OrbConnections
function plug.connect(connections) end

---@class OrbAttachment
---@field script string Filename under plugin/ in the configuration declaring this policy.
---@field layouts? table<string,OrbLayout|OrbWindow>

---@param policy OrbAttachment
function plug.attach(policy) end

return plug
