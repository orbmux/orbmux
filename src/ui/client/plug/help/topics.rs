//! Short offline references. Each example is the actual file shipped in the checkout.
pub(super) struct Topic {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub summary: &'static str,
    pub body: &'static str,
    pub example: Example,
}

#[derive(Clone, Copy)]
pub(super) struct Example {
    pub path: &'static str,
    pub text: &'static str,
}

macro_rules! example {
    ($path:literal) => {
        Example {
            path: $path,
            text: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path)),
        }
    };
}

const WAITING: Example = example!("examples/waiting.orbmux/plugin/waiting.lua");
const FINDER: Example = example!("examples/finder.orbmux/plugin/finder.lua");
const STATUS: Example = example!("examples/statusline.orbmux/plugin/statusline.lua");
const RECENT: Example = example!("examples/recent.orbmux/plugin/recent.lua");
const SCRATCH: Example = example!("examples/scratch.orbmux/plugin/scratch.lua");
const WORKLOG: Example = example!("examples/worklog.orbmux/plugin/worklog.lua");

pub(super) const TOPICS: &[Topic] = &[
    Topic {
        name: "getting-started",
        aliases: &["start", "plugins", "plugin", "help"],
        summary: "Write your first plugin",
        body: "1. Run :Plug health to find your config directory. The default is ~/.config/orbmux.
2. Save the example as plugin/waiting.lua there.
3. In a normal client, run :Plug reload and then :Waiting. Select a row and press Enter to open it.

Open :Commands to find commands by name or description. In --clean mode, use :help or test from the shell. User plugins stay disabled.

See also  neovim, fixtures, reload",
        example: WAITING,
    },
    Topic {
        name: "neovim",
        aliases: &["completion", "luals", "lua_ls", "nvim", "lua-language-server"],
        summary: "LuaLS completion",
        body: r#"Add .luarc.json at your plugin project root. Replace /path/to/orbmux with the absolute path to the Orbmux checkout.

{
  "runtime.version": "Lua 5.1",
  "workspace.library": [
    "/path/to/orbmux/docs/lua"
  ]
}

Open a Lua file in Neovim with LuaLS attached.
Type orb.ui. in insert mode.
Press Ctrl-X Ctrl-O for statusline and thread_picker.

Using nvim --clean? Start it in the project root with lua-language-server on PATH, then run this in Neovim.

:lua vim.lsp.start({ name = "lua_ls", cmd = { "lua-language-server" }, root_dir = vim.fn.getcwd() })

See also  lua, fixtures, reload"#,
        example: example!("docs/lua/orb.lua"),
    },
    Topic {
        name: "fixtures",
        aliases: &["fixture", "test", "plug test", "orbmux plug test"],
        summary: "Test without a daemon",
        body: r#"Run these in a shell from the Orbmux checkout.

orbmux plug test examples/finder.orbmux \
  --fixture examples/fixtures/pane.json \
  --command Find

The literal query v1.2 returns devbox/review. Try --query build to override it.

orbmux plug test examples/statusline.orbmux \
  --fixture examples/fixtures/pane.json \
  --statusline --width 16

Expect W2 ?1. Omit --width for 2 working · 1 waiting at the fixture's width of 50.

Pass one plugin directory or .lua file. Choose --command NAME, --key '<prefix>T' or --statusline. The JSON fixture supplies threads, query and width. Each thread needs execution_host and thread_id.

Success prints JSON and leaves proposed actions unapplied. A callback failure exits unsuccessfully with file and line. Use synthetic data.

See also  literal-search, orb.team.preview, reload"#,
        example: example!("examples/fixtures/pane.json"),
    },
    Topic {
        name: "reload",
        aliases: &["plug", "plug reload", "health", "plug health", "errors", "debug"],
        summary: "Reload and debug",
        body: "Run :Plug reload after editing a personal script or local checkout. Run the command again to exercise its callbacks. Use :Plug health in the same client for the plugin, callback, relative file, line and message.

A broken reload can keep the previous version running. Each client remembers up to 32 callback failures. Repeated errors share a count. Replacing a plugin clears its old errors.

For recovery, start orbmux --clean. Fix the file, then open a normal client to load user Lua.

See also  getting-started, fixtures",
        example: WAITING,
    },
    Topic {
        name: "lua",
        aliases: &["sandbox", "restricted lua", "library", "require", "limits"],
        summary: "Restricted Lua 5.1",
        body: "Each plugin has its own Lua state, a 16 MiB memory limit and a 100 ms execution budget.

Available globals include _G, _VERSION, assert, error, ipairs, next, pairs, select, tonumber, tostring, type, unpack, math, table and string.

The string library omits string.dump, string.find, string.gfind, string.gmatch, string.gsub and string.match. Use string.sub for literal search.

string.rep accepts 0 to 1048576 repeats. Explicit positions in table.insert must be between 1 and #t + 1. File, process, network and debug APIs, protected calls, coroutines and native modules are unavailable.

require reads Lua source under lua/ in the plugin or a declared dependency. Review code before loading it.

See also  literal-search, fixtures",
        example: FINDER,
    },
    Topic {
        name: "literal-search",
        aliases: &["literal search", "literal", "string.find", "string.sub", "finder", "find"],
        summary: "Find literal text",
        body: "The restricted library omits string.find even with the plain flag. Use string.sub to compare slices. The finder loops over byte positions and folds ASCII case with lower().

for i = 1, #text - #query + 1 do
  if text:sub(i, i + #query - 1) == query then
    return true
  end
end

Try the v1.2 query in the sample fixture.

See also  orb.ui.thread_picker, lua, fixtures",
        example: FINDER,
    },
    Topic {
        name: "orb.ui.statusline",
        aliases: &["statusline", "status line", "formatter", "counts", "OrbStatusCounts"],
        summary: "Live status counts",
        body: "orb.ui.statusline(formatter)

Register function(counts, width) at load time. Return one string. counts.working and counts.waiting_for_you include visible online threads in this pane's workspace. Every status has a count, including zero.

Width is measured in terminal cells. Orbmux clips the text to fit. Changes to counts or width trigger another call. The first loaded formatter wins.

See also  threads, fixtures, reload",
        example: STATUS,
    },
    Topic {
        name: "orb.ui.thread_picker",
        aliases: &["picker", "thread_picker", "OrbThreadPicker", "OrbPickerRow", "items"],
        summary: "Search and preview",
        body: "orb.ui.thread_picker({
  title = \"Find threads\",
  items = function(threads, query)
    return {}
  end,
})

From a command or mapping, supply a title and an items(threads, query) function. The prompt and initial query are optional. Items refresh as the text or visible threads change.

Return an array of OrbPickerRow tables. Each needs a label and a unique one-based index into the original threads array. Keep indices when sorting. Optional highlights are one-based Unicode code point positions. preview holds up to 32 lines.

See also  literal-search, threads, fixtures",
        example: FINDER,
    },
    Topic {
        name: "orb.ui.threads",
        aliases: &["panel", "filter", "OrbThreadPanel", "waiting"],
        summary: "Filter visible threads",
        body: "orb.ui.threads({
  title = \"Online\",
  filter = function(t) return t.online end,
})

Open a panel from a command or mapping. Set title to a string. Return true from filter(thread) to include that visible thread. Check thread.online to omit offline rows.

The client owns selection and navigation. Enter opens a reader and Backspace returns to the panel.

See also  threads, orb.ui.thread_picker",
        example: WAITING,
    },
    Topic {
        name: "threads",
        aliases: &["OrbThread", "OrbStatus", "OrbPickerThread", "summary", "statuses"],
        summary: "Fields and statuses",
        body: "Identify a thread with execution_host and thread_id together. Other fields are thread_name, session_host, session_id, session_name, online, status and the optional provider and pending_request (question or approval).

Only a picker receives workspace_name. Drafts and message bodies stay private.

OrbStatus values
parked, working, waiting_for_you, turn_finished, failed, interrupted, ready_for_review, done

See also  orb.ui.statusline, orb.on",
        example: FINDER,
    },
    Topic {
        name: "orb.command",
        aliases: &["command", "commands", "OrbDescription"],
        summary: "Register a command",
        body: "orb.command(name, callback, options)

Register during loading or setup. Start the name with an ASCII letter and use letters, digits or underscores. Commands, help, NextWaiting, Plug and ThreadNew are reserved.

Pass a function with no arguments. Set options.desc to make it searchable in :Commands. Run the example with :Waiting.

See also  orb.keymap.set, orb.ui.threads",
        example: WAITING,
    },
    Topic {
        name: "orb.keymap.set",
        aliases: &["keymap", "mapping", "prefix", "shortcut", "OrbBufferCallback"],
        summary: "Map a prefix or buffer key",
        body: "orb.keymap.set(lhs, rhs, options)

Use <prefix> followed by one key, such as <prefix>R. The target can be a function or a command like <cmd>NextReview<cr>. Set options.desc for a description.

The prefix follows tmux settings. Built-in keys take priority. Inspect active shortcuts in :Commands and conflicts in :Plug health.

For a local Normal key, pass a single character, a function and { buffer = notes } before orb.view.open(notes). The callback receives the current line and one-based row and grapheme column. Return a replacement string for one undoable edit or nil to leave the text alone. See :help scratch.",
        example: example!("examples/review.orbmux/plugin/review.lua"),
    },
    Topic {
        name: "orb.buf.get_or_create",
        aliases: &["scratch", "buffers", "orb.buf", "OrbBuffer", "OrbBufferOptions"],
        summary: "Edit a named scratchpad",
        body: "orb.buf.get_or_create(name, options)

Save the example as plugin/scratch.lua in your config directory. Run :Plug reload and :Scratch. Press i to type, Esc to return to Normal, t to toggle a task and u to undo. Press q to close the view.

Declare the buffer inside a command or prefix callback. Set text to seed a new document. Set editable to false for a read-only view. Attach local keys before calling orb.view.open in the same callback.

Text and undo history stay in this client until discard or exit. Run :Scratch in another pane for a second cursor. See :help orb.view.open for recovery and :help board for a read-only example.",
        example: SCRATCH,
    },
    Topic {
        name: "orb.view.open",
        aliases: &["orb.view", "Plug buffers", "OrbBufferCursor", "OrbBufferMapping"],
        summary: "Open or recover a buffer",
        body: "orb.view.open(buffer, options)

Open the named buffer where the user prefers. See :help placement. Each view has its own cursor, mode, selection and scroll. Opening consumes the handle. Request a fresh handle each time.

In Normal mode press : for commands. Reload detaches local keys. Run the plugin command again to restore them. Even if the plugin is gone, :Plug buffers lists your notes. Select with j/k and press Enter to reopen without callbacks. Close every view before pressing D then y to discard a document.

Pass { render = callback } to draw around the editor. See :help canvas.

See also  scratch, orb.keymap.set",
        example: SCRATCH,
    },
    Topic {
        name: "placement",
        aliases: &["plug.place", "popup", "split", "vsplit"],
        summary: "Choose where a plugin opens",
        body: r#"require("plug").place({ ["scratch.lua"] = "popup" })

Add one table to ~/.config/orbmux/init.lua. Use the filename for a personal script or the installed plugin name. Run :Plug reload, then open the buffer again.

current   use this pane (default)
split     open below
vsplit    open on the right
popup     center over this pane

Orbmux uses the current pane if space or pane controls are unavailable. Use your prefix and an arrow to switch panes. In Normal mode press q to close the view and return. Your notes stay in memory.

These settings apply to orb.view.open. See also  scratch, canvas"#,
        example: example!("examples/placement/init.lua"),
    },
    Topic {
        name: "canvas",
        aliases: &["worklog", "render", "OrbCanvas", "OrbViewOptions", "canvas:text", "canvas:buffer", "OrbHighlight", "highlights"],
        summary: "Draw around a buffer",
        body: "orb.view.open(notes, { render = render })

Save the example as plugin/worklog.lua. Run :Plug reload and :Worklog. Resize the pane to move the agent counts. Press ! in Normal mode to flag a line.

render(canvas, counts) runs on open, resize and changes to online status counts. Use canvas.width and canvas.height for available cells. Rows and columns start at one.

canvas:text(row, column, text, highlight) draws one line. Choose Normal (default), Title, Accent, Comment, Visual, Success, Warning or Error. Each frame allows 256 calls and 64 KiB of text.

Call canvas:buffer(row, column, width, height) exactly once. The native editor covers drawings inside its rectangle. Orbmux keeps the mode line and clips at the edges.

The canvas expires on return. A failed render leaves the plain editor available. Inspect :Plug health.

See also  scratch, board, orb.view.open, fixtures",
        example: WORKLOG,
    },
    Topic {
        name: "board",
        aliases: &["AgentBoard", "agent board", "read-only"],
        summary: "Show live counts in a read-only view",
        body: r#"Save the example as plugin/board.lua in your Orbmux config directory. Run :Plug reload and :AgentBoard. Press q to close.

The title is a read-only buffer. The canvas draws eight status counts for visible online threads. Waiting means a thread needs your input. Review means an agent submitted a result. Resize the pane to switch between one list and paired columns.

From the checkout, try this in a shell.

orbmux plug test examples/board.orbmux \
  --fixture examples/fixtures/pane.json \
  --command AgentBoard --width 120

Expect 3 online, 1 waiting and 2 working. For individual names and selection, see :help orb.ui.thread_picker.

See also  scratch, placement, canvas"#,
        example: example!("examples/board.orbmux/plugin/board.lua"),
    },
    Topic {
        name: "orb.on",
        aliases: &["events", "DashboardEnter", "ThreadEnter", "ThreadStatusChanged"],
        summary: "Listen for events",
        body: "orb.on(event, callback)

DashboardEnter has no thread. ThreadEnter and ThreadStatusChanged supply an OrbThread summary. Status changes span visible panes and use the first snapshot as a baseline.

Events can update plugin state. Only commands and key callbacks can request navigation. The example remembers the last thread address and shows it with :Recent.",
        example: RECENT,
    },
    Topic {
        name: "orb.thread.next",
        aliases: &["next", "NextWaiting", "NextReview", "OrbThreadNext"],
        summary: "Jump by status",
        body: r#"orb.thread.next({ status = "ready_for_review" })

From a command or mapping, open the next online match in this pane's workspace. In a reader the search wraps once and skips the current thread. Use waiting_for_you for the behavior of :NextWaiting.

Opening a result leaves it pending.

See also  threads, orb.keymap.set"#,
        example: example!("examples/review.orbmux/plugin/review.lua"),
    },
    Topic {
        name: "orb.thread.compose",
        aliases: &["compose", "ThreadNew", "composer", "draft"],
        summary: "Open the composer",
        body: "orb.thread.compose()

Use this function as a command or key callback to open the same empty composer as :ThreadNew. The user chooses where to work and what to send. Opening the composer creates no thread.

Press Esc to return to the previous view.",
        example: example!("examples/compose.orbmux/plugin/compose.lua"),
    },
    Topic {
        name: "orb.team.preview",
        aliases: &["teams", "team", "preview", "OrbTeamPreview", "OrbTeamMember", "OrbProvider"],
        summary: "Preview two agents",
        body: "orb.team.preview({
  developer = { work = \"Fix retries\" },
  reviewer = { work = \"Check for duplicates\" },
})

Supply both roles from a command or key callback. Each needs a nonblank work string of up to 512 characters on one line. Optional host and provider fields propose where to run.

The preview creates no threads, pairs or turns. Esc returns to the same draft.

See also  fixtures, orb.command",
        example: example!("examples/teams.orbmux/plugin/teams.lua"),
    },
    Topic {
        name: "orb.api_version",
        aliases: &["version", "api", "api_version"],
        summary: "Check API compatibility",
        body: "orb.api_version is the integer API major, currently 1. Check for individual functions when supporting older v1 clients.

if orb.ui.statusline then
  orb.ui.statusline(formatter)
end

The example checks the version before registering a command and an event listener.",
        example: RECENT,
    },
];
