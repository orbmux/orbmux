# Writing and managing plugins

Plug runs Lua 5.1 extensions in the Orbmux client. You can try a command in your own config, then share the same file through Git. A remote thread stays on its execution host. The extension runs on the machine where you opened Orbmux.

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

Tab completes a command and Esc cancels it. In an editor or prompt, `:` is ordinary text. The Codex command `/plugins` browses provider plugins on the execution host. Orbmux’s `:Plug` manages extensions for this client.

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

## Client API v1

Add [the LuaLS definitions](lua/orb.lua) to your editor’s Lua workspace library for completion. Register commands, bindings and callbacks while the plugin loads or during setup.

| API | Use |
| --- | --- |
| `orb.api_version` | Check the integer API major, currently `1`. |
| `orb.command(name, callback, { desc = "…" })` | Register a command. Start with an ASCII letter, then use letters, digits or underscores. `Plug` is reserved. The description is optional. |
| `orb.keymap.set(lhs, rhs, { desc = "…" })` | Map a chord such as `<prefix>W` to `<cmd>Waiting<cr>` or a function. |
| `orb.on(event, callback)` | Listen for `DashboardEnter`, `ThreadEnter` or `ThreadStatusChanged`. The two thread events supply a summary. |
| `orb.ui.threads({ title = "…", filter = function(thread) … end })` | From a command or mapping, open a live panel. Return true from the filter to include a thread. Background callbacks cannot take focus. |
| `orb.ui.thread_picker({ title = "…", items = function(threads, query) … end })` | Open an editable prompt from a command or mapping. Return matching rows in display order. |

A summary includes `execution_host`, `thread_id`, `session_host`, `session_id`, `thread_name`, `session_name`, `provider`, `status`, the pending request kind in `pending_request`, and `online`. Identify a thread by both execution host and thread ID. Message bodies, drafts, question text and credentials stay private.

A panel sees the active threads visible in its invoking pane. Events span the union of visible panes in this client. The first snapshot establishes a baseline. Each observed status change produces one event even when two panes show the thread. Transitions while disconnected can be missed. Plugins share state across panes and can remember previously seen information after a workspace switch.

Approve only code you trust. Each plugin has a restricted Lua state with a 16 MiB memory limit and a 100 ms execution budget. Source-only loading excludes bytecode and native modules. File, process, network and debug APIs are unavailable. The limited standard library also omits protected calls, coroutines and Lua pattern matching. These limits provide no OS-level isolation. Use ordinary files in Git repositories and avoid symlinks, submodules and build steps.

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
          rows[#rows + 1] = {
            index = i,
            label = t.thread_name,
            preview = { t.session_name, t.execution_host, t.status },
          }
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
| `health` | Diagnose bad declarations, missing tools and loading errors. |

Share `init.lua`, any imported declarations and `plug-lock.json` beside them to reproduce a setup. On the other machine run `orbmux plug restore` and review the revisions. The lock selects commits. Each machine needs its own approvals. Snapshots live under `${XDG_DATA_HOME:-~/.local/share}/orbmux/plug`. Approvals, history and the previous lock live under `${XDG_STATE_HOME:-~/.local/state}/orbmux/plug`.

If a reload fails, check `:Plug health`. A config evaluation error keeps the previous configuration. A broken plugin can retain its previous working version together with its dependency group while unrelated edits take effect. For recovery, start **`orbmux --clean`** to skip user Lua, fix the files, then start a normal client.
