# Writing and managing plugins

Plug runs Lua 5.1 extensions in the Orbmux client. You can try a command in your own config, then share the same file through Git. A remote thread stays on its execution host. The extension runs on the machine where you opened Orbmux.

## Find help offline

In the dashboard or a reader in navigation mode, run `:help` and type a few words. Search ignores case. Use ↑/↓ or Ctrl-P/Ctrl-N to select a topic and Enter to read it. Ctrl-U clears the search. Tab completes a unique topic on the command line, so `:help orb.ui.sta` followed by Tab gives `:help orb.ui.statusline`.

| Try | What you’ll find |
| --- | --- |
| `:help getting-started` | [Your first command](#try-a-personal-command) |
| `:help neovim` | [LuaLS completion](#completion-in-neovim) and the bundled type definitions |
| `:help scratch` | [Edit a scratchpad](#edit-a-scratchpad) and add a local Normal mode key |
| `:help board` | [Read the agent board](#read-the-agent-board) and try the same script at two widths |
| `:help placement` | [Choose where a plugin opens](#choose-where-a-plugin-opens) in your own config |
| `:help canvas` | [Draw around a buffer](#draw-around-a-buffer) with cell coordinates and named highlights |
| `:help orb.ui.statusline` | [Per-pane counts](#show-counts-while-reading) and a width-aware formatter |
| `:help literal search` | [The finder](../examples/finder.orbmux/plugin/finder.lua) and a replacement for `string.find` |
| `:help lua` | [Available Lua functions and limits](#client-api-v1) |
| `:help orb.on` | [Remember the most recently opened thread](../examples/recent.orbmux/plugin/recent.lua) |
| `:help fixtures` | [Test the examples from the shell](#test-a-local-plugin-without-a-daemon) |
| `:help reload` | [Find a failing callback](#debug-a-callback) and try the fix |

Use any public API name as a topic. Press **e** to read the example file shown under the heading. Scroll with j/k or Page Up/Page Down. Backspace returns one level, **/** starts another search and **Esc** returns directly to your previous view and draft. The help text and example files ship inside Orbmux. Browsing works in `--clean` mode, requires no checkout or network access and leaves deferred plugins unloaded.

## Try a personal command

1. Run `orbmux plug health` to find your config directory. It defaults to `~/.config/orbmux` and follows `XDG_CONFIG_HOME`. Changing the daemon’s `-c` file or opening another checkout leaves this directory unchanged.
2. Save [the working example](../examples/waiting.orbmux/plugin/waiting.lua) as `plugin/waiting.lua` there. Review any scripts you copy into this directory. The client runs personal scripts automatically in filename order, even without `init.lua`.
3. In a dashboard list or reader in navigation mode, type `:Plug reload` and press Enter. Run `:Waiting` to see threads that need a reply or approval in this pane’s workspace. Select a row with the arrows and press Enter to open the reader. Backspace returns to the panel.

```lua
-- plugin/waiting.lua
orb.command("Waiting", function()
  orb.ui.threads({
    title = "Waiting for you",
    filter = function(thread)
      return thread.status == "waiting_for_you"
    end,
  })
end, { desc = "Show threads waiting for input" })
```

Tab completes a command and Esc cancels it. While typing a prompt or using Insert mode, `:` is ordinary text. For a direct jump to the next pending request, the built-in `:NextWaiting` works even without this script. The Codex command `/plugins` browses provider plugins on the execution host. Orbmux’s `:Plug` manages extensions for this client.

## Test a local plugin without a daemon

Use `orbmux plug test` to run a command, mapping or status formatter against a JSON file that describes one pane. From the Orbmux checkout, try the [sample pane](../examples/fixtures/pane.json) with three local plugins.

```sh
sample=examples/fixtures/pane.json
orbmux plug test examples/finder.orbmux --fixture "$sample" --command Find
orbmux plug test examples/statusline.orbmux --fixture "$sample" --statusline
orbmux plug test examples/statusline.orbmux --fixture "$sample" --statusline --width 16
orbmux plug test examples/teams.orbmux --fixture "$sample" --key '<prefix>T'
```

- [Find](../examples/finder.orbmux/plugin/finder.lua) treats `v1.2` literally. Its single result has address `devbox/review`. The thread named `Review v1X2` on `laptop` has the same ID and stays out of the results.
- The [status formatter](../examples/statusline.orbmux/plugin/statusline.lua) returns `2 working · 1 waiting` at 50 columns and `W2 ?1` at 16. The offline builder contributes nothing to the totals.
- The [team mapping](../examples/teams.orbmux/plugin/teams.lua) returns the same `team_preview` as `--command Teams`. A `null` host or provider leaves that choice open. No agents start.

To try an edit from Neovim, save the file and run the following from the checkout with `finder.lua` in the current buffer. Change `--query` to try another search without editing the fixture.

```vim
:!orbmux plug test %:p:S --fixture examples/fixtures/pane.json --command Find --query build
```

### Choose the plugin and input

Pass a directory to load its `plugin/*.lua` files in filename order, or a single `.lua` file to load just that script. A script under `plugin/` can require modules in the plugin root’s `lua/` directory. A standalone file uses `lua/` beside it. The command uses the client's [restricted Lua API](#client-api-v1) and skips ambient configuration, dependencies from other plugins, approvals and the lockfile. Only run code you intend to test.

Use a regular JSON file up to 1 MiB. All four fields are optional. An empty object `{}` works for commands that need no data.

| Field | Meaning | Default |
| --- | --- | --- |
| `threads` | Ordered array of visible [thread summaries](#client-api-v1) in this pane | `[]` |
| `query` | Picker text, overridden by `--query` | The picker’s initial query |
| `width` | Pane width in terminal cells from 1 to 65535, overridden by `--width` | `80` |
| `height` | Pane height in rows from 1 to 65535, including the mode line | `24` |

Each thread needs a unique pair of `execution_host` and `thread_id`. The session address defaults to that same pair. Names default to their IDs, `workspace_name` to an empty string, `status` to `parked` and `online` to `true`. Omit `provider` and `pending_request` when unknown. Use synthetic data because plugins can include it in results or errors.

### Read the result

Success prints one JSON object. Its `kind` tells you what the callback requested.

| Kind | Result |
| --- | --- |
| `picker` | Title, prompt and ordered rows with address, label, highlights and preview lines |
| `threads` | Panel title and the matching thread addresses in `rows` |
| `statusline` | Display text clipped to the pane width |
| `buffer` | Name, initial text, editability and local mappings. A custom view also reports its `canvas`, including the buffer rectangle and clipped drawings in call order. |
| `team_preview`, `next_thread`, `compose` | Proposed roles, requested status or a request to open the composer |
| `handled` | The callback returned without requesting an action |

The runner stops before navigation, thread creation or any provider call. It reads no live session data. On failure it exits with a nonzero status and prints the error to stderr. Callback failures use the same [file and line diagnostics](#debug-a-callback) as the client.

## Try three plugins in a temporary config

From the Orbmux checkout, run the following in a terminal. The demo builds the client and starts a private orb with a scripted provider. The temporary config keeps the examples separate from your usual plugins.

```sh
demo=$(mktemp -d)
mkdir -p "$demo/config/orbmux/plugin"
for name in finder statusline teams; do
  cp "examples/$name.orbmux/plugin/$name.lua" "$demo/config/orbmux/plugin/"
done
XDG_CONFIG_HOME="$demo/config" XDG_STATE_HOME="$demo/state" XDG_DATA_HOME="$demo/data" \
  python3 examples/dashboard_demo.py
```

1. Run [`:Find`](../examples/finder.orbmux/plugin/finder.lua) and type `CALL`. Preview **OAuth callback**, press Enter to open it, then Backspace to restore the query and Esc to return to the dashboard.
2. Both threads are parked, so the [status line](#show-counts-while-reading) shows `0 working · 0 waiting`. Run [`:Counts`](../examples/statusline.orbmux/plugin/statusline.lua) for the online thread picker. Typing filters names while totals cover all visible online threads in this pane. Esc closes the picker and restores the status line.
3. Run [`:Teams`](../examples/teams.orbmux/plugin/teams.lua) or press the prefix followed by uppercase T. Review the proposed pair, then press Esc. Press q on the dashboard to quit.

To try a change while the demo runs, use `:Plug health` to find the config directory. Edit a file under its `plugin/` directory from another terminal, then run `:Plug reload` in the dashboard. The demo removes the orb on exit and leaves the example copies in `$demo/config/orbmux/plugin`.

## Find a command

Run `:Commands` from a dashboard list or a reader in navigation mode. Type `wait` to see the built-in `:NextWaiting` and the example’s `:Waiting`. Search matches any part of a name or description and ignores case. Use ↑/↓ or Ctrl-P/Ctrl-N to select, Enter to run once and Esc or Ctrl-C to return to the previous view. Ctrl-U clears the search.

Each result shows its source and any active shortcuts that explicitly target the command. In narrow panes, details for the selected command appear below the list. Use `:Plug health` to see which plugin or built-in won a name or shortcut conflict.

Browsing keeps on-demand plugins unloaded. Before a plugin loads, Orbmux can show its declared commands and use a mapped key’s description. After loading, the command’s own description takes precedence. Run `:Plug reload` to pick up edits. With `--clean`, the list contains only built-ins.

## Share the same file

Move the file to `plugin/waiting.lua` in a new Git checkout. Moving it avoids registering the command twice. To test your checkout, create `init.lua` in the Orbmux config directory with the following declaration.

```lua
require("plug").setup({ { dir = "~/src/waiting.orbmux" } })
```

Run `:Plug reload`, review the resolved directory and confirm. Future edits there run on reload, including uncommitted changes. A symlink pointing to a different directory requires fresh review. Relative paths start at the config directory.

Commit the file and publish the repository. Include the command, supported API major, options and any dependency declarations in its README. A `.orbmux` suffix and the `orbmux-plugin` topic help people find it. Both are optional.

Give users the following installation line, replacing the fictional `alice/waiting.orbmux` with your repository. It goes in their `init.lua`. Users with an existing `setup` call add the repository string to its list.

```lua
require("plug").setup({ "alice/waiting.orbmux" })
```

Run **`:Plug install`**, review the source, exact revision, dependencies and access, then confirm. Press `d` to inspect the diff. Try `:Waiting` in the same client. Git is needed for remote operations. Normal startup uses locally approved copies without fetching.

## Load on demand

An untriggered top-level plugin loads on startup. To wait for a command or key, replace the string with a table.

```lua
require("plug").setup({
  {
    "alice/waiting.orbmux",
    cmd = "Waiting",
    keys = {
      { "<prefix>W", "<cmd>Waiting<cr>", desc = "Waiting for input" },
    },
  },
})
```

The first matching command, key or event loads dependencies first, activates the plugin once and delivers the input. The prefix follows the active terminal settings. Built-in shortcuts have priority, followed by user mappings, then the earliest plugin registration. Check `?` for bindings and `:Plug health` for conflicts.

| Declaration | Behavior |
| --- | --- |
| First string, `url`, or `dir` | Choose one. `owner/repo` expands to GitHub. HTTPS and SSH Git URLs work too. Keep credentials out of URLs. |
| `name` | A unique alias for commands and the lockfile. The default is the repository or directory basename without `.git`. |
| `branch`, `tag`, or `commit` | Choose at most one. A branch tracks updates. A tag or full 40-digit hexadecimal commit stays fixed. Omitting all three follows the default branch. |
| `pin = true` | Keep the installed version on update. Restore still honors the lock. |
| `enabled = false` | Unload this plugin and block dependents. Retain its installation and lock entry. |
| `dependencies` | List strings or nested specs, for example `{ "alice/library" }`. Declare every dependency in user config. Shared dependencies load once. |
| `cmd`, `event` | Use a single name or a list of names. A promised command must be registered when the plugin loads. |
| `keys` | List prefix chords, command targets and optional descriptions as above. |
| `opts`, `main` | Pass a data table to the module’s `setup` function. Use `main` to override the module name. |

For multiple config files, use `require("plug").setup("plugins")` or include `{ import = "plugins" }` in an inline list. The loader reads `lua/plugins/init.lua` first if present, then the other `lua/plugins/*.lua` files in filename order. Each file returns a list.

```lua
-- lua/plugins/waiting.lua
return { { "alice/waiting.orbmux", cmd = "Waiting" } }
```

Keep these declarations separate from executable personal scripts in `plugin/`. The config interpreter can require only `plug`.

## Add optional settings

To keep the original command working for users with the one-line install, leave `plugin/waiting.lua` in place. Add an optional second command in `lua/waiting/init.lua`.

```lua
local called = false
return {
  setup = function(opts)
    assert(not called)
    called = true
    orb.command("Configured", function()
      orb.ui.threads({
        title = opts.title,
        filter = function() return true end,
      })
    end)
  end,
}
```

```lua
-- User init.lua
require("plug").setup({
  { "alice/waiting.orbmux", opts = { title = "With options" } },
})
```

With `opts`, Plug calls `require("waiting").setup(opts)` once after sourcing the plugin scripts. Run `:Configured` for the additional panel. The module name defaults to the basename without `.orbmux`, with hyphens changed to underscores. A module must resolve to one file, either `lua/waiting.lua` or `lua/waiting/init.lua`, in the plugin or a declared dependency. Imported code runs with the caller’s access.

## Completion in Neovim

Point LuaLS at the directory containing [orb.lua](lua/orb.lua). Add these settings to `.luarc.json` in your plugin project, replacing the example path with the absolute path to your checkout.

```json
{
  "runtime.version": "Lua 5.1",
  "workspace.library": ["/path/to/orbmux/docs/lua"]
}
```

Open the project in Neovim with LuaLS attached. For a clean Neovim session with `lua-language-server` on your PATH, start Neovim from the project root, open a Lua file and run the following command **in Neovim**.

```vim
:lua vim.lsp.start({ name = "lua_ls", cmd = { "lua-language-server" }, root_dir = vim.fn.getcwd() })
```

In insert mode, type `orb.` and press Ctrl-X Ctrl-O. Try `orb.ui.` for the status line and panel functions. If LuaLS cannot infer a picker row, declare a local with `---@type OrbPickerRow` as in the [picker example](#interactive-thread-pickers). LuaLS may also suggest standard library functions absent from the sandbox. Reload **and run** the command in Orbmux to check it.

In [board.lua](../examples/board.orbmux/plugin/board.lua), keep the `---@param canvas OrbCanvas` and `---@param counts OrbStatusCounts` lines above the local render function. Try completion after `counts.` for all eight statuses, `canvas.` for dimensions and `canvas:` for drawing methods. In [scratch.lua](../examples/scratch.orbmux/plugin/scratch.lua), `cursor.` offers `line`, `row` and `column` inside the task toggle.

## Client API v1

Register commands, prefix bindings and event callbacks while the plugin loads or during setup. Declare buffers and their local keys inside a command or prefix callback.

| API | Use |
| --- | --- |
| `orb.api_version` | Check the integer API major, currently `1`. |
| `orb.command(name, callback, { desc = "…" })` | Register a command. Start with an ASCII letter, then use letters, digits or underscores. `Commands`, `help`, `NextWaiting`, `Plug` and `ThreadNew` are reserved. An optional description makes the command easier to find in `:Commands`. |
| `orb.keymap.set(lhs, rhs, { desc = "…" })` | Map a chord such as `<prefix>W` to `<cmd>Waiting<cr>` or a function. |
| [`orb.buf.get_or_create(name, options)`](#edit-a-scratchpad) | Get a handle for a named document in this plugin and client. |
| [`orb.keymap.set(key, callback, { buffer = notes, desc = "…" })`](#edit-a-scratchpad) | Map one Normal mode character in the view you are about to open. |
| [`orb.view.open(notes, options)`](#edit-a-scratchpad) | Open the document [where the user prefers](#choose-where-a-plugin-opens). Supply [`options.render`](#draw-around-a-buffer) to draw around the editor. |
| `orb.on(event, callback)` | Listen for `DashboardEnter`, `ThreadEnter` or `ThreadStatusChanged`. The two thread events supply a summary. [`:Recent`](../examples/recent.orbmux/plugin/recent.lua) remembers the last thread address. |
| `orb.thread.next({ status = "ready_for_review" })` | From a command or key callback, open the next thread with this status in the invoking pane. |
| `orb.thread.compose()` | From a command or key callback, open the same empty composer as `:ThreadNew` in the invoking pane. |
| [`orb.team.preview({ developer = …, reviewer = … })`](#preview-a-team) | Show a proposed pair and their work in the current session. The preview is read only. |
| [`orb.ui.statusline(formatter)`](#show-counts-while-reading) | Register a formatter that receives this pane’s status counts and width in terminal cells. Return a single line of plain text. |
| `orb.ui.threads({ title = "…", filter = function(thread) … end })` | From a command or mapping, open a live panel. Return true from the filter to include a thread. Background callbacks cannot take focus. |
| `orb.ui.thread_picker({ title = "…", items = function(threads, query) … end })` | Open an editable prompt from a command or mapping. Return matching rows in display order. |

A summary includes `execution_host`, `thread_id`, `session_host`, `session_id`, `thread_name`, `session_name`, `provider`, `status`, the pending request kind in `pending_request`, and `online`. Identify a thread by both execution host and thread ID. Message bodies, drafts, question text and credentials stay private.

A panel sees the active threads visible in its invoking pane. Events span the union of visible panes in this client. The first snapshot establishes a baseline. Each observed status change produces one event even when two panes show the thread. Transitions while disconnected can be missed. Plugins share state across panes and can remember previously seen information after a workspace switch.

Approve only code you trust. Each plugin has a restricted Lua state with a 16 MiB memory limit and a 100 ms execution budget. Source-only loading excludes bytecode and native modules. File, process, network and debug APIs are unavailable. The limited standard library also omits protected calls, coroutines and Lua pattern matching. These limits provide no OS-level isolation. Use ordinary files in Git repositories and avoid symlinks, submodules and build steps.

### Edit a scratchpad

Save [scratch.lua](../examples/scratch.orbmux/plugin/scratch.lua) as `plugin/scratch.lua` under the config directory shown by `:Plug health` (usually `~/.config/orbmux`). Run `:Plug reload` and `:Scratch`.

1. Press `i`, type a task and press Esc. Press `t` to add a checkbox and `t` again to check it. Use `u` to undo and Ctrl+R to redo.
2. Press your prefix then `%` and run `:Scratch` in the new pane. Both views share text and undo history. Each has its own cursor, selection, mode and scroll position.
3. In Normal mode press `q` to close the view or `:` to run a command. Reopen with `:Scratch` to pick up where you left off.

**Notes live in memory until client exit or explicit discard.** Reloading plugins keeps the text and detaches local keys. Run `:Scratch` again to restore the bindings. If the plugin breaks or disappears, run `:Plug buffers`, select with `j` or `k` and press Enter to reopen without callbacks. To discard a document, close all its views, select it in `:Plug buffers` and press `D` then `y`.

Here is a smaller command that marks the current line as done.

```lua
orb.command("Notes", function()
  local notes = orb.buf.get_or_create("notes", { text = "Review the patch" })
  orb.keymap.set("t", function(cursor)
    if cursor.line:sub(1, 4) ~= "[x] " then
      return "[x] " .. cursor.line
    end
  end, { buffer = notes, desc = "Mark done" })
  orb.view.open(notes)
end)
```

The name belongs to one plugin and source in this client. Only the first open uses `text`. Set `editable = false` for a read-only view with navigation, selection and yank. Only editable views accept mappings. Request a fresh handle inside each command or prefix callback and attach keys before opening it. Opening consumes the handle. Check `if orb.buf then` when supporting older v1 clients.

A local key is one character other than `q`, `:` or a control character. It runs only in Normal mode with no pending command or count. Typing in Insert mode and pasting never trigger it. On a mapped key the plugin receives its own current logical line in `cursor.line`, plus one-based `cursor.row` and `cursor.column` (counted in graphemes). Private prompts and their keystrokes stay separate.

Return a string to replace the line in one undo step. The string can include newlines. Returning nil leaves the line alone. Orbmux ignores failed callbacks and stale results. The initial text, input line and replacement each have a 64 KiB limit. Use a nonblank UTF-8 name up to 128 bytes without control characters. Each invocation can declare up to eight buffers, each view supports 64 mappings and the client retains up to 64 documents.

Use `:help scratch` in the client or inspect the declared view from a checkout without starting a daemon. The fixture reports the editable `notes` buffer and the `t` mapping with its description. It leaves the mapping unexecuted.

```sh
orbmux plug test examples/scratch.orbmux --fixture examples/fixtures/pane.json --command Scratch
```

### Choose where a plugin opens

To open the [agent board](#read-the-agent-board) or [Worklog](#draw-around-a-buffer) beside a thread and bring up [Scratch](#edit-a-scratchpad) over it, add this [example](../examples/placement/init.lua) to `~/.config/orbmux/init.lua`. The personal scripts stay unchanged.

```lua
require("plug").place({
  ["scratch.lua"] = "popup",
  ["board.lua"] = "vsplit",
  ["worklog.lua"] = "vsplit",
})
```

Run `:Plug reload` and open `:Scratch`, `:AgentBoard` or `:Worklog`. The rule takes effect the next time the plugin calls `orb.view.open`. Existing views stay where they are. Reopening restores their local keys and drawing after reload, with the same text and undo history.

| Value | Where the buffer opens |
| --- | --- |
| `current` | In the invoking pane. This is the default. |
| `split` | In a new Orbmux pane below. |
| `vsplit` | In a new Orbmux pane to the right. |
| `popup` | Centered over the list or conversation inside the invoking pane. |

Use your prefix and an arrow to switch panes, or prefix then `z` to zoom. Press `q` in Normal mode to dismiss the view. A temporary split closes and returns focus to the original pane. Your tmux layout and parked draft stay intact.

Call `place` once, either alone or alongside `require("plug").setup(...)`. Use the exact filename for a personal script. For an installed plugin, use its `name` alias or the repository or directory basename without `.git`. For example, an installed `alice/notes.orbmux` uses `["notes.orbmux"] = "split"`. An invalid rule reports an error and keeps the previous preferences.

Each split needs room for two panes of at least 25 columns and 9 rows each. If a split cannot fit or pane shortcuts are unavailable, the buffer opens in the current pane. A popup uses the whole pane below 24 columns or 8 rows and regains its border when space returns. Recovery with `:Plug buffers` always opens in place without callbacks.

### Draw around a buffer

Save [worklog.lua](../examples/worklog.orbmux/plugin/worklog.lua) as `plugin/worklog.lua` under your Orbmux config directory. Run `:Plug reload` and `:Worklog`. Press `i` to take notes, then Esc and `!` to flag the current line. At 72 columns or more the example puts agent counts on the right when there are at least four drawing rows. Narrow the pane and the counts move into the heading.

To add just a heading to a buffer, pass a render function when you open the view.

```lua
orb.command("Log", function()
  local notes = orb.buf.get_or_create("log")
  orb.view.open(notes, {
    render = function(canvas, counts)
      local top = 1
      if canvas.height > 1 then
        canvas:text(1, 1, counts.working .. " working", "Title")
        top = 2
      end
      canvas:buffer(top, 1, canvas.width, canvas.height - top + 1)
    end,
  })
end)
```

Orbmux calls `render(canvas, counts)` on open and when the available dimensions or [online status counts](#show-counts-while-reading) change. The canvas expires when the function returns. Draw the entire layout on each call. Orbmux handles typing, scrolling, selection and the cursor directly in Rust, so editing needs no Lua redraw. The render callback cannot navigate or read the document or private prompts.

| Canvas API | Behavior |
| --- | --- |
| `canvas.width`, `canvas.height` | Available cells after reserving a mode line. A one-row pane gives that row to the editor. |
| `canvas:text(row, column, text, highlight)` | Draw one line starting at a one-based cell position. Later text covers earlier text. The default highlight is `Normal`. |
| `canvas:buffer(row, column, width, height)` | Place this view’s native editor exactly once. Its rectangle covers any text drawn there, regardless of call order. |

Use positive integers in terminal cells. A wide character can take two cells. Text clips at the right edge, control characters become spaces and partially covered wide characters disappear. Place the editor’s top left cell inside the canvas. Its width and height clip to the available space.

**Named highlights** follow the active terminal theme. Use `Normal` for plain text, `Title` for the active label, `Accent` for the prompt, `Comment` for dim text and `Visual` for reverse video. `Success`, `Warning` and `Error` use the dashboard styles for done, waiting and failed threads.

Each frame allows 256 text calls and 64 KiB of input text in total, including off-screen calls. If rendering times out, uses an unknown highlight or fails to place the editor, the native editor stays available. Inspect `:Plug health`, fix the plugin, reload and reopen its command. Reload and `:Plug buffers` recovery both leave the document accessible without the old renderer.

Run the same callback offline at two widths to inspect the layout in JSON.

```sh
sample=examples/fixtures/pane.json
orbmux plug test examples/worklog.orbmux --fixture "$sample" --command Worklog --width 50
orbmux plug test examples/worklog.orbmux --fixture "$sample" --command Worklog --width 120
```

### Read the agent board

Save [board.lua](../examples/board.orbmux/plugin/board.lua) as `~/.config/orbmux/plugin/board.lua`. Run `:Plug reload` and `:AgentBoard`. Press `q` to close. Use `:help board` and press `e` to inspect the complete script offline.

The board counts visible online threads in this pane’s workspace. **Waiting** means a question or approval needs your input. **Review** means an agent submitted a result. **Finished** means a turn ended. Each bar shows one cell per thread up to 16 cells, with the exact number alongside it.

Try the command from a checkout before installing anything.

```sh
sample=examples/fixtures/pane.json
orbmux plug test examples/board.orbmux --fixture "$sample" --command AgentBoard --width 50
orbmux plug test examples/board.orbmux --fixture "$sample" --command AgentBoard --width 120
```

The JSON shows `editable: false` and the drawing calls for three online threads. The offline builder is excluded. At 50 columns the first rows look like this.

```text
Agent board 3 online
Waiting     1    ━
Working     2    ━━
Review      0
Finished    0
```

At 120 columns, Working moves beside Waiting. The script switches to paired columns at 80 cells, or at 44 cells when fewer than nine drawing rows fit. In smaller panes it shows the first rows that fit. Zoom with your prefix and `z` to see more.

**Try it beside Scratch.** Install [scratch.lua](#edit-a-scratchpad) and use the [placement example](#choose-where-a-plugin-opens). Park a reply with F5. At 50 columns, run `:Scratch`, type a task with `i`, press Esc, press `t` twice and close with `q`. Change the Scratch rule to `"current"`, widen the client to 120 columns and run `:Plug reload`. Open `:Scratch` again and run `:AgentBoard` from Normal mode. Use prefix then Left and press `u` to undo the second toggle. Use prefix then Right and press `q` to dismiss the board. Close Scratch to return to your unsent reply.

**For plugin authors**, only the title lives in the read-only buffer. The renderer draws the live numbers from `counts` on each refresh. Seed text applies only when the document is first created. A read-only view accepts navigation and yank, and rejects editing and local mappings. To select an individual thread, open a [thread picker](#interactive-thread-pickers) from a separate command, as [`:Counts`](../examples/statusline.orbmux/plugin/statusline.lua) does. A renderer receives totals and cannot open another view.

### Jump to the next thread

Save [review.lua](../examples/review.orbmux/plugin/review.lua) as `~/.config/orbmux/plugin/review.lua` and run `:Plug reload`. Type `:NextReview` or press your tmux prefix followed by uppercase `R`. Both open the next submitted result and leave it pending.

```lua
orb.command("NextReview", function()
  orb.thread.next({ status = "ready_for_review" })
end, { desc = "Open the next submitted result" })

orb.keymap.set("<prefix>R", "<cmd>NextReview<cr>", {
  desc = "Next review",
})
```

The required `status` string must match an `OrbStatus` exactly. Choose `parked`, `working`, `waiting_for_you`, `turn_finished`, `failed`, `interrupted`, `ready_for_review` or `done`. Use `waiting_for_you` to get the same behavior as `:NextWaiting`.

From a list, Orbmux opens the first match in dashboard order. From a reader, it starts after the current thread, wraps once and skips that thread. It checks the pane’s workspace, skips archived and offline threads, and leaves the view in place if nothing matches. Opening a thread never sends a reply, approves a request or accepts a result.

Only command and prefix key callbacks can request navigation. The client applies the last request to open a thread, composer, team preview, panel, picker or buffer after the callback succeeds. It drops the request if the pane closes, changes workspace or reloads plugins. When supporting older v1 clients, check `if orb.thread and orb.thread.next then` before registering the command and mapping.

### Open the thread composer

Save [compose.lua](../examples/compose.orbmux/plugin/compose.lua) as `~/.config/orbmux/plugin/compose.lua` and run `:Plug reload`. Type `:Draft` or press your prefix followed by uppercase `N` to open the composer for the current session.

```lua
orb.command("Draft", orb.thread.compose, {
  desc = "Write a new prompt in this session",
})

orb.keymap.set("<prefix>N", "<cmd>Draft<cr>", {
  desc = "Open the thread composer",
})
```

Pass the function itself as the callback. Calling `orb.thread.compose()` inside a callback also works. It takes no arguments and gives the plugin no access to the prompt. For older v1 clients, check `if orb.thread and orb.thread.compose then` before registering the shortcut.

Opening the composer creates no thread and sends no prompt. If the workspace has no session, Orbmux offers to create one first. Press F2 to choose a provider, then type a prompt and press F5 to save a draft or Enter to send. With multiple hosts, confirm the execution host first. Esc backs out of the host or provider picker. Esc in the composer returns to the list or reader and preserves any parked reply.

### Preview a team

Save [team.lua](../examples/team.orbmux/plugin/team.lua) as `~/.config/orbmux/plugin/team.lua`. Run `:Plug reload`, select a session or open a thread, then run `:Team`. The example proposes two agents on the local orb using its default provider. To put the reviewer on another host, edit the proposal and reload.

```lua
orb.command("Team", function()
  orb.team.preview({
    developer = { work = "Fix the retry bug and add a regression test." },
    reviewer = {
      host = "buildbox",
      provider = "pi",
      work = "Check that retrying the same request creates only one thread.",
    },
  })
end, { desc = "Preview a developer and reviewer pair" })
```

Both roles are required. Give each a `work` string of up to 512 characters on one nonblank line without control characters. An optional `host` names an execution host. An optional `provider` uses a provider ID such as `codex` or `pi`. See [OrbProvider](lua/orb.lua) for the full list. Unknown fields are rejected. For older v1 clients, check `if orb.team and orb.team.preview then` before registering the command.

Orbmux shows the invoking pane’s session name and address, the proposed pairing and both assignments. With no visible session, it asks you to select one. Host availability and default providers refresh while the preview is open. If `buildbox` is unavailable, the reviewer stays assigned to `buildbox`. An explicit provider is a proposal, with no check that the host can run it. Lua receives no host inventory or draft contents from this call.

Use ↑/↓ or j/k to scroll and Home or End to jump. Esc, Ctrl-C or q returns to your previous view with your parked draft intact. **The preview creates no threads, pairs or turns.** Enter has no action.

#### Future launch permissions and recovery

Launching a team would require a separate user action. The following design is for a future client.

1. **Request access for one proposal.** Show the plugin source and revision, workspace, session address, both hosts, resolved providers, exact prompts and proposed pairing in a client-owned confirmation. Ask separately for permission to create parked drafts, pair them and send each prompt. Installing a plugin grants none of these permissions. Recheck the grant, scope, host availability and provider configuration before each operation. Changes require a fresh review.
2. **Record each draft separately.** Before creating anything, persist a launch ID and two distinct placement `request_id` values bound to the reviewed hosts and draft contents. Park the developer first and save the returned execution host and thread ID. Then park the reviewer. Neither step starts a turn.
3. **Retry only the missing role.** If the second request fails, leave the first draft parked and offer retry or cancel. After a timeout or restart, replay the identical reviewer request on the same host with its original ID. The [placement receipt](../src/catalog.rs) returns the existing thread if it was already created. Stop on a conflicting receipt. Never substitute a host, recreate the developer or delete a draft without an explicit decision.
4. **Keep the user in control.** Once both addresses are known, pair only those threads with the user’s permission. If the response is lost, check membership before retrying the same pair. Let the user decide when to send each draft, answer questions, approve actions and accept a specific submitted result. A reviewer’s recommendation leaves the result pending.

### Show counts while reading

Save this as `~/.config/orbmux/plugin/statusline.lua` and run `:Plug reload`. The [full example](../examples/statusline.orbmux/plugin/statusline.lua) also provides the `:Counts` picker and checks for the function on older v1 clients.

```lua
orb.ui.statusline(function(counts, width)
  local working, waiting = counts.working, counts.waiting_for_you
  if width < 24 then return "W" .. working .. " ?" .. waiting end
  return working .. " working · " .. waiting .. " waiting"
end)
```

With two threads running and one awaiting your input, the line reads `2 working · 1 waiting`. Shrink the pane to 16 columns to see `W2 ?1`. The formatter gets the width inside the pane border. Orbmux clips the result to fit, applies the client theme and leaves tmux’s status bar and settings alone. The line appears in lists and thread readers with at least seven rows. A picker or command prompt temporarily takes its place.

The [counts table](lua/orb.lua) has one integer per `OrbStatus`, including zeros. Each visible online thread in the pane’s workspace counts once, across sessions. Archived threads, archived sessions and offline hosts are excluded. The initial snapshot includes requests already waiting when the client opened. An empty workspace gets all zeros.

Register during loading or setup. The first loaded formatter wins. Check `:Plug health` for conflicting plugins. A deferred plugin contributes its formatter once activated.

Return a UTF-8 string of at most 64 KiB. Orbmux strips control characters and keeps up to 512 characters. The callback runs on the Lua worker when counts or width change, and after reload. It receives a copy of the counts, cannot move focus and shares the normal 100 ms limit. If the pane shows `Status line error`, [open `:Plug health`](#debug-a-callback) to find the failing line. Fix the file and run `:Plug reload` to retry.

### Interactive thread pickers

The client edits the prompt, renders results and opens the selected reader. The plugin decides which rows to show, their order, labels, highlights and preview lines. Check `if orb.ui.thread_picker then` when supporting older v1 clients.

This command filters by the start of the thread name.

```lua
orb.command("ByName", function()
  orb.ui.thread_picker({
    title = "Threads by name",
    prompt = "Name > ",
    items = function(threads, query)
      local rows = {}
      for i, t in ipairs(threads) do
        if t.thread_name:sub(1, #query) == query then
          ---@type OrbPickerRow
          local row = {
            index = i,
            label = t.thread_name,
            preview = { t.session_name, t.execution_host, t.status },
          }
          rows[#rows + 1] = row
        end
      end
      return rows
    end,
  })
end)
```

- `title` and `items` are required. The optional `prompt` defaults to `"> "`. Set `query` to prefill the editable text.
- Orbmux calls `items(threads, query)` on open and when the query or visible summaries change. Rapid edits may be combined. Only the picker receives its prompt text and the extra summary field `workspace_name`, the owning session’s workspace or `""` if unassigned.
- Return a dense array of rows. Each row needs a string `label` and a unique one-based `index` into that call’s original thread array. Keep indices intact when sorting. The client resolves the selection by host and thread ID and checks visibility again before opening it.
- Optional `highlights` are one-based Unicode code point positions in the label. For `"東京X"`, `{ 2, 3 }` marks `京X`. Optional `preview` is an array of up to 32 strings. An empty preview shows the thread address.
- Input and displayed strings are limited to 512 characters with control characters removed. Each returned string must be valid UTF-8 of at most 64 KiB. A row can have up to 4,096 highlight positions. The expanded result is limited to 2 MiB.

Type or paste to edit, use Left, Right, Home, End, Backspace or Delete, and clear with Ctrl-U. All printable characters, including `j`, `k`, `q` and `:`, enter the query. Use ↑/↓ or Ctrl-P/Ctrl-N to select, Enter to open and Esc or Ctrl-C to cancel. From reader navigation mode, Backspace returns to the picker with its query intact.

For literal substring search, see [`:Find`](../examples/finder.orbmux/plugin/finder.lua). The restricted Lua library omits `string.find` even with the plain flag. The example uses `string.sub` and folds ASCII case. Press Backspace from a match, then Esc from the picker to return to the original draft.

## Manage versions and recover

Open `:Plug` to review plugin state. Use the arrows or `j` and `k` to move, Enter for details and `q` or Esc to close. Run `:Plug install waiting.orbmux` to limit an operation to one plugin and its requirements. During review, `d` shows the diff, `y` confirms and `n` cancels.

Disk operations also work from a terminal with `orbmux plug <action> [name]`, even without a running orb. A noninteractive shell prints pending decisions and exits unsuccessfully when confirmation is needed.

| Action | When to use it |
| --- | --- |
| `install` | Install missing declarations or review a replacement after changing a source or requested ref. The old snapshot remains on disk while the replacement is pending. |
| `check` | Fetch a preview without changing active code or the lockfile. Inspect moved tags here. |
| `update` | Review new commits for installed tracking plugins. |
| `sync` | Review installs, updates and removals together. |
| `clean` | Remove stale lock entries and unused managed copies after review. Local directories stay intact. Other clients can retain snapshots they still need. |
| `restore` | Reproduce exact commits from the lockfile. Missing commits need attention. |
| `log` and `rollback` | Press `L` to inspect recent changes and failures, then `b` to review the previous lock. You can also run `:Plug rollback`. |
| `reload` | Re-read config and local code in this client without fetching. Use it after making changes from another client or the shell. |
| `health` | Diagnose bad declarations, missing tools and loading errors. In a running client, inspect recent callback errors too. |

Share `init.lua`, any imported declarations and `plug-lock.json` beside them to reproduce a setup. On the other machine run `orbmux plug restore` and review the revisions. The lock selects commits. Each machine needs its own approvals. Snapshots live under `${XDG_DATA_HOME:-~/.local/share}/orbmux/plug`. Approvals, history and the previous lock live under `${XDG_STATE_HOME:-~/.local/state}/orbmux/plug`.

If a reload fails, check `:Plug health`. A config evaluation error keeps the previous configuration. A broken plugin can retain its previous working version together with its dependency group while unrelated edits take effect. For recovery, start **`orbmux --clean`** to skip user Lua, fix the files, then start a normal client.

For a syntax error, use `:Plug health` in the affected client to read the full file and line. Shell `orbmux plug health` can succeed while the client is using the previous version.

### Debug a callback

If a notice disappears or gets cut off, dismiss the picker with Esc and run `:Plug health` in the same client. Recent failures appear first. For example, replacing `query:lower()` with `query:find("x", 1, true)` in [finder.lua](../examples/finder.orbmux/plugin/finder.lua) calls a function the restricted Lua library omits. After two failed calls, the report looks like this

```text
Callback errors · this client
finder.lua · thread_picker.items (×2)
  plugin/finder.lua:15
  attempt to call method 'find' (a nil value)
```

Paths are relative to the plugin root, or to your Orbmux config directory for personal scripts. If Lua returns an invalid value, `(definition)` marks the first line of the callback. For a built-in function passed directly as a callback, `(registration)` points to the line that registered it.

Use `j` and `k` to scroll and `q` to return to your draft. Fix the file, run `:Plug reload` and repeat the action that failed.

Each client keeps up to 32 entries in memory across its panes. Repeated failures in the same callback at the same line update the message and count. Reload clears entries for replaced or removed plugins. If a reload keeps a previous version running, its errors stay available. Closing the client clears the history.

Orbmux saves no callback arguments or drafts in this history. Keep sensitive data out of your Lua error messages. The shell command `orbmux plug health` and `:Plug log` have no access to the history.
