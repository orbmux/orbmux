# Writing and managing plugins

Plug runs Lua 5.1 extensions in the Orbmux client. You can try a command in your own config, then share the same file through Git. A remote thread stays on its execution host. The extension runs on the machine where you opened Orbmux.

**New to plugin development?** [Build a thread board](plugin-authoring.md) or run `orbmux plug guide` offline. The walkthrough covers a first edit, a simulated agent question, inspecting a mapping and installing a pinned version in another profile. In the terminal playground, use `:help authoring` to follow along.

## Find help offline

To share a setup, [try the board and distribution walkthrough](distribution-sharing.md) or run `orbmux plug distribution-guide`. The demo uses local Git repositories and a temporary profile.

In the dashboard or a reader in navigation mode, run `:help` and type a few words. Search ignores case. Use ↑/↓ or Ctrl-P/Ctrl-N to select a topic and Enter to read it. Ctrl-U clears the search. Tab completes a unique topic on the command line, so `:help orb.ui.sta` followed by Tab gives `:help orb.ui.statusline`.

| Try | What you’ll find |
| --- | --- |
| `:help getting-started` | [Your first command](#try-a-personal-command) |
| `:help config` | [Organize your dotfiles](#organize-your-dotfiles) |
| `:help portable` | [Install from one copied Lua file](#install-from-one-copied-lua-file) |
| `:help explain` | [Trace a setting to its file and compare the client with disk](#explain-plugin-settings) |
| `:help distributions` | [Install a Git configuration and keep personal overrides](#install-a-git-configuration) |
| `:help sharing` | [Export an example repository or a single board declaration](distribution-sharing.md) |
| `:help distribution-recovery` | [Restore a profile on another machine or roll back an update](#recover-a-complete-selection) |
| `:help resolution` | [Resolve plugin source and version conflicts](#resolve-plugin-source-and-version-conflicts) |
| `:help neovim` | [LuaLS completion](#completion-in-neovim) and the bundled type definitions |
| `:help scratch` | [Edit a scratchpad](#edit-a-scratchpad) and add a local Normal mode key |
| `:help bundled-dashboard` | [Customize the bundled dashboard](#customize-the-bundled-dashboard) or recover with Lua disabled |
| `:help bundled-reader` | [Customize the conversation reader](#customize-the-conversation-reader) and control transcript access |
| `:help bundled-composer` | [Customize the prompt composer](#customize-the-prompt-composer) and try native Vim editing |
| `:help interfaces` | [Replace all three roles](#replace-all-three-roles) in a temporary profile |
| `:help bindings` | [Customize a view](#customize-a-view) and inspect its active keys |
| `:help dashboard` | [Start in a Lua dashboard](#start-in-a-lua-dashboard) and return to it from the reader |
| `:help orb.dashboard` | [Manage sessions from a Lua dashboard](#manage-sessions-from-a-lua-dashboard) and reserve space for private titles |
| `:help windows` | [Arrange windows](#arrange-windows) and map your prefix keys |
| `:help tabs` | [Switch client tabs](#switch-client-tabs) and keep each layout’s focus and filters |
| `:help connections` | [Link a selection to two views](#connect-plugin-views) with a personal script |
| `:help attach` | [Show the dashboard on return](#choose-what-opens-on-attachment) when an agent needs you |
| `:help orb.draft` | [Grant a formatter access to the current draft](#grant-a-plugin-access-to-a-draft) and revoke it |
| `:help board` | [Read the agent board](#read-the-agent-board) and try the same script at two widths |
| `:help kanban` | [Navigate the Kanban board](#navigate-the-kanban-board) and change how a key selects a card |
| `:help orb.view.define` | [Rebuild an open view](#rebuild-an-open-view) without repeating the command |
| `:help placement` | [Choose where a plugin opens](#choose-where-a-plugin-opens) in your own config |
| `:help canvas` | [Draw around a buffer](#draw-around-a-buffer) with cell coordinates and named highlights |
| `:help regions` | [Select rows and cards](#select-rows-and-cards) with plugin-defined keys and [open a thread](#open-a-thread-from-a-region) |
| `:help orb.ui.statusline` | [Per-pane counts](#show-counts-while-reading) and a width-aware formatter |
| `:help literal search` | [The finder](../examples/finder.orbmux/plugin/finder.lua) and a replacement for `string.find` |
| `:help lua` | [Available Lua functions and limits](#client-api-v1) |
| `:help orb.on` | [Remember the most recently opened thread](../examples/recent.orbmux/plugin/recent.lua) |
| `:help fixtures` | [Test the examples from the shell](#test-a-local-plugin-without-a-daemon) |
| `:help playground` | [Generate a plugin](#generate-a-local-plugin), try it in a terminal and [replay an agent scenario](#replay-a-question-and-a-reconnect) |
| `:help orb.lifecycle` | [Keep collapsed columns across reload](#keep-collapsed-columns-across-reload) and recover from a broken restore |
| `:help orb.storage` | [Save local preferences](#save-local-preferences) and watch changes from another client |
| `:help Plug storage` | [Open a shared storage view](#open-a-shared-storage-view) for one workspace or daemon |
| `:help storage-queue` | [Keep edits during a disconnect](#edit-shared-records-offline) and [resolve competing edits](#resolve-competing-edits) |
| `:help conflicts` | [Compare a three-way merge with manual review](#compare-a-three-way-merge-with-manual-review) |
| `:help dev` | [Watch a local plugin](#watch-a-local-plugin) and update two open views on save |
| `:help Inspect` | [Trace a key to its Lua registration](#trace-a-key-to-its-lua-registration) in the focused window |
| `:help Messages` | [Filter logs and failures](#filter-logs-and-failures) for this client |
| `:help console` | [Try Lua in the client](#try-lua-in-the-client) with `:lua` and `:Lua` |
| `:help orb.dev.expose` | [Debug a live plugin](#debug-a-live-plugin) with `:Lua NAME` |
| `:help reload` | [Reload one local plugin](#reload-one-local-plugin) or [find a failing callback](#debug-a-callback) |

Use any public API name as a topic. Press **e** to read the example file shown under the heading. Scroll with j/k or Page Up/Page Down. Backspace returns one level, **/** starts another search and **Esc** returns directly to your previous view and draft. The help text and example files ship inside Orbmux. Browsing works in `--clean` mode, requires no checkout or network access and leaves deferred plugins unloaded.

## Check plugin health

Run **`:checkhealth`** or **`:Plug health`**. Scroll with `j/k` and press `q` to return. In a composer, press Ctrl+O and type the command without the leading colon. The playground checks only your selected project and its dependencies. The regular client also checks your profile, approvals and available tools. Use `orbmux plug health` in a shell to check the profile on disk without a daemon.

| What you see | Next step |
| --- | --- |
| Dashboard, reader or composer awaiting local approval | Run `:Plug install`, inspect the resolved directory and press `y` only if you trust it. |
| Missing local source | Restore the intended checkout or fix `dir`, then run `:Plug reload`. |
| Invalid factory | Match the configured view to the plugin's `orb.ui.dashboard`, `orb.ui.reader` or `orb.ui.composer` registration, check its return value and reload. |
| Source, version or API conflict | Compare the files and requirements in the report. See [`:help resolution`](#resolve-plugin-source-and-version-conflicts). |
| Missing distribution snapshot or approval | With a compatible lock, run [`orbmux plug restore`](#recover-a-complete-selection). For a new declaration, review [`orbmux plug install`](#install-a-git-configuration). |
| A command or mapping takes priority | Rename the losing command or change its key and reload. Use `:Inspect` to locate the active handler. |
| On demand | The plugin is waiting for its trigger. Checking health leaves it unloaded. |
| Git or LuaLS unavailable | Local tests and playground sessions still work. Install Git to share plugins or LuaLS for editor completion. |

## Explain plugin settings

Run **`:Plug explain kanban`** in a client or select Kanban in `:Plug` and press **`e`**. Tab completes the action and names the client knows. Scroll with `j/k` or Page Up and Page Down. Backspace returns to the selected plugin and `q` closes the manager.

Run `orbmux plug explain kanban` in a shell for the same **Disk** report without a daemon. Use the plugin name or its configured alias. Plug reads the profile and reviewed local snapshots offline. It leaves on-demand plugins unloaded and makes no changes to approvals or the lock.

For example, Alice supplies columns and a preview setting, Bob chooses the sort order and your own file overrides previews. Look for these lines under Settings.

```text
  opts.columns  alice/setup/lua/plugins/board.lua
  opts.show_preview  personal/lua/plugins/mine.lua
    replaces alice/setup/lua/plugins/board.lua
  opts.sort  bob/base/init.lua
```

`personal/` starts at your Orbmux config directory. Other paths start with the distribution source. A removed field records its earlier file after a reset such as `inherit = false`. Lists have one origin. The report omits option values and SSH login names, hides unsafe labels and limits long reports.

| What you see | What to check |
| --- | --- |
| Client differs from disk | Compare the client’s source and commit with **Locked** and the distribution revisions. Another client may have updated them. Review the changes, then use `:Plug reload` when ready. |
| Previous selection kept | A reload failed. Check `:Plug health`, repair the file and retry. Review a replacement source with `:Plug install`. |
| Unresolved | Compare the competing files and requirements. [Resolve the conflict](#resolve-plugin-source-and-version-conflicts) before reloading. The proposed fields may differ from the active settings. |
| Requires API 2, client provides API 1 | Choose a compatible plugin release or client. See `:help resolution`. |
| Dependency disabled | Follow the dependency names to the file setting `enabled`. Enable that plugin or remove the requirement. |

## Organize your dotfiles

Run `orbmux plug init` in a shell to add the [starter files](../examples/starter) to `$XDG_CONFIG_HOME/orbmux` (normally `~/.config/orbmux`). Run `orbmux plug health` to see the resolved directory. The starter needs no daemon or network. It creates missing files, skips existing regular files and refuses symlinks at the profile, Lua directories or starter files. You can also create just the files you want.

```text
~/.config/orbmux/
├── init.lua
└── lua/
    ├── config/
    │   ├── options.lua
    │   ├── lazy.lua
    │   ├── keymaps.lua
    │   └── autocmds.lua
    └── plugins/
        └── example.lua
```

**Try a shortcut.** Uncomment the mapping in [keymaps.lua](../examples/starter/lua/config/keymaps.lua), run `:Plug reload` and press your prefix followed by `N` to open an empty prompt. Use `:Inspect` to locate the active mapping. To try the [event handler](../examples/starter/lua/config/autocmds.lua), uncomment the last three lines of `autocmds.lua` and reload. The status line will count thread visits in this client.

| File | What to put there |
| --- | --- |
| [lua/config/options.lua](../examples/starter/lua/config/options.lua) | Orbmux reads this first. Use `require("plug")` for [colors and dashboard keys](#customize-a-view), [layout](#arrange-windows), tab bindings, placements and provider choices. |
| [init.lua](../examples/starter/init.lua) | The starter calls `require("config.lazy")`. A pre-existing root keeps control of plugin setup, even when empty. |
| [lua/config/lazy.lua](../examples/starter/lua/config/lazy.lua) | Keep the single `plug.setup` call here, including distributions and the import of `plugins`. With no root, Orbmux loads this file automatically if present. |
| [lua/plugins/*.lua](../examples/starter/lua/plugins/example.lua) | Return a list of [plugin declarations](#install-from-one-copied-lua-file). Without a root or a setup call, Orbmux imports this directory automatically. |
| [lua/config/keymaps.lua](../examples/starter/lua/config/keymaps.lua) | Define personal prefix mappings with `orb.keymap.set`. |
| [lua/config/autocmds.lua](../examples/starter/lua/config/autocmds.lua) | Subscribe to client events such as `ThreadEnter` with `orb.on`. |

**Split settings further.** In `options.lua`, `init.lua`, `lazy.lua` or a plugin declaration, use `require("config.ui.theme")` to load `lua/config/ui/theme.lua`. A module can return values or call Plug directly. Each module runs once per profile read. The configuration interpreter has no `orb` callbacks or unrestricted file access. Keep one call per Plug setting across these files.

**Already have plugins?** The starter imports your existing `lua/plugins/` files. If you have your own `init.lua`, keep your current `plug.setup` there or move it to `lua/config/lazy.lua` and replace the old call with `require("config.lazy")`. An existing `lazy.lua` without a root stays the entry point when you run `orbmux plug init`.

**Runtime scripts.** Review any code before copying it into `plugin/`, `keymaps.lua` or `autocmds.lua`. The client runs personal scripts under `plugin/` in filename order, then loads the two config scripts as separate owners named `config.keymaps` and `config.autocmds`. Each has its own globals and module cache. They load automatically, so leave them out of your setup imports. These automatic entry points apply to personal profiles. A Git distribution can require configuration helpers from its own snapshot and supplies executable scripts under `plugin/`.

Use `:Plug reload` after edits and `:Plug health` to diagnose a broken file. Start with `orbmux --clean` to skip user Lua. When sharing dotfiles, copy just the Lua files you intend to share and optionally `plug-lock.json`. Keep `orb.json`, credentials, drafts, logs and state private.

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

## Install from one copied Lua file

Run `orbmux plug health` to find your configuration directory. Save a trusted plugin declaration as `lua/plugins/kanban.lua` under that directory. With no root `init.lua` or explicit setup call, Plug discovers it automatically. Each file returns a **list** of plugin declarations. Keep executable personal scripts in the separate `plugin/` directory.

To try this with the [local Kanban example](../examples/kanban.orbmux), put its directory at `~/src/kanban.orbmux` or change `dir` to your checkout's absolute path. Save these lines in `lua/plugins/kanban.lua`.

```lua
return {
  {
    dir = "~/src/kanban.orbmux",
    cmd = "Kanban",
    keys = { { "<prefix>K", "<cmd>Kanban<cr>", desc = "Open board" } },
  },
}
```

**Already have a root `init.lua`?** Even an empty one controls discovery. Add `{ import = "plugins" }` to your existing setup list. If the file has no setup call yet, add `require("plug").setup("plugins")` once. Plug reads `lua/plugins/init.lua` first when present, then the remaining Lua files in filename order.

Run `:Plug install`, review the directory and confirm if you trust it. Open `:Kanban` or press your prefix then `K`. Edit the mapping in your copy and run `:Plug reload`. If a file fails to load, check `:Plug health`, repair the indicated file and reload.

For a Git plugin, copy the author's self-contained declaration including its dependencies. The [Git example](../examples/portable/lua/plugins/kanban.lua) uses fictional repositories and a board that supports a title option. Replace both sources and use the options supported by your plugin. Review the exact revisions before confirming. Plug updates the installed repositories and leaves your Lua file untouched. You can keep using it without the original distribution.

## Install a Git configuration

A distribution is an ordinary Orbmux configuration in a Git repository. It can supply Git plugins, dependencies, options, mappings, [complete interfaces](#combine-interfaces-from-distributions) and other distributions. Your personal Lua has final say over [settings](#how-plug-combines-settings). The sources below are fictional. Substitute the repositories you want to review.

**Fresh profile.** Run this in an interactive terminal.

```sh
orbmux plug install-distribution alice/orbmux
```

After you confirm, Plug writes a minimal `init.lua` with the distribution and a personal import. Put your own declarations in the new `lua/plugins/` directory. The shortcut refuses to replace an existing setup or follow a symlink.

**Existing profile.** Add a distribution entry to your existing `plug.setup` list, then run `:Plug install` or `orbmux plug install`. For example, this `init.lua` selects two configurations. Create `lua/plugins/` in your configuration directory if you use the personal import.

```lua
require("plug").setup({
  { distribution = "alice/orbmux" },
  { distribution = "bob/tools", tag = "v2" },
  { import = "plugins" },
})
```

Each distribution accepts a GitHub shorthand, HTTPS or SSH source and at most one `branch`, `tag` or full `commit`. Plug expands nested distributions first, follows list order among siblings and applies a shared distribution once. Each import stays inside its own configuration. Keep local checkouts (`dir`) and file watches (`dev`) in your personal profile. A distribution can declare Git plugins through `plug.setup` or [automatic discovery](#install-from-one-copied-lua-file). It can also contain standalone scripts under `plugin/`.

### Review the repositories and code

1. Plug fetches sources you named. When downloaded configuration introduces another repository, **Fetch [y/N]** asks permission to contact that source for this review. Decline to stop. Plug reads configuration in a restricted interpreter and leaves plugin scripts unloaded during discovery.
2. Compare the sources, commits and dependencies. Check which scripts run, which views open and which script can route events between windows. Press `d` for the diff. If Alice builds on Bob’s setup, you can see both tested revisions. For a first install, Plug proposes Alice’s matching locked revision where available and otherwise uses Bob’s recommendation. Selecting Bob separately can require an [explicit choice](#resolve-plugin-source-and-version-conflicts).
3. Confirm with `y` only if you trust every listed change. Press `n` to cancel. A noninteractive invocation stops at the first unanswered decision. After installing from the shell, use `:Plug reload` in any open client.

Plug records distribution revisions in version 2 of `plug-lock.json`. The `distributions` map uses canonical Git sources as keys. The `plugins` map uses plugin names. Each entry holds `source`, `requested` and `commit`. Existing version 1 profiles remain readable. [Independent tracking](#update-one-plugin-independently) adds a version 3 field. Each machine needs its own approvals for the distribution and plugins. Private access grants stay separate.

Startup and reload verify local snapshots offline. If verification fails, run `orbmux plug health` to identify the source. With a matching lock, [restore the exact revisions](#recover-a-complete-selection). Use `orbmux --clean` to [recover](#manage-versions-and-recover) with user Lua disabled.

### Review distribution updates

Run `:Plug check` or press `C` in `:Plug`. Check fetches tracking revisions without changing your lock, approvals or open views. It asks before contacting a newly introduced repository. Compare added and removed plugins, dependencies, interface roles and settings after your personal overrides. Press `d` for the upstream diff. In a shell use `orbmux plug check --diff`. Diffs can include literal values from the repositories.

Use `:Plug update` (`U`) for installed entries. If a replacement needs new repositories, installations or removals, review the whole change with `:Plug sync` (`S`). A plugin still required by another distribution, a dependency or personal Lua survives. Press `n` to cancel or `y` to accept the reviewed selection. Rerun the review if your files, lock or approvals changed in the meantime.

Other clients keep their snapshots until reload. After a shell update, run `:Plug reload` in each client when ready. If a replacement cannot draw, eligible views and drafts stay open. Compare active and disk revisions with [`:Plug explain NAME`](#explain-plugin-settings), then fix the configuration and reload or review `:Plug rollback`. An interrupted write is recovered on the next read.

### Update one plugin independently

Suppose your Kanban board runs revision A. Alice recommends B and the board's own branch has reached C. Run `:Plug check` to preview B. To try C, run `:Plug update kanban` or `orbmux plug update kanban`. Check the consumers of shared dependencies, then confirm. Plug keeps unrelated plugins and Alice's distribution in place. Only dependencies that need a different selection move.

Confirmation records `kanban` in the version 3 lock's `independent` list, even if the commits match. Future updates continue to review the board's own branch. A publisher's lock supplies tested revisions only. Each recipient chooses how to track them. An explicit `pin = true`, tag or commit keeps the selection fixed. Change that declaration first to resume tracking.

Use `:Plug explain kanban` to compare versions. Run `:Plug follow kanban` or `orbmux plug follow kanban` to review Alice's current recommendation. This can downgrade the board. With no recommendation, Plug resumes ordinary branch tracking. Press `n` to keep both your current commit and your tracking choice.

If Alice drops the board, `:Plug sync` proposes removal when no one else declares it. To keep it, cancel, [copy its declaration](#install-from-one-copied-lua-file) into your personal configuration and review again.

### Recover a complete selection

**To reproduce a setup**, copy your personal Lua configuration, including its imports, and the matching `plug-lock.json` into the destination profile. Run `orbmux plug restore` in a terminal or `:Plug restore` in a normal client. Plug verifies the locked distributions first, then checks the plugins and dependencies they select with your personal declarations. It uses verified snapshots when available and fetches missing commits by ID. Even if every branch has moved, the review uses the recorded revisions and [tracking choices](#update-one-plugin-independently).

**To undo an update**, run `:Plug log` (`L` in `:Plug`), then press `b` to review the previous local lock. You can also run `:Plug rollback` or `orbmux plug rollback`. Compare the distribution and plugin commits and check whether Kanban will follow its own upstream or the distribution again. Press `d` for the diff, `n` to cancel or `y` to confirm. After a shell operation, run `:Plug reload` in each client when ready.

Use `:Plug restore kanban` or `:Plug rollback kanban` to limit the review to the board and its dependencies. The distribution revisions must already match the target lock and have local approval. Otherwise, omit the name to review the complete selection.

Both operations check your **current** personal declarations. If a source or requested ref conflicts, compare the reported declaration with the target lock and correct the mismatch before retrying. A `pin = true` blocks a rollback that would move that plugin. Repeat the review if the files, approvals or previous lock changed.

If a snapshot was altered, recover a verified copy. If the repository no longer serves a commit, restore access to that exact object. Plug never substitutes a branch tip.

Each machine needs its own approvals. Review newly requested sources and grant fresh approval for any revoked entry you still trust. The lock carries no credentials, local checkout paths, approvals, history, drafts or plugin data. Recovery leaves personal Lua, drafts and stored preferences intact.

**To reclaim space**, review `:Plug clean` or `orbmux plug clean`. Plug protects snapshots used by the current lock, the previous lock and open clients, including plugins waiting for their first trigger. After the last client reloads or exits, run clean again to review any newly unused snapshots. Local checkouts stay intact. The separate `orbmux --clean` startup option skips user Lua.

### Combine interfaces from distributions

Suppose Alice supplies a dashboard, reader and composer. Bob supplies a two-window layout. To keep Bob’s layout and Alice’s composer but use the built-in reader, put these choices in your own `init.lua`. The repositories and plugin name are examples.

```lua
local plug = require("plug")
plug.setup({
  { distribution = "alice/orbmux" },
  { distribution = "bob/tools" },
  { import = "plugins" },
})
plug.reader("bundled")
plug.place({ ["notes.lua"] = "popup" })
```

Nested configurations apply first, then distributions in list order, then your own declarations. Plug combines the choices as follows.

| Choice | What wins |
| --- | --- |
| `plug.dashboard` or `plug.layout` | The last home selection replaces the whole previous home. |
| `plug.reader`, `plug.composer` | Each role uses its last selection. For dashboard, reader or composer, `"bundled"` restores the built-in provider and `false` disables the role. |
| `plug.tabs`, `plug.attach`, `plug.connect` | Each call replaces that entire policy, including its mappings, layouts or allowed connections. |
| `plug.place` | Each plugin keeps its last placement. |
| `plug.style` | Highlight names and key mappings merge individually for each role or window. A later status line replaces the whole earlier one. |

A provider can come from another selected distribution. A [connection](#connect-plugin-views) or [attachment](#choose-what-opens-on-attachment) handler must live under `plugin/` in the same configuration as its policy. For example, Alice’s `plug.attach({ script = "route.lua" })` selects Alice’s `plugin/route.lua`. Your own `plug.attach` must select your own script. Choose unique filenames across scripts and plugin aliases. If they collide, rename an entry and update its references, or remove one of the declarations.

Each downloaded script runs in its own Lua state after review. Scripts in one repository can require the same modules under its `lua/` directory. Each script gets its own module cache, persistent data and private access checks. Storage follows the profile, canonical Git source and relative script path across revisions. Shared storage uses an opaque per-profile identifier. Moving or renaming a script changes its identity. Approval covers the exact revision and tree. Revoking a publisher also affects scripts inherited through that publisher.

Plug checks style and connection targets against the final layout. If a replacement removes a referenced window, `:Plug health` shows both origins. Fix the declarations or restore the window, then run `:Plug reload`. A rejected layout leaves the previous authorized layout and unsent drafts in place. Use `orbmux --clean` to recover at startup. Returning from the Ctrl+G editor leaves the attachment policy alone.

## Generate a local plugin

With Orbmux on your `PATH`, run these commands from a directory where you want to keep a new project.

```sh
orbmux plug new my-board
cd my-board
orbmux plug test . --fixture fixture.json --command MyBoard
orbmux plug playground . --fixture fixture.json --command MyBoard
```

Look for **Review changes** in the JSON report and on the board. Press `j` to select **Run tests** and `k` to return. In another pane, edit the heading in `lua/my_board/init.lua` and save. The board updates in place. Press Ctrl+C to exit.

The generator creates a new directory under an existing parent. Use a name that starts with a letter and separate words with hyphens or underscores. An optional `.orbmux` suffix stays out of the command name. Orbmux leaves existing files, directories and symlinks untouched. It skips personal configuration, Git and network access.

The entry point in `plugin/my_board.lua` registers `:MyBoard` and the named `board` view. To use live threads, add the directory entry from `setup.lua` to your Plug configuration. Run `:Plug reload`, review the directory and approve it if you trust it. Open `:MyBoard`. The snippet enables [automatic reload](#watch-a-local-plugin) with `dev = true`.

## Open a plugin in the terminal playground

From the Orbmux checkout, open the [Kanban example](../examples/kanban.orbmux/plugin/kanban.lua) with invented threads. No running orb, account or installation is required.

```sh
orbmux plug playground examples/kanban.orbmux --command Kanban
```

1. Look for **Playground** at the top. Use `h/l` to change groups, `j/k` to move between cards and `/` to filter. Press Enter to open a synthetic conversation, then `q` to return.
2. Resize the terminal. In another pane, edit the board heading and save. Orbmux watches the checkout and runs the same [named reload](#reload-one-local-plugin) as a live client. A broken save leaves the last working board in place. Fix the file and save again.
3. Open a card and press `i` to compose. **Inside the playground**, Ctrl+G simulates an external edit by appending ` edited`. Ctrl+F simulates an editor failure and keeps the text. Enter simulates submission locally. The live client's Ctrl+G behavior is unchanged.
4. Ctrl+R starts over with fresh draft and plugin state. Ctrl+C exits from any view, including a failed draw.

Use the [two-host fixture](../examples/interfaces/pane.json) to select `devbox/main` even though both hosts have a thread called `main`. The real terminal controls width and height.

```sh
orbmux plug playground examples/kanban.orbmux --command Kanban --fixture examples/interfaces/pane.json
orbmux plug playground examples/dashboard.orbmux --dashboard home
orbmux plug playground examples/reading.orbmux --reader live
orbmux plug playground examples/reply.orbmux --composer draft
```

Pass one directory or Lua script. Repeat `--dependency DIR` for explicitly chosen local libraries. Without a selector, a single entry opens directly. For several entries use `j/k` and Enter. You can also use `--key '<prefix>T'` or `--statusline`.

The playground loads only the chosen local code and synthetic data. Use a checkout you trust. It skips personal configuration, live credentials, daemon requests and external processes. Unsupported actions stay local and show a message. Drafts and simulated submissions disappear on reset or exit. For a JSON report, use `plug test`.

### Replay a question and a reconnect

The [two-host fixture](../examples/playground/two-hosts.json) starts with two parked agents. Both threads are called `main`. From the repository root, open the board and highlight Release.

```sh
orbmux plug playground examples/kanban.orbmux --command Kanban --fixture examples/playground/two-hosts.json
```

In the playground, use the following commands in order. Each action uses the highlighted thread's full address. A host action affects every synthetic thread on that execution host.

| Command | What to check |
| --- | --- |
| `:Play agent start` | Release moves to Working. Build stays parked. |
| `:Play agent question` | Release waits for an answer. |
| `:Play host disconnect` | The card moves to Other and keeps its question. |
| `:Play host reconnect` | The question reappears on the same thread. |
| `:Play agent finish` | Release finishes and the question clears. |
| `:Play reset` | Pending steps are cancelled. Both agents start fresh with the original fixture and empty drafts. |

These commands exist only in the playground. Ctrl+R also resets the session. To repeat the sequence automatically, pass the [Lua scenario](../examples/playground/question.lua). Run the second command in CI for JSON checkpoints with a virtual clock.

```sh
board=examples/kanban.orbmux
fixture=examples/playground/two-hosts.json
steps=examples/playground/question.lua
orbmux plug playground "$board" --command Kanban --fixture "$fixture" --scenario "$steps"
orbmux plug playground "$board" --command Kanban --fixture "$fixture" --scenario "$steps" --headless --width 50 --height 24
```

The fifth checkpoint should show `devbox/main` online with status `turn_finished` at 2000 ms. Headless replay advances time without sleeping. It reports synthetic status and request kinds only. A failed assertion exits with a nonzero status. Try the [intentional mismatch](../examples/playground/mismatch.lua) to see step 1 report that it expected `waiting_for_you` and observed `working`.

```sh
orbmux plug playground "$board" --command Kanban --fixture "$fixture" --scenario examples/playground/mismatch.lua --headless
```

To write a scenario, return a list of up to 256 plain tables from restricted Lua. Each table needs an `action` and a full `target` like `devbox/main`. Use `after_ms` for a delay of 0 to 60,000 milliseconds since the previous step. The optional `expect` table can check `online`, `status` and `pending`. Use `pending = "none"` to check that no request remains. See [OrbPlayStep](lua/orb.lua) for the LuaLS fields.

## Test a local plugin without a daemon

Use `orbmux plug test` to run a dashboard, reader, composer, command, mapping or status formatter against a JSON file that describes one pane. From the Orbmux checkout, try the [sample pane](../examples/fixtures/pane.json) with these local plugins.

```sh
sample=examples/fixtures/pane.json
orbmux plug test examples/dashboard.orbmux --fixture "$sample" --dashboard home
orbmux plug test examples/finder.orbmux --fixture "$sample" --command Find
orbmux plug test examples/statusline.orbmux --fixture "$sample" --statusline
orbmux plug test examples/statusline.orbmux --fixture "$sample" --statusline --width 16
orbmux plug test examples/teams.orbmux --fixture "$sample" --key '<prefix>T'
```

- The [dashboard](#start-in-a-lua-dashboard) selects `devbox/review`. Its single matching row keeps the original index `2`. Add `--query ""` to see all four rows.
- [Find](../examples/finder.orbmux/plugin/finder.lua) treats `v1.2` literally. Its single result has address `devbox/review`. The thread named `Review v1X2` on `laptop` has the same ID and stays out of the results.
- The [status formatter](../examples/statusline.orbmux/plugin/statusline.lua) returns `2 working · 1 waiting` at 50 columns and `W2 ?1` at 16. The offline builder contributes nothing to the totals.
- The [team mapping](../examples/teams.orbmux/plugin/teams.lua) returns the same `team_preview` as `--command Teams`. A `null` host or provider leaves that choice open. No agents start.

To try an edit from Neovim, save the file and run the following from the checkout with `finder.lua` in the current buffer. Change `--query` to try another search without editing the fixture.

```vim
:!orbmux plug test %:p:S --fixture examples/fixtures/pane.json --command Find --query build
```

### Choose the plugin and input

Pass a directory to load its `plugin/*.lua` files in filename order, or a single `.lua` file to load just that script. A script under `plugin/` can require modules in the plugin root’s `lua/` directory. A standalone file uses `lua/` beside it. The command uses the client's [restricted Lua API](#client-api-v1) and skips ambient configuration, dependencies from other plugins, approvals and the lockfile. Only run code you intend to test.

Use a regular JSON file up to 1 MiB. All fields are optional. An empty object `{}` works for commands that need no data.

| Field | Meaning | Default |
| --- | --- | --- |
| `threads` | Ordered array of visible [thread summaries](#client-api-v1) in this pane | `[]` |
| `tabs` | Up to 16 [client tabs](#switch-client-tabs) in display order | `[]` |
| `dashboard` | [Synthetic dashboard](#manage-sessions-from-a-lua-dashboard) with optional `workspace`, `selected_session`, `workspaces`, `hosts`, `sessions`, `threads`, `archived_sessions` and `archived_threads` | Omitted |
| `dashboard_key` | One local key to try after drawing the initial view with `--dashboard` | Omitted |
| `events` | Up to 32 events to replay in order before running the requested callback | `[]` |
| `query` | Picker text or committed view filter, overridden by `--query` | Initial picker query or empty filter |
| `previews` | Pass synthetic `last_user_message` and `last_agent_message` fields from online rows to the picker or live view | `false` |
| `width` | Pane width in terminal cells from 1 to 65535, overridden by `--width` | `80` |
| `height` | Pane height in rows from 1 to 65535, including the mode line | `24` |

Each thread needs a unique pair of `execution_host` and `thread_id`. The session address defaults to that same pair. Names default to their IDs, `workspace_name` to an empty string, `status` to `parked` and `online` to `true`. Omit `provider` and `pending_request` when unknown. Use synthetic data because plugins can include it in results or errors.

Each tab needs a unique string `id` (1–100 ASCII letters, digits, dots, underscores or hyphens), a `name` and a positive integer `windows` count. The optional `workspace_name` and `session_name` default to empty strings and `active` defaults to `false`. At most one tab may be active. A minimal fixture for [`:FindTab`](#search-open-tabs) is `{"tabs":[{"id":"tab-2","name":"review","windows":2}]}`.

To exercise [event handlers](#connect-plugin-views), save this fixture as `events.json`. The `index` is one-based and points into `threads`. Omitted `tab` and `window` names default to `main`. Only the chosen plugin runs. Its handlers can use `orb.emit` to exercise custom events locally.

```json
{
  "threads": [{ "execution_host": "devbox", "thread_id": "review" }],
  "events": [
    { "name": "WindowFocused", "tab": "review", "window": "threads" },
    { "name": "ThreadSelected", "tab": "review", "window": "threads", "index": 1 },
    { "name": "BufferChanged", "window": "notes", "buffer": "Todo", "revision": 4 },
    { "name": "ThreadEnter", "index": 1 }
  ]
}
```

Save the [event tracing example](../examples/connections/trace.lua) as `trace.lua` and run `orbmux plug test trace.lua --fixture events.json --command Trace`. The title should be `threads picked review`. The filename supplies the namespace in `trace.lua:Seen`.

### Read the result

Success prints one JSON object. Its `kind` tells you what the callback requested.

| Kind | Result |
| --- | --- |
| `reader` | A validated [reader layout](#customize-the-conversation-reader). The report contains only the kind. |
| `composer` | A validated [composer layout](#customize-the-prompt-composer) for all four draft kinds. The report contains only the kind. |
| `picker` | Title, prompt and ordered rows with address, label, highlights and preview lines |
| `threads` | Panel title and the matching thread addresses in `rows` |
| `statusline` | Display text clipped to the pane width |
| `buffer` | Name, initial text, editability and local mappings. A custom view also reports its `canvas` with the editor rectangle, its `regions` with the initial selection and drawings, or its `panels` with the active and archived settings for each page. |
| `team_preview`, `next_thread`, `compose` | Proposed roles, requested status or a request to open the composer |
| `dashboard_action` | Requested operation in `action` and its bound synthetic rows in `target` when applicable |
| `handled` | The callback returned without requesting an action |

For a picker, each row’s `address` holds the thread address, the tab ID or the plugin’s custom ID. The runner evaluates `items` and stops before selection. To exercise a custom `on_select` callback, press Enter in the [playground](#open-a-plugin-in-the-terminal-playground) or client.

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

## Reload one local plugin

Use **`:Plug reload NAME`** to try an edit in one approved local checkout. Use the plugin name shown by `:Plug`, which defaults to the directory basename. Use **`:Plug reload`** for a personal script, a configuration change or a full refresh of this client.

Try a named reload with the [Kanban example](../examples/kanban.orbmux/plugin/kanban.lua). In a fresh profile, copy the `examples/kanban.orbmux` directory to `~/src/kanban.orbmux` and add this declaration to `init.lua`.

```lua
require("plug").setup({
  { dir = "~/src/kanban.orbmux", name = "kanban" },
})
```

1. Run `:Plug install`, review the local directory and confirm. Open `:Kanban`.
2. Leave the board open. In any editor, change the heading in `~/src/kanban.orbmux/plugin/kanban.lua` from `"Kanban  "` to `"My board  "` and save.
3. In the board, run `:Plug reload kanban`. Each open copy of the board shows the new heading in place. The command that opened it runs only when you invoke it.

Reloading a library also rebuilds its loaded dependents, including indirect dependents. Plug switches the group together after checking the new code, active view factories and first draws. Unrelated plugins keep running with their existing state. Deferred plugins stay on demand. Lua variables in a replaced plugin start fresh unless you [transfer state explicitly](#keep-collapsed-columns-across-reload).

If a draw or factory fails, the previous approved group stays usable. Open `:Plug health` for the file, line and error, then fix the source and retry. If a view was opened directly with `orb.view.open`, close it with `q` before retrying or [give it a named factory](#rebuild-an-open-view).

A named reload never fetches code or approves a new source. If the directory target or dependencies changed, review the configuration and run `:Plug install`. A revoked source cannot keep running.

To run the same checks automatically on save, [watch the local plugin](#watch-a-local-plugin).

### Keep collapsed columns across reload

The [Columns board](../examples/columns.orbmux/plugin/columns.lua) remembers which columns you folded in each tab. Try it in a fresh profile. Copy `examples/columns.orbmux` to `~/src/columns.orbmux` and add this to `init.lua`.

```lua
require("plug").setup({
  { dir = "~/src/columns.orbmux", name = "columns" },
})
```

1. Run `:Plug install`, review the local directory and confirm. Open `:Columns`. Press `l` then `x` to collapse Build. Its card disappears and the heading reads `> Build [+]`.
2. Run `:Tab new review`, open `:Columns` and press `x` to collapse Plan. Build stays open here.
3. Edit `~/src/columns.orbmux/plugin/columns.lua`. Change the heading from `Columns v1` to `Columns v2`. Leave the snapshot version alone. Run `:Plug reload columns`. Check for `Columns v2` and `> Plan [+]`, then run `:Tab prev` to see `Columns v2` and `> Build [+]`.
4. To break restoration, change `assert(old.version == 1)` to `assert(old.version == 2)` and run `:Plug reload columns` again. Dismiss the error and press `h` then `l` to verify the previous board still works. Check `:Plug health`, change the assertion back to `== 1` and retry the named reload.

**What crosses the reload.** Register `orb.lifecycle` once during loading or setup. Each hook is optional and runs per loaded plugin instance, even when several windows share it.

- On first activation, `on_load()` runs after setup. A full `:Plug reload` starts fresh Lua state.
- During `:Plug reload NAME`, the old `on_save()` returns a plain table with a positive integer `version` chosen by the author, or `nil` for a clean start. Treat saving as read-only so a failed attempt leaves the old instance usable.
- Orbmux loads replacements in dependency order. After `on_load()`, it calls `on_restore(old)` with a copy when a snapshot exists. Check the version here before rebuilding views. Hooks cannot move focus, write durable data or submit prompts.
- After the group switches, `on_unload()` runs once per retired instance in reverse dependency order. A cleanup error appears in diagnostics and the new code stays active.

Snapshots use the [plain data limits of `orb.emit`](#connect-plugin-views). Use booleans, finite numbers, UTF-8 strings, dense arrays and string-keyed tables. Stay within 256 values including the root, depth 8 and 16 KiB of UTF-8 including keys. Cycles, metatables, functions and handles fail the reload. The board opts for a clean start if it has tracked more than 60 views since loading.

**Separate each window.** Call `orb.view.id()` inside a [named view](#rebuild-an-open-view) or dashboard factory. The opaque string identifies that open view across named reloads, even when two tabs show the same document. Use it as a key for the view's collapsed columns. Closing the view, a full reload or a restart can change the ID.

Orbmux already tracks document text, carets, scrolling, filters and stable selections. Keep private data and grants out of snapshots. Instances that read protected data or lose access cannot pass state to their successors. Orbmux keeps private drafts under host control. Ctrl+G still opens the external editor.

## Save local preferences

Use `orb.storage` for settings that should survive a client restart. For state tied to one open window, use [named reload snapshots](#keep-collapsed-columns-across-reload).

Try the [Preferences example](../examples/preferences.orbmux/plugin/preferences.lua) with temporary data first. From the Orbmux checkout, run

```sh
orbmux plug playground examples/preferences.orbmux --command Preferences
```

Press `t` to hide the extra detail. The board saves `false` and shows **Details off · present · r1**. Press `d` to restore the default. The board shows **Details on · deleted · r2**. Ctrl+R resets the playground to **missing · r0**. Ctrl+C exits. Each playground starts with a private store and leaves your regular profile untouched.

To try persistent settings, copy the example to `~/src/preferences.orbmux`. In a fresh profile, add the following to `init.lua`.

```lua
require("plug").setup({
  { dir = "~/src/preferences.orbmux", name = "preferences" },
})
```

1. Run `:Plug install`, review the local source and approve it if you trust it. Open `:Preferences` and press `t`. Restart the client and run `:Preferences` again. The setting stays off at revision 1.
2. Open `:Preferences` in another client using the same profile. Press `d` there and watch the first client follow the change. Restart again to see the deletion at revision 2.
3. Press `s` in one view to stop its watch. Change the setting in the other client. Press `t` in the stopped view. The stale edit reports a conflict and displays the saved version. Review it before editing again. Press `r` to refresh manually or reopen the view to resume watching.

### Read and update one key

This command treats a missing or deleted preference as enabled. If another client wins the race, it leaves that change in place and logs a warning in `:Messages`.

```lua
orb.command("ToggleDetails", function()
  local value, meta = orb.storage.get("details")
  if not meta.fresh then
    orb.log.warn(meta.error or "Preferences unavailable")
    return
  end
  local show_details = value ~= false
  local result = orb.storage.set("details", not show_details, meta.revision)
  if result.status == "conflict" then
    orb.log.warn("Details changed elsewhere. Review the saved setting before retrying.")
  elseif result.status == "rejected" then
    orb.log.warn(result.error or "Could not save details")
  end
end, { desc = "Toggle details" })
```

| Call | Result |
| --- | --- |
| `orb.storage.get(key)` | A copy of the value and metadata. Check `meta.fresh` and `meta.status`. A `present` value can be `false`. A `missing` key has revision 0. A `deleted` key keeps its revision. On `unavailable`, check `meta.error` before retrying. |
| `orb.storage.set(key, value[, expected_revision])` | A result table. `committed` acknowledges a durable local write. `conflict` means the expected revision differs from the stored revision. On `rejected`, check `result.error` for the cause. |
| `orb.storage.delete(key[, expected_revision])` | The same result as `set`. Deleting creates a revisioned record, so an older writer cannot silently recreate the key. |
| `orb.storage.watch(key, callback)` | A stop function, or `nil` and an error. Orbmux calls the callback asynchronously with `value, meta` for the initial snapshot and later changes in order. A burst can skip intermediate revisions. Calling `stop()` twice is safe. |

Each key has its own revision. A successful write or deletion increments it by one, up to 9,007,199,254,740,991. Pass the revision you displayed to protect the user's edit. Omitting it uses the last revision this plugin instance observed through a read, watch or committed write. An unseen write uses revision 0 and can only create a key. Read again after a conflict and let the user decide what to do. Separate writes to two keys can succeed independently.

The write result includes `status`, `fresh`, `revision` and an optional `error`. Only `committed` confirms a save. On `conflict`, `revision` identifies the winning version. If an error reports uncertain durability, a new revision may already be visible. Refresh in a new command before retrying.

The first `get` in a command, mapping or event handler refreshes the snapshot. During drawing and watch callbacks, `get` reads the cached copy. A cached snapshot at least 200 ms old returns `fresh = false`. For sources that require approval, an expired cache returns `unavailable` until the worker checks approval again. Orbmux checks watched keys for changes from other clients about every 200 ms. Use a watch to keep the view up to date or call `get` from a command to refresh manually.

### Scope and limits

Clients share settings only within the same local profile and approved source. Approved updates of the same Git repository retain the data. A local checkout uses its reviewed canonical directory. Giving another checkout the same plugin name does not transfer preferences. Changing workspace or thread leaves the local preference in place.

The host stores local records under `$XDG_DATA_HOME/orbmux/plugin-data/`, normally `~/.local/share/orbmux/plugin-data/`. The subdirectory identifies the source and profile. Orbmux keeps preferences separate from approval files, Git snapshots and drafts. Lua receives no filesystem handle.

- Use UTF-8 keys of 1–128 bytes without control characters. Each source can have 256 keys including deleted records, with a total storage limit of 1 MiB.
- Store booleans, finite numbers, UTF-8 strings, dense arrays and string-keyed tables. Each value may use up to 16 KiB of JSON, 256 values including the root and depth 8. Use `delete` to clear a preference. Cycles, metatables, functions and handles are unsupported.
- Each plugin instance may have 32 watches. Register them during loading, in a view factory or in an action. A factory or view-local mapping ties the watch to that view. Update cached display state inside callbacks and draw from that state. Watch callbacks cannot write back or start new watches. If a callback fails, Orbmux stops that watch and records the failure in `:Messages`. Closing or replacing the owner retires its watches.
- Save from a command, mapping or event handler, with at most eight write attempts per invocation.
- Keep secrets, conversation text and unsent drafts out of preferences. Receiving protected input, such as a conversation excerpt, a nonempty search query or an edited line, disables storage for that instance. Live debugger evaluation has the same effect. Reload the plugin to start with a clean instance.
- Draft and private reader callbacks have no storage access. Loading a module, staging a replacement or drawing a frame cannot save preferences.
- If a limit is reached, reduce the value or reuse an existing key. If a record is unreadable, preserve the file and restore a known good copy before retrying. The host rejects the operation without truncating previously accepted data.

## Open a shared storage view

Use `orb.storage.workspace` for a board shared within one named workspace. Use `orb.storage.daemon` for settings that apply across workspaces on the same daemon. Each grant belongs to one source and one namespace. Both handles use the [local revision rules](#read-and-update-one-key) and support asynchronous watches. Only the reviewed handle can access records.

| Workspace operation | Daemon operation | Result |
| --- | --- | --- |
| `orb.storage.workspace.get` | `orb.storage.daemon.get` | A copy of the value and metadata for this key |
| `orb.storage.workspace.set` | `orb.storage.daemon.set` | A write result with the current revision on conflict |
| `orb.storage.workspace.delete` | `orb.storage.daemon.delete` | A write result, with a new revision on deletion |
| `orb.storage.workspace.watch` | `orb.storage.daemon.watch` | A cancellation function or `nil` and an error |
| `orb.storage.workspace.conflict_policy` | `orb.storage.daemon.conflict_policy` | [Choose a policy](#choose-a-conflict-policy) for the namespace or a single key |
| `orb.storage.workspace.on_conflict` | `orb.storage.daemon.on_conflict` | Register a client-side merge function |

### Try the board

1. Copy the [cards.lua example](../examples/shared.orbmux/plugin/cards.lua) into your Orbmux configuration directory as `plugin/cards.lua`. Check for an existing file first. Run `:Plug reload` and create or select a workspace named **Release**.
2. Follow [Give a board access to Release](public-protocol.md#give-a-board-access-to-release). The command `orbmux plug storage-id cards.lua` identifies this installation. The daemon owner uses that ID to grant access and create a private direct profile.
3. Run the printed `:Plug storage cards.lua board PROFILE` command. Use an absolute path or a path relative to the Orbmux configuration directory. Check the source and dependencies, daemon UUID, workspace name and UUID, namespace, permissions, grant epoch and expiry. Scroll with `j` and `k`. Press `y` to accept, `r` for read-only access or Esc to decline.
4. Open the board in a second client. You can reuse the same profile for the same installation. For another checkout, give its source ID [a separate grant with `--share`](public-protocol.md#choose-the-source-scope-and-permissions). Press `x` in the first board. Both boards should show `[x] Review changes · r1` for a new record.
5. On the second board press `j` to select **Run tests** and `f` to show only open cards. On the first board press `d` to reset **Review changes**. The second board should show the restored card above **Run tests**, with **Run tests** still selected and **Open only** still active. Use `j` and `k` to move, `f` to clear the filter and `r` for an extra read.
6. Press `q` or run `:Plug unstorage` to close the view. Its records remain on the daemon. To try the calendar, issue a separate grant with `--scope daemon` and run `:Plug storage cards.lua calendar PROFILE` with that grant's profile.

### Build a scoped view

Declare a [named view](#rebuild-an-open-view) with a read-only buffer and selectable regions. A factory or local mapping can read a key immediately with `get`. To start with a loading state and follow changes, register a watch in the factory. The [example](../examples/shared.orbmux/plugin/cards.lua) uses both approaches.

```lua
local board = orb.storage.workspace
local done, info
local stop, err = board.watch("reviewed", function(value, meta)
  done, info = value, meta
end)
-- Show err in the view if stop is nil. Call stop() to cancel early.
```

In a local mapping, save against the revision displayed to the operator. On conflict, read again and let the operator review the winner before retrying.

```lua
if info and not info.blocked and (info.fresh or info.offline) then
  local result = board.set("reviewed", not done, info.revision)
  if result.status == "conflict" or result.status == "pending" then
    done, info = board.get("reviewed")
  end
end
```

### Follow shared changes

- Each watch gets an initial snapshot, newer revisions and changes to offline or pending state. A missing key starts at revision 0. Deleting a key delivers `nil` with `meta.status == "deleted"` and the new revision. A stored `false` is present.
- The view worker [checks the watched keys together](public-protocol.md#watch-shared-keys) about every 200 ms. Bursts can skip intermediate revisions. If the worker sees a gap it keeps the last snapshot, marks it stale and requests the latest one. Duplicate or older replies never replace a newer revision.
- Inside the renderer and watch callbacks, `get` reads only the cache. Before the first result it returns `nil` with `meta.status == "loading"`. Check `meta.stale` for an aging copy or a revision gap. Read metadata describes the instant of the read. The revision check on a write protects against later changes.
- Orbmux redraws the same view. Use stable region IDs and keep private filters in the factory. Watch callbacks may change local Lua state, read the cache or cancel subscriptions. They cannot write, register another watch, move focus or act on a thread. A callback error or timeout stops that subscription.
- A factory or mapping may request up to eight operations, including watch registrations. Each view holds up to eight watches and 256 cached keys. Call the returned function to cancel a watch. Repeated calls are safe. Closing the view, replacing its owner or losing read access retires its subscriptions.

The host runs the approved source in a fresh Lua instance per view. The ordinary plugin and other scopes receive `unavailable` for reads and `rejected` for writes. The shared instance has no live debugger, log sink, local preferences, draft access, thread data, inter-plugin messaging or reload snapshots. Keep initialization independent of those facilities. A shared view uses its own region mappings, with `q`, Esc and `:` reserved for the host.

### Edit shared records offline

Open the [board](#try-the-board) while connected to a daemon that advertises [plugin receipts](public-protocol.md#recover-a-lost-plugin-receipt). Wait for the first revision on each card. Orbmux saves the last confirmed state for each key, including a confirmed absence at revision 0. Older daemons support connected edits only. The first receipt-backed write upgrades that namespace’s storage format. [Check compatibility before downgrading](public-protocol.md#identity-and-migration).

1. In a test setup, leave the client's local orb running and disconnect its separate storage daemon. Wait for **offline** in the footer.
2. With a read/write review, press `x` twice on **Review changes**. The card returns to its starting value and shows `pending 2`. Select **Run tests** with `j` and press `d`. The footer should show `pending 3`.
3. Close the view or restart the client. Open the same `:Plug storage cards.lua board PROFILE` and review it again. The pending values and original revisions survive. Read-only review lets you inspect the board without sending edits.
4. Reconnect the storage daemon with the read/write view open. The first key advances two revisions, the second advances one. If another client changed a key, that sequence stays blocked and independent keys continue.

| What the plugin sees | Meaning |
| --- | --- |
| `meta.offline` | The view is using its last authorized copy. Only previously read or watched keys are eligible for offline edits. |
| `meta.pending` | Number of outstanding edits to the key, including any blocked ones. A read returns the latest local value or deletion. |
| `meta.revision` | Last confirmed revision. Use it for successive local edits until a receipt advances it. |
| `meta.blocked` | Delivery stopped for this key. Keep it visible for review and stop requesting writes. |
| `result.status == "pending"` | Orbmux saved the edit locally. The daemon may already have applied it if a reply was lost. |

The client keeps the private cache and queue under `$XDG_STATE_HOME/orbmux/plug/plugin-offline` (default `~/.local/state/orbmux/plug/plugin-offline`). Each configuration supports 128 pending edits across 32 grants, up to 256 observed keys per grant, in an 8 MiB snapshot with 64 KiB reserved for recovery. When full, it refuses new edits and retains outstanding work. Grant files, prompts and private drafts stay separate. Local preferences remain available.

### Review blocked edits

Run `orbmux plug storage-queue list` in the **client** profile. Each JSON row includes a sequence ID, destination binding, confirmed revision, edit count, whether delivery started and the blocking reason. It omits record keys, values and credentials. Use the current ID after any new edit.

- **access** means the grant expired, permissions changed or Orbmux could no longer verify the profile or source. Remote revocation is detected on reconnect. Local expiry and file changes apply even while offline. Losing read access clears the view. A replacement grant alone leaves previous edits blocked.
- **rejected** means the daemon declined the write, for example when it reached its quota. Correct the cause before requesting release.
- **uncertain** means Orbmux cannot prove whether the daemon applied the edit. Receipts expire seven days after the first attempt. Verify the record on the original daemon before discarding anything.
- **conflict** means another writer changed the base revision. Orbmux retains the full outstanding sequence. Automatic replay stops for this key.

To test recovery on a disposable board, disconnect its storage daemon, make an edit and revoke its grant on the granting host before reconnecting. After the view closes, run the list command. To **discard** a known test sequence, copy its ID into the following command and list again.

```sh
orbmux plug storage-queue discard ID
orbmux plug storage-queue list
```

Discard removes every local edit for that ID. It cannot undo a daemon commit. To **release** eligible blocked work instead, obtain a live read/write grant for the original source, daemon, scope and namespace. Review the binding and run `orbmux plug storage-queue release ID cards.lua PROFILE`. Open the reviewed read/write view to resume delivery. Delivery of an unsent sequence requires an unchanged base. A changed base or confirmed conflict stays blocked for fresh review after release. An outstanding attempt requires the original binding and a valid receipt window. An uncertain receipt cannot be released.

### Resolve competing edits

**Manual review is the default.** If the plugin is missing or fails to load, use the original client configuration and direct profile. Run these commands in a private terminal. Replace `ID` with the sequence ID from the list and `PROFILE` with the original profile path.

```sh
orbmux plug storage-queue list
orbmux plug storage-queue review ID PROFILE
```

With live read access, `review` prints the key, confirmed `base`, ordered `edits`, current `remote` record and a `review` token. Each edit has an ID, a value and a deletion flag. A missing base has revision 0. A deletion keeps its revision. If the board went from A to B to C and a peer wrote D, review shows both B and C. If B already committed, Orbmux recovers its receipt and shows B as the base with only C outstanding. An uncertain receipt stops review.

Choose **one** command. Use the returned `id` and `review` fields for `ID` and `REVIEW`. All choices require live write access.

| Choice | Command | Result |
| --- | --- | --- |
| Keep D | `orbmux plug storage-queue resolve ID PROFILE REVIEW remote` | Retire all pending edits for this key. D keeps its revision. |
| Keep C | `orbmux plug storage-queue resolve ID PROFILE REVIEW local` | Save the final local value or its deletion. |
| Delete | `orbmux plug storage-queue resolve ID PROFILE REVIEW delete` | Record a deletion against the reviewed revision. |
| Combine | `orbmux plug storage-queue resolve ID PROFILE REVIEW merge < merged.json` | Read one [bounded value](#scope-and-limits) from standard input. JSON null is invalid. |

The token identifies the exact grant, sequence and remote record. If anything changes, review again. A new write replaces all outstanding edits with one conditional operation before delivery. A competing write that wins the race restores the original sequence for review. A `pending` result means the reply is missing. Reopen the read/write view to recover the same receipt. A `committed` result includes the new revision.

### Choose a conflict policy

Register during plugin initialization or in a view factory. Each call returns `true` or `nil` and an error. A key overrides the namespace default, regardless of registration order. Each namespace supports up to 256 overrides.

```lua
local board = orb.storage.workspace
assert(board.on_conflict(function(c)
  if c.key ~= "title" or c.local_deleted or c.remote_deleted then return nil end
  if c.remote_value == c.base then return c.local_value end
  return nil
end))
assert(board.conflict_policy("manual", "owners"))
assert(board.conflict_policy("remote", "last_seen"))
```

- `conflict_policy(policy[, key])` accepts `manual`, `local`, `remote` or `custom`. The first three correspond to manual review, keeping the final local edit or keeping the daemon record.
- `on_conflict(callback)` registers a resolver and selects `custom` as the namespace default. To limit it to one key, set the default back to `manual` and set that key to `custom`.
- The callback gets read-only copies of `key`, `pending`, `base`, `local_value`, `remote_value`, `base_revision`, `remote_revision`, `base_deleted`, `local_deleted` and `remote_deleted`. Pending edits share the confirmed base revision.
- Return one plain value, including `false`, to save it. Return `orb.storage.workspace.DELETE` or `orb.storage.daemon.DELETE` to delete. Return `nil` to leave the decision to the operator.
- Only a reviewed read/write client handles queued conflicts. Conflict resolvers run in the client. [Daemon scheduling plugins](terminal-daemon.md#schedule-work-on-each-host) have a separate Lua environment. Use a self-contained function without captured variables. Each invocation gets a fresh interpreter, 16 MiB and 100 ms. There are no actions, storage calls, plugin globals or file access. Missing resolvers, errors, timeouts and invalid results leave both versions available. Other keys keep moving.

### Compare a three-way merge with manual review

1. Install [merge.lua](../examples/merge.orbmux/plugin/merge.lua) as `plugin/merge.lua` in two independent client configurations. Use a disposable storage daemon separate from the first client's local orb. Follow the [grant example](public-protocol.md#give-a-board-access-to-release) with `orbmux plug storage-id merge.lua`, a fresh namespace and a separate read/write grant for each source. Add `--share` to the second grant for the same namespace and workspace.
2. In the first client run `:Plug storage merge.lua counters PROFILE` and press `y`. Once both rows show `missing r0`, press `s` to seed them at `0/0 r1`.
3. Disconnect the storage daemon. Wait for **offline**, press `l` to increment the left counters and wait for `1/0 r1 pending 1` on both rows. Close the view with `q`.
4. Reconnect the daemon. Open the same view in the second client with its own profile. Press `r` to increment the right counters. Both rows should show `0/1 r2`.
5. Reopen the first view read/write. The resolver combines independent changes into `merged 1/1 r3`. The key override leaves `manual 1/0 r1 blocked`. In the first client's shell, list and review the remaining sequence. Confirm that the base is `0/0`, the pending edit is `1/0` and the remote value is `0/1`. Substitute the returned ID and token below.

```sh
printf '%s\n' '{"left":1,"right":1}' | orbmux plug storage-queue resolve ID PROFILE REVIEW merge
```

Both clients should now show `1/1 r3` on both rows. The [integration test](../tests/plugin_storage_views/policies.rs) compares the saved values and revisions. The example defers simultaneous changes to the same counter. To try the daemon-wide scope, use a daemon grant and `:Plug storage merge.lua totals PROFILE`.

### Change or end access

- Moving focus leaves the destination pinned. Opening a new profile in the same pane closes the previous view before review. Other authorized panes keep their own instances.
- On the granting daemon, run `orbmux integration read-only NAME` to remove write access or `orbmux integration revoke NAME` to end access. Orbmux checks authority around requests and periodically while idle. Loss of read access, a failed identity check or a replaced source closes the instance and clears its output. Reopen with a fresh review.
- The first grant for a workspace adds a stable ID to its saved membership. Deleting and recreating that workspace requires a new grant even if the name matches. Another checkout needs its own source ID and explicit `--share` for the same namespace. See [storage identity and permissions](public-protocol.md#choose-the-source-scope-and-permissions).

## Watch a local plugin

Run **`:Plug dev NAME`** in the client where you want saves to reload an approved local directory. Use the name shown by `:Plug`. Any editor works. Plug watches `plugin/*.lua` and Lua modules under `lua/`, including additions, deletions and saves by rename. It groups rapid changes into one [named reload](#reload-one-local-plugin) and discards an older edit if a newer one arrives during validation.

**Try a save and repair.** Follow the [Columns setup](#keep-collapsed-columns-across-reload) through step 2. Keep both tabs open with Build folded in the first and Plan folded in the second.

1. Run `:Plug dev columns`. Look for `Watching · columns`. Check the watch status in `:Plug health` and press `q` to return.
2. Edit `~/src/columns.orbmux/plugin/columns.lua`. Change `Columns v1` to `Columns v2` and save. Look for the new heading and `> Plan [+]`. Run `:Tab prev` to see the same heading and `> Build [+]`.
3. Add a line containing only `local =` at the top and save. The previous board stays usable. Open `:Plug health` in this client to find the file and line. Remove the bad line, change the heading to `Columns v3` and save. Check both boards again.
4. Run `:Plug dev columns off`. After `Watch off · columns`, another save leaves this client unchanged. Run `:Plug reload columns` to apply the edit manually or `:Plug dev columns` to watch future saves.

**Start watching on launch.** Watching defaults to off. To opt in after approval, add `dev = true` to the existing local declaration in `init.lua`.

```lua
require("plug").setup({
  { dir = "~/src/columns.orbmux", name = "columns", dev = true },
})
```

Only a local `dir` accepts this boolean. Omit it or use `dev = false` for manual reloads. Run `:Plug reload` to apply configuration changes. A `:Plug dev` command overrides the setting for this client until exit, including across full reloads. Other clients keep their own choices. A fresh client uses the configuration again.

**Check the directory before enabling a watch.** Uncommitted Lua edits can run on save. Saving never fetches code, approves a directory or starts agents. Disabling the plugin, revoking approval or retargeting the directory stops the watch. If the directory becomes unavailable, inspect `:Plug health`, restore the intended path and review any changed source with `:Plug install`. Retry manually with `:Plug reload columns` and run `:Plug dev columns` to resume watching.

## Trace a key to its Lua registration

Open [the Trace example](../examples/diagnostics.orbmux/plugin/diagnostics.lua) in the playground to explore it without changing your profile.

```sh
orbmux plug playground examples/diagnostics.orbmux --command Trace
```

Run **`:Inspect`**. The first row shows `j`, its action **Next stage** and the line in `plugin/diagnostics.lua` that calls `orb.keymap.set`. Use `j/k` to browse the registrations and Esc or `q` to return. The playground keeps external editors disabled.

To try the editor jump, copy the example directory to `~/src/diagnostics.orbmux` and add this entry to your existing `require("plug").setup` list.

```lua
{ dir = "~/src/diagnostics.orbmux", name = "diagnostics" },
```

1. Run `:Plug reload`, review the local directory and approve it if you trust it. Open `:Trace` and run `:Inspect`. Press Enter on `j` to open the registration in your editor. The helper function `move` is defined earlier in the file.
2. Change **Next stage** to **Next column**, save and exit the editor. Press Esc, run `:Plug reload diagnostics` and reopen `:Inspect`. Check the new description.
3. Try a broken edit in your local copy. Add `local =` at the top and run `:Plug reload diagnostics`. The previous board still works. Check `:Messages source=reload` and `:Plug health`. Remove the bad line and reload.

The inspector takes a snapshot of the focused tab and window. It shows the owner, buffer, dimensions, effective mappings, event handlers, commands and granted capabilities. A remapped dashboard key shows the handler it runs. When a factory returns a renderer without a registration line, `(definition)` marks the first line of the function. Inspection leaves deferred plugins unloaded and omits protected labels.

Enter rechecks the registration, approval, file contents and line. If the file changed or a registration was replaced, reload and reopen `:Inspect`. Use a personal script or approved local checkout for editing. Bundled and managed sources remain read-only. Source jumps use the configured editor, with `+line` for Vim and Emacs, `--goto` for VS Code and `file:line` for Sublime Text. Ctrl+G continues to edit your prompt separately.

## Filter logs and failures

In `:Trace`, press `j` twice, then `x`. Open **`:Messages`**. The newest entry should read **Sample error**. Use `j/k` to scroll and Esc to return to the board. Reopen the command for a fresh snapshot.

| Command | What it shows |
| --- | --- |
| `:Messages plugin=diagnostics` | Entries for the local checkout named `diagnostics` |
| `:Messages level=warn source=diagnostics.lua` | **No more rows** from the second `j` |
| `:Messages source=reload` | Successful and failed reloads |

Combine the filters in any order. Plugin and level match exactly. Source matches a case-sensitive fragment. Quote values with spaces. Personal scripts use their full filename, including `.lua`. Use Tab to complete command names, filters, levels and loaded plugin names.

Lua authors can call `orb.log.debug`, `orb.log.info`, `orb.log.warn` and `orb.log.error` with one public string. Logging an error leaves the callback running. The client keeps up to 128 entries in memory, at most 32 per owner. It strips control characters and retains the first 512 characters of each message. History survives reloads and ends with the client.

Keep credentials and callback inputs out of log text. Private draft and transcript callbacks have no log output. Once an instance has received an excerpt, nonempty search query or editable line, Orbmux suppresses its subsequent log text. Failure entries use host-generated metadata. For more detail, see [Debug a callback](#debug-a-callback).

## Try Lua in the client

Run **`:lua =orb.api_version`** in a dashboard, reader or terminal playground. The result is `1`. Try **`:lua print('hello')`** to run a chunk. Printed lines appear before returned values or an error. A successful chunk with no output shows `OK`. Press Esc or `q` to return. From an open composer, use Ctrl+O to open the command line.

**`:Lua`** opens a Vim scratch buffer. In a fresh buffer, press `i` and paste the [context example](../examples/console/context.lua). You can also read it offline with `:help console` and `e`.

```lua
local windows = orb.context.windows()
local threads = orb.context.threads()
print("API", orb.api_version)
print("Windows", #windows)
print("Threads", #threads)
```

Press Esc, then `gg0vG$` to select the example and Enter to run it. The output shows the API major and the number of visible windows and public threads. A new profile with one window and one thread shows `API 1`, `Windows 1` and `Threads 1`.

| Key or command | Effect |
| --- | --- |
| Enter in Normal mode | Run the current logical line. A leading `=` evaluates an expression. |
| `v`, motion, Enter | Run exactly the selected text as one chunk, including any selected line breaks. |
| Enter in Insert mode | Insert a newline. Paste only inserts text. |
| Ctrl+P / Ctrl+N | Browse older or newer source previews and results without editing or running them. |
| Page Up / Page Down | Scroll output. In the result view, `j/k` also scroll. |
| `q` in Normal mode | Return to the previous view with its draft intact. Reopen `:Lua` to resume editing. |
| `:Lua reset` | Clear scratch globals and result history, including any pending result. Keep the editable text. |

By default both spellings share one isolated Lua state in this client. They take priority over plugin commands with the same spelling. Check `:Plug health` for conflicts. Use Tab to complete `:lu`, `:Lu` or `:Lua re`. While the console has focus, its command line accepts `:lua`, `:Lua`, [`:Lua NAME`](#debug-a-live-plugin), `:Lua reset` and `:q`.

The console exposes `orb.api_version` and two queries. Each call returns a copy of the snapshot taken at the start of the run. The playground supplies synthetic data.

- `orb.context.windows()` lists visible windows in the active tab. Each has `id`, optional `name`, `focused`, `width` and `height` in terminal cells. Zoom hides the other windows.
- `orb.context.threads()` returns up to 256 public summaries already available in the focused window. Fields are `execution_host`, `thread_id`, `thread_name`, `status` and `online`. A window with no cached list returns an empty table.

The interpreter has no plugin handles, draft or transcript access, storage, navigation, process access or agent actions. It uses [restricted Lua](#client-api-v1) without `require`, `math.random` or `math.randomseed`. Table insertion, removal and sorting accept lengths up to 65,536. Explicit `unpack` indices must be between −65,536 and 65,536.

The command line accepts one line of up to 1,024 characters. Use the 16 KiB scratch buffer for longer code. Each run has a 100 ms budget and up to 4 KiB or 64 lines of output. Exhausting the 16 MiB Lua heap resets globals. The last 32 runs stay in memory until reset or exit. Source, results and errors stay out of `:Messages`.

## Debug a live plugin

**`:Lua NAME` lets you change a running plugin.** Check the plugin name and instance number in the **Lua live** heading before pressing Enter. Closing the console keeps live edits in memory. The source files stay unchanged.

Try the [Counter example](../examples/debug.orbmux/plugin/debug.lua) from the repository root.

```sh
orbmux plug playground examples/debug.orbmux --command Counter
```

1. Start at **Counter 0**. Run `:Lua debug` and look for **Lua live · debug.orbmux** followed by the instance number.
2. Press `i`, type `state.count = 40`, press Esc and then Enter. Run `:lua =bump(2)` for `42` and `:lua =render()` for `Counter 42`.
3. Press `q` to see the board redraw. Press `j` to reach **Counter 43**.
4. Run `:Plug reload debug`. The counter returns to zero. Run `:Lua debug` again to attach to the new instance. Ctrl+C exits the playground.

### Choose what to expose

Call `orb.dev.expose` once during loading or setup. Keep references to the same tables and functions your callbacks use. For example, the counter registers these public names.

```lua
orb.dev.expose({ state = state, bump = bump, render = render })
```

Expose only values you are willing to let the operator read and change. A function can change its own captured state, even if it later fails. Attached chunks can call exported functions and change fields of exported tables. They cannot inspect arbitrary closure locals, load modules, reach another plugin or use host actions such as navigation, draft submission, permissions or logging. These restrictions also apply to helpers called by an exported function.

Use 1–32 Lua identifiers up to 64 bytes long. Choose names outside the reserved Lua and console globals. Values must be Lua functions or plain tables. The combined tables follow the [plain data limits](#connect-plugin-views) of 16 KiB, 256 values and eight levels. Pass at most 16 plain arguments and return at most 16 plain results. Arguments and results cross as copies. Use `local` for temporary variables within a chunk. Assign a field such as `state.count` to change the plugin. Each chunk has the same time and output limits as the scratch console.

### Attach in a regular client

Approve a local checkout, load the plugin, then run [`:Plug dev NAME`](#watch-a-local-plugin) or set `dev = true` in its declaration. Use the name shown by `:Plug`. You may omit the `.orbmux` suffix when exactly one name matches. If both `left` and `left.orbmux` exist, use `:Lua left.orbmux` for the latter and give the former a unique name. The name `reset` is reserved for `:Lua reset`. In the playground only the selected entry plugin is eligible.

While attached, Enter and `:lua` use the live target. Plain `:Lua` switches back to the isolated editor. Each client remembers up to eight live editors, each with its own last 32 runs. **`:Lua reset` clears the attached history and keeps live edits.** To restore code, press `q` and run `:Plug reload NAME`. After live evaluation, Orbmux disables [local storage](#save-local-preferences) for that instance, suppresses further log text and skips its reload snapshot so console values do not carry over.

Reloading the instance, stopping development, losing approval, changing preview access or receiving protected input ends the attachment. Orbmux drops its editor, history and pending results. A plugin that has retained an excerpt, search query or editable line needs a fresh instance before attachment. If `:Plug dev NAME off` retires the debugged plugin, use `:Plug reload` to load it again. Reattaching always requires an explicit `:Lua NAME`.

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
| `dev = true` | [Watch an approved local directory](#watch-a-local-plugin) for Lua changes. Off by default. |
| `inherit = false` | Start this plugin afresh [across configuration roots](#how-plug-combines-settings). Defaults to `true`. |
| `resolve = true` | [Choose a source](#resolve-plugin-source-and-version-conflicts) in a personal top-level declaration. For a version dispute also choose a branch, tag or commit. |
| `api = 1` | Require this client API major before activation. Omit the field for plugins without a declared requirement. |
| `enabled = false` | Unload this plugin and block dependents. Retain its installation and lock entry. |
| `dependencies` | List strings or nested specs, for example `{ "alice/library" }`. Declare every dependency in user config. Shared dependencies load once. |
| `cmd`, `event` | Use a single name or a list of names. A promised command must be registered when the plugin loads. |
| `keys` | List prefix chords, command targets and optional descriptions as above. |
| `opts`, `main` | Pass a data table to the module’s `setup` function. Use `main` to override the module name. |

You can [keep each declaration in its own file](#install-from-one-copied-lua-file). Plug discovers `lua/plugins/` automatically when the profile has no root `init.lua` or explicit setup call. With a root file, use `require("plug").setup("plugins")` or include `{ import = "plugins" }` in an inline list.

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

### How Plug combines settings

Your `init.lua` and all its imports share one root. Each [distribution](#install-a-git-configuration) has its own root. Within one root, Plug accepts identical declarations and bare references to a configured plugin. Conflicting declarations still report both files, even with `inherit = false`.

Across roots, Plug matches the plugin name (including any alias) and normalized source. It applies distributions in the order selected, then your personal Lua, even when your import comes first. Import order cannot settle a source or version conflict.

| What the later declaration supplies | How Plug applies it |
| --- | --- |
| Omitted setting | The earlier value. Plug fills in defaults after merging. |
| Scalar setting | The supplied value, including `false`. |
| Nested `opts` | Merge string keys recursively. A list or a change of type replaces the whole value at that key. An empty table clears that part of the options. |
| `cmd`, `event`, `keys` | Replace each supplied list in full. Use `keys = {}` to clear inherited mappings while keeping commands and events. |
| `dependencies` | Combine dependencies in first-seen order. A bare reference keeps the library's settings and prefers the alias in its own root. Shared libraries load once. |
| `inherit = false` | Use only this declaration's settings, triggers and dependencies for this plugin. Other plugins can still require the previous libraries and their specific revisions. |
| `enabled = false` | Keep the lock entry. Skip installation and activation, explain blocked dependents and leave unrelated plugins available. |

For example, Alice sets Kanban's columns and enables previews. Bob adds sorting. With `opts = { show_preview = false }` in your personal declaration, you keep Alice's columns and Bob's sorting with previews off.

### Resolve plugin source and version conflicts

Run `:Plug health` or `orbmux plug health` to compare the files, sources and requested versions behind a conflict. In a single profile, consolidate duplicate settings for one plugin. To keep two different repositories, give each a distinct `name` and update any dependencies that refer to them.

Across roots, Plug stops when one name points to different repositories, explicit revisions disagree or separately selected distributions recommend different commits. An omitted revision adds no competing request. Only your personal Lua can choose between distributions.

For example, to choose the fictional team repository and its `v2` tag, put the following top-level declaration in [your imported plugin directory](#install-from-one-copied-lua-file).

```lua
return {
  { "team/kanban.orbmux", name = "kanban", resolve = true, tag = "v2", api = 1 },
}
```

For a version conflict, specify exactly one of `branch`, `tag` or `commit`. If a plugin still requires the other source or a different fixed revision, give that dependency a distinct alias, edit the requirement or disable the consumer with `enabled = false`. Plug excludes settings and dependencies from the rejected source. Run `:Plug install` and review any replacement. Approvals and private grants stay with their original identities.

**API compatibility.** The optional `api` field takes a positive integer matching `orb.api_version`, currently `1`. If the required and available majors differ, choose a compatible plugin release or client. Older declarations without this field still go through normal validation.

A conflict leaves the lock intact. A failed reload keeps authorized plugins that are already running. Affected on-demand commands stay unavailable until you fix the conflict and reload. After a restart, Plug reads your current files. Run `orbmux --clean` to skip user Lua, fix the files, then start a normal client.

## Completion in Neovim

Save [orb.lua](lua/orb.lua) for plugin callbacks and [plug.lua](lua/plug.lua) for configuration in a new directory outside the project. These shell commands print the definitions embedded in your installed Orbmux binary. Repeat them after upgrading.

```sh
orbmux plug types orb > orb.lua
orbmux plug types plug > plug.lua
```

Add these settings to `.luarc.json` in your plugin project, replacing the example path with the absolute path to that directory.

```json
{
  "runtime.version": "Lua 5.1",
  "workspace.library": ["/path/to/orbmux-types"]
}
```

Open the project in Neovim with LuaLS attached. For a clean Neovim session with `lua-language-server` on your PATH, start Neovim from the project root, open a Lua file and run the following command **in Neovim**.

```vim
:lua vim.lsp.start({ name = "lua_ls", cmd = { "lua-language-server" }, root_dir = vim.fn.getcwd() })
```

In insert mode, type `orb.` and press Ctrl-X Ctrl-O. Try `orb.ui.` for `dashboard`, `statusline` and the panel functions. If LuaLS cannot infer a picker row, declare a local with `---@type OrbPickerRow` as in the [picker example](#interactive-thread-pickers). LuaLS may also suggest standard library functions absent from the sandbox. Reload **and run** the command in Orbmux to check it.

In [board.lua](../examples/board.orbmux/plugin/board.lua), keep the `---@param canvas OrbCanvas` and `---@param counts OrbStatusCounts` lines above the local render function. Try completion after `counts.` for all eight statuses, `canvas.` for dimensions and `canvas:` for drawing methods. In [scratch.lua](../examples/scratch.orbmux/plugin/scratch.lua), `cursor.` offers `line`, `row` and `column` inside the task toggle.

In [kanban.lua](../examples/kanban.orbmux/plugin/kanban.lua), try `canvas:` in `draw` for `thread`, `region` and `text`. Inside the movement callback, `view.` offers `regions`, `selected`, `threads` and `query`. Keep the `OrbLiveCanvas` and `OrbRegionContext` annotations when copying these functions.

In [links.lua](../examples/connections/plugin/links.lua), the `OrbThreadSelected` annotation gives you `event.tab`, `event.window` and `event.thread`. Type `event.thread.` for the verified summary fields.

In [attach.lua](../examples/attachment/plugin/attach.lua), type `event.` to complete `reason`, `can_resume` and `waiting`. The `OrbAttachChoice` return type lists the available decisions.

In [format.lua](../examples/draft-format.orbmux/plugin/format.lua), type `draft:` after `local draft = assert(orb.draft.current())` to see the methods on `OrbDraft`. The `OrbDraftEdit` annotation describes one replacement in a batch.

## Client API v1

Register dashboards, commands, prefix bindings and event callbacks while the plugin loads or during setup. Declare buffers and their local keys inside a dashboard factory, command or prefix callback.

| API | Use |
| --- | --- |
| [`orb.lifecycle(hooks)`](#keep-collapsed-columns-across-reload) | Register load, save, restore and unload hooks. |
| [`orb.storage.get`, `set`, `delete` and `watch`](#save-local-preferences) | Read and update revisioned preferences across clients in one local profile. |
| [`orb.storage.workspace` and `orb.storage.daemon`](#open-a-shared-storage-view) | Read and edit an explicitly authorized namespace from a pinned view. |
| [`orb.view.id()`](#keep-collapsed-columns-across-reload) | Identify the current view inside a named view or dashboard factory. |
| `orb.api_version` | Check the integer API major, currently `1`. |
| `orb.command(name, callback, { desc = "…" })` | Register a command. Start with an ASCII letter, then use letters, digits or underscores. `Commands`, `Drafts`, `DraftDiscard`, `help`, `NextWaiting`, `Plug`, `Tab`, `ThreadNew` and `Window` are reserved. An optional description makes the command easier to find in `:Commands`. |
| `orb.keymap.set(lhs, rhs, { desc = "…" })` | Map a chord such as `<prefix>W` to `<cmd>Waiting<cr>` or a function. |
| [`orb.buf.get_or_create(name, options)`](#edit-a-scratchpad) | Get a handle for a named document in this plugin and client. |
| [`orb.draft.current()`](#grant-a-plugin-access-to-a-draft) | Get a temporary handle to a private draft from a granted foreground command or prefix callback. |
| [`orb.keymap.set(key, callback, { buffer = notes, desc = "…" })`](#edit-a-scratchpad) | Map one Normal mode character in the view you are about to open. |
| [`orb.view.open(notes, options)`](#edit-a-scratchpad) | Open the document [where the user prefers](#choose-where-a-plugin-opens). Choose [`render`](#draw-around-a-buffer) to draw around the editor or [`regions`](#select-rows-and-cards) for selectable items. |
| [`orb.view.define(name, factory)`](#rebuild-an-open-view) | Register a factory that returns a fresh buffer handle and optional view settings. |
| [`orb.view.show(name)`](#rebuild-an-open-view) | Open a registered view from a command or prefix key. |
| `orb.on(event, callback)` | Listen for `DashboardEnter`, `ThreadEnter` or `ThreadStatusChanged`. The two thread events supply a summary. [`:Recent`](../examples/recent.orbmux/plugin/recent.lua) remembers the last thread address. A [routing script](#connect-plugin-views) can also listen for selection, focus, document changes and custom events. |
| [`orb.on("OrbAttached", callback)`](#choose-what-opens-on-attachment) | Return a view choice from the script selected by `plug.attach`. |
| [`orb.export(name, callback)`](#connect-plugin-views) | Offer an operation on this instance inside its dashboard factory. |
| [`orb.call(window, operation, value, callback)`](#connect-plugin-views) | Queue a call in the current tab. The optional callback receives the result. |
| [`orb.emit(event, data)`](#connect-plugin-views) | Publish an event under your own plugin name. |
| `orb.thread.next({ status = "ready_for_review" })` | From a command or key callback, open the next thread with this status in the invoking pane. |
| `orb.thread.compose()` | From a command or key callback, open the same empty composer as `:ThreadNew` in the invoking pane. |
| [`orb.team.preview({ developer = …, reviewer = … })`](#preview-a-team) | Show a proposed pair and their work in the current session. The preview is read only. |
| [`orb.ui.reader(name, render)`](#customize-the-conversation-reader) | Arrange host-rendered conversation regions and add plain rows. |
| [`orb.ui.composer(name, render)`](#customize-the-prompt-composer) | Place a private editor, plain rows and host controls. Optionally enable Vim editing. |
| [`orb.ui.dashboard(name, factory)`](#start-in-a-lua-dashboard) | Register a view the user can choose as their dashboard. Return a buffer handle and optional view settings from the factory. |
| [`orb.dashboard.snapshot(mode)`](#manage-sessions-from-a-lua-dashboard) | Read the pane’s active or archived sessions and threads, including empty sessions. |
| [`orb.dashboard.request(action, row, host)`](#dashboard-operations) | Ask Orbmux to open a form or navigate from a foreground callback. The operation determines the required rows. |
| [`orb.ui.statusline(formatter)`](#show-counts-while-reading) | Register a formatter that receives this pane’s status counts and width in terminal cells. Return a single line of plain text. |
| `orb.ui.threads({ title = "…", filter = function(thread) … end })` | From a command or mapping, open a live panel. Return true from the filter to include a thread. Background callbacks cannot take focus. |
| [`orb.ui.thread_picker({ title = "…", items = … })`](#interactive-thread-pickers) | Search visible threads and open the selected reader. |
| [`orb.ui.tab_picker({ title = "…", items = … })`](#search-open-tabs) | Search this client’s open tabs and switch to the selected layout. |
| [`orb.ui.picker({ title = "…", items = …, on_select = … })`](#pick-a-custom-action) | Return your own choices and handle the selected ID. |

A summary includes `execution_host`, `thread_id`, `session_host`, `session_id`, `thread_name`, `session_name`, `provider`, `status`, the pending request kind in `pending_request`, and `online`. Identify a thread by both execution host and thread ID. Drafts, question text and credentials stay private. Thread pickers, custom pickers and live views can also receive [optional conversation excerpts](#allow-conversation-excerpts).

**An on-screen title can differ from the title Lua receives.** The composer can use the first line of an unsent prompt as a title. The bundled dashboard asks Orbmux to [draw that title](#read-a-dashboard-snapshot) without sharing the text with Lua. In Lua, `thread_name` for that thread looks like `Thread 227d24b0` using up to eight characters of its ID. Sending the prompt keeps that label. Older records and hosts without title information use the same fallback. Two labels can match.

Use `park --name` to give a new thread a public name, or rename an existing thread to a different title. Plugins can then search that name. Keep private text out of explicit names. When upgrading, restart the client to protect future callbacks. A plugin may remember titles it has already received.

A panel sees the active threads visible in its invoking pane. Status events cover the threads visible across all panes in the [active tab](#switch-client-tabs). The first snapshot establishes a baseline. Each observed status change produces one event even when two panes show the thread. Transitions while disconnected can be missed. Plugins share state across panes and can remember previously seen information after a workspace switch.

Approve only code you trust. Each plugin has a restricted Lua state with a 16 MiB memory limit and a 100 ms execution budget. Source-only loading excludes bytecode and native modules. File, process, network and debug APIs are unavailable. The limited standard library also omits protected calls, coroutines and Lua pattern matching. These limits provide no OS-level isolation. Use ordinary files in Git repositories and avoid symlinks, submodules and build steps.

### Customize the bundled dashboard

Orbmux starts with a [Lua dashboard](../src/plugins/bundled/dashboard.lua) embedded in the binary. It works offline on a fresh profile. Run `:help bundled-dashboard` and press **e** to inspect the exact version you have installed. Press Backspace to return to the instructions.

1. Find your config directory with `:Plug health`. The default is `~/.config/orbmux`. In a shell, create the directory if needed and run these commands from it. Choose an unused filename so you keep any existing edits.

   ```sh
   mkdir -p plugin
   orbmux plug source dashboard > plugin/mine.lua
   ```

2. In `plugin/mine.lua`, change `No threads` to `Press n to start a thread`. Keep the registered view name `dashboard`. In `init.lua`, use this as your only dashboard or layout declaration.

   ```lua
   require("plug").dashboard({ plugin = "mine.lua", view = "dashboard" })
   ```

3. Run `:Plug reload` in a normal client and open an empty session to see your label. Only your dashboard opens. Your reader, composer and tmux bindings stay in place.

To return to the bundled version, remove the declaration and reload. Personal scripts in `plugin/` still run at startup, so move `mine.lua` out of that directory if you want to stop loading it entirely. Your copy stays independent of future Orbmux upgrades.

To disable the dashboard, use `require("plug").dashboard(false)` in place of a dashboard or layout declaration. The recovery screen keeps help and `:Plug reload` available. For navigation without running any Lua, start `orbmux --clean`.

#### Configure dashboard panels

To move **new thread** from `n` to `v`, change `n = "new"` to `v = "new"` in your copy. Reload and press `?` to see the mapping. The `@new` hint follows the new key in standalone mode and the configured tmux chord when attached. Set `activity = false` for a shorter row that still shows pending questions and approvals.

The [shipped source](../src/plugins/bundled/dashboard.lua) returns a read-only buffer and `{ panels = function(mode, archived) ... end }` from `orb.ui.dashboard`. Orbmux evaluates the function for both values of `archived` on each page before accepting the dashboard. The four modes are `active` (group by session), `hosts` (group by execution host), `sessions` (session chooser) and `members` (one session). New clients start on the `sessions` page by default. A bad page rejects the whole reload.

| Page field | Meaning |
| --- | --- |
| `empty` | Required label for an empty page |
| `title`, `empty_session` | Optional heading and label under an empty session or host |
| `activity`, `model` | Show activity or model details on thread rows. Both default to false. |
| `keys` | Map up to 32 individual characters, `Tab` or `Esc` to the actions below |
| `hints` | Ordered list of up to 24 literal labels or shortcuts that Orbmux fills in |

Use `next`, `previous`, `new` and `archives` on any page. Use `panels` to switch grouping and `sessions` to open the chooser from `active` or `hosts`. Use `back` in the chooser or a single session, and `pairs` on a thread page. Digits, arrows, Enter, `a`, `r`, `d`, `q`, `:` and `?` stay under host control.

The shortcut names are `@open`, `@archive`, `@delete`, `@new`, `@switch`, `@tab` and `@pairs`. Orbmux hides unavailable shortcuts. Keep each label to 256 bytes of plain text. The host draws the rows and keeps private titles, activity and question text out of the callback. [Dashboard commands](#dashboard-operations) can still request actions while this view is in front.

Use panels on an empty, read-only dashboard buffer. For a custom drawing or movement callback, use [regions](#open-a-thread-from-a-region) in a separate view.

### Start in a Lua dashboard

Try the [Threads dashboard](../examples/dashboard.orbmux/plugin/dashboard.lua) from the checkout. The demo builds Orbmux, starts a private orb with scripted agents and puts the plugin and `init.lua` in a temporary profile.

```sh
python3 examples/dashboard_demo.py --dashboard
```

The Lua dashboard opens immediately. Type `/linux` and press Enter to filter. Press Enter again to inspect the pending approval. Backspace returns to the filtered list. Press `q` there to quit and remove the temporary profile.

**Use the dashboard in your own setup**

1. Copy [dashboard.lua](../examples/dashboard.orbmux/plugin/dashboard.lua) to `plugin/dashboard.lua` under your Orbmux config directory, usually `~/.config/orbmux`. Review personal scripts before copying them.
2. Add the following line once in `init.lua` in that directory. For an installed plugin, use its Plug name or alias in place of the personal script's filename. The usual installation and approval checks apply.

   ```lua
   require("plug").dashboard({ plugin = "dashboard.lua", view = "home" })
   ```

3. Start a fresh client with `orbmux` or your tmux prefix and `a`. The **Threads** dashboard is the first view. Use `j` and `k` to move. Press `/` to filter by title, address or displayed status, then Enter to apply. The example displays up to 100 matches.
4. Press Enter on an online thread to read it. In reader navigation mode, press Backspace to return to the filtered list with the same thread selected if it is still visible. Switching back to tmux returns to the pane you left.

**Writing your own dashboard.** Register a view name during plugin loading or setup. Each name is unique within one plugin. Use up to 128 bytes of ASCII letters, digits, underscores and hyphens, with dots between components. Check `if orb.ui.dashboard then` when supporting older v1 clients.

Orbmux calls the selected factory with no arguments. Create a buffer, attach any local keys and return the handle. The optional second return value accepts [dashboard panels](#configure-dashboard-panels) or the settings for [`orb.view.open`](#edit-a-scratchpad), including [live thread regions](#open-a-thread-from-a-region). The factory cannot open a view or navigate. Orbmux places the dashboard directly in the window, independently of `plug.place`.

```lua
-- Minimal plugin/dashboard.lua for the same init.lua
orb.ui.dashboard("home", function()
  return orb.buf.get_or_create("home", { editable = false, text = "Press : for commands" })
end)
```

Check a dashboard offline with [`orbmux plug test`](#test-a-local-plugin-without-a-daemon) and `--dashboard home`. The runner calls the named factory directly and reports the initial buffer and layout. Run `:help dashboard` and press **e** to inspect the live example.

An explicit `--thread` opens that reader directly. If a dashboard fails on startup, correct the configuration and run `:Plug reload` or start with `orbmux --clean` to skip all Lua. On a failed factory reload, Orbmux keeps the previous dashboard when its sources remain available and approved. Remove the `dashboard` declaration to use the [bundled dashboard](#customize-the-bundled-dashboard) on the next launch.

### Customize the conversation reader

The [bundled reader](../src/plugins/bundled/reader.lua) arranges the thread header, live transcript and status. Press `e` in `:help bundled-reader` to see the installed version. A reader choice applies to threads opened from any dashboard, pinned windows and direct `--thread host/id` launches.

**Try a copy.** In your Orbmux config directory, choose unused filenames and run the following.

```sh
mkdir -p plugin
orbmux plug source reader > plugin/book.lua
printf '{}\n' > sample.json
orbmux plug test plugin/book.lua --fixture sample.json --reader reader
```

Expect `{"kind":"reader"}`. The check uses an empty 80 × 24 view of `fixture/thread`. It skips event replay and all grants, and omits the returned rows and callback errors from the report. An empty view also runs when Plug checks your selected reader before installing a reload.

Add this line to `init.lua` and run `:Plug reload`.

```lua
require("plug").reader({ plugin = "book.lua", view = "reader" })
```

**Draw without reading text.** Replace the contents of `plugin/book.lua` with this example. Reload, open a thread and scroll up. The top row changes from `Live` to `History`. Each window remembers its own position. Backspace in navigation mode returns to the original view, filter and selection.

```lua
orb.ui.reader("reader", function(view)
  local mode = view.following and "Live" or "History"
  local title = mode .. " · " .. view.address
  return { { text = title }, "transcript", "status" }
end)
```

Return an array of up to 12 rows. Include `"transcript"` once. It expands to fill the available space. Add `"header"`, `"divider"` and `"status"` at most once each, in any order above or below the transcript. Each `{ text = "…" }` adds one plain row. Orbmux trims decorations in short panes and controls the composer, scrolling, tool expansion, questions, approvals and result acceptance. Press Tab to cycle between simultaneous questions. If a target changes before confirmation, review the new item before acting.

| Callback field | Meaning |
| --- | --- |
| `view.address`, `view.revision` | Full thread address and opaque snapshot revision. Redraws follow updates to the stream. |
| `view.width`, `view.height` | Available columns and rows |
| `view.following`, `view.anchor`, `view.line` | Follow mode, optional scrolled entry ID and zero-based line within it |
| `view.pending`, `view.review` | `"question"`, `"approval"` or nil, and whether a result awaits review |
| `view.target` | ID of the selected request or result entry, when present. Tab can change the selection without a new revision. |
| `view.entries` | Ordered `{ id, kind }` handles. An ID stays stable within the thread as its text grows. Drafts and queued messages are omitted. |
| `view.text(id)` | An optional string available only during this callback with a separate reader grant |

Kinds are `user`, `assistant`, `result`, `tool`, `question`, `approval`, `answer`, `peer`, `notice`, `failed` and `interrupted`. Treat IDs as opaque and handle empty arrays.

**Try a transcript grant.** To count readable entries without printing their contents, add the following just before the example's `return` and reload.

```lua
local count = 0
for _, entry in ipairs(view.entries) do
  if view.text(entry.id) then count = count + 1 end
end
title = title .. " · readable " .. count
```

Start with a thread containing a completed exchange. The count starts at zero even if you granted [picker excerpts](#allow-conversation-excerpts) or [draft access](#grant-a-plugin-access-to-a-draft). Focus the reader and run `:Plug reader book.lua`. Check the thread, session, workspace, source and dependencies. Press `y` to allow or Esc to cancel. A trusted reader can now see full verified prompts that started a turn, completed ordinary agent messages and submitted results. Streaming partials, tool output, approval details, questions, answers and private drafts remain host-only. Each granted redraw uses a fresh Lua state isolated from commands and events.

Run `:Plug unreader` to revoke access and return the count to zero. Changing focus, thread or workspace, disconnecting or reloading ends access. To reproduce the two modes against synthetic history from the checkout, run `cargo test --locked --test bundled_reader`. The tests use temporary profiles, local workers and tmux.

**Recover.** Remove the `plug.reader` declaration to restore the bundled reader. Move the copy outside `plugin/` to stop loading it. Use `require("plug").reader(false)` to disable the reader while keeping the dashboard. If a replacement fails, correct the source and run `:Plug reload`. A usable previous generation stays active on a failed reload. Start `orbmux --clean` for the native recovery interface.

### Customize the prompt composer

The [bundled composer](../src/plugins/bundled/composer.lua) places the private editor above the standard controls. Press `e` in `:help bundled-composer` to read the installed source. You can replace it independently of the dashboard and reader. Choosing replacements for all three leaves all three bundled providers unloaded.

**Try a copy.** In your Orbmux config directory, choose unused filenames and run these commands.

```sh
mkdir -p plugin
orbmux plug source composer > plugin/write.lua
printf '{}\n' > sample.json
orbmux plug test plugin/write.lua --fixture sample.json --composer composer
```

Expect `{"kind":"composer"}`. The offline check runs all four contexts with the fixture dimensions, defaulting to 80 × 24. It skips events, previews and grants. The report omits the rows and any private error text.

Add this line to `init.lua`, run `:Plug reload` and open a prompt.

```lua
require("plug").composer({ plugin = "write.lua", view = "composer" })
```

**Try Vim editing.** Replace the contents of `plugin/write.lua` with this example. In the composer, press Ctrl+O, type `Plug reload` and press Enter. The same draft opens in Normal mode.

```lua
orb.ui.composer("composer", function(view)
  local heading = view.kind == "answer" and "Answer" or "Prompt"
  local hints = view.width < 60 and { control = "external" } or "controls"
  return { vim = true, rows = { { text = heading }, "editor", hints } }
end)
```

Press `i` to insert text. Enter adds a line in Insert mode. Esc returns to Normal mode. Try `0cw` to change the first word on the line, then Esc and `u` to undo. In idle Normal mode, Enter sends and Esc closes the view while keeping the draft. Omit `vim` or set it to `false` for standard typing.

**Layout contract.** The callback receives only `width`, `height` and `kind`. A new thread starts as `new`, an existing thread's first prompt is `prompt`, a follow-up is `reply` and an answer to a particular question is `answer`. Return a table with up to 12 entries in `rows`. Order them above or below the editor.

| Row | What Orbmux displays |
| --- | --- |
| `"editor"` | The private draft with its selection and caret. Required exactly once. |
| `"controls"` | Standard hints for this draft. Optional, at most once. |
| `{ text = "Notes" }` | A single plain text row. |
| `{ control = "external" }` | One host hint. Choose `send`, `draft`, `provider`, `external`, `commands` or `close`. |

Orbmux keeps the destination and caret visible before decorative rows. Hiding a hint leaves its key available. Ctrl+G still opens your external editor and returns the result for review. F3 stays unbound. F2 chooses a provider where available. F5 parks a new or first prompt on the daemon and keeps a reply or answer local. Bracketed paste inserts literal text.

**Draft privacy.** The layout receives no text, keys, selection or registers. To try the [formatter](#grant-a-plugin-access-to-a-draft), install `format.lua` separately. Use Ctrl+O to run `Plug draft format.lua read edit` and review the grant. Run `FormatDraft` from Ctrl+O. This lets the formatter edit the current draft. The presenter still receives only layout information.

**Recovery.** Remove the `plug.composer` declaration to use the bundled composer again. Move the copy outside `plugin/` to stop loading it. Set `require("plug").composer(false)` to disable the composer. If the selected presenter fails, hidden text cannot be edited or submitted. Press Esc to keep the draft, fix the plugin and run `:Plug reload`. A failed reload keeps a usable previous selection. Start `orbmux --clean` for the native recovery interface.

### Manage sessions from a Lua dashboard

The [Sessions example](../examples/dashboard-actions.orbmux/plugin/actions.lua) uses a read-only buffer with selectable rows. It can start with an empty workspace. Try a key without connecting to an orb first.

```sh
orbmux plug test examples/dashboard-actions.orbmux \
  --fixture examples/dashboard-actions.orbmux/compose.json --dashboard sessions
```

The [fixture](../examples/dashboard-actions.orbmux/compose.json) presses `n` on the empty session `devbox/empty`. Look for `"action": "thread_create"` with the session and the execution host `buildbox` in `target`. This opens no editor and launches no agent.

For a live dashboard, copy [actions.lua](../examples/dashboard-actions.orbmux/plugin/actions.lua) into `~/.config/orbmux/plugin/`. Use this dashboard choice in `init.lua` and start a fresh client.

```lua
require("plug").dashboard({ plugin = "actions.lua", view = "sessions" })
```

1. Run `:NewWorkspace`, type a name and press Enter. Press `s` to create a session in that workspace. The session appears even before it has any threads.
2. Highlight a session with `j/k`. Press `o` to make it current. Press `h` to cycle through online hosts and `n` to open a composer for the highlighted session. Esc keeps your draft.
3. Highlight a thread and press `o` to read it. Backspace in reader navigation mode returns to the dashboard. Press `p` on a thread to review pairing choices.
4. Press `w` to switch workspaces or `m` on an unassigned session to add it to a workspace. Press `e` to rename a session or thread. Use `:RenameWorkspace` in a named workspace.
5. Press `a` to review archiving a row, `A` to toggle the archive and `r` to review restoring an archived row. Press `d` on a session to inspect deletion. **Cancel is selected initially.** Esc leaves the review.

This example shows up to 100 rows. After a selection disappears, press `j` or `k` to select the first remaining row.

#### Read a dashboard snapshot

Call `orb.dashboard.snapshot()` or `orb.dashboard.snapshot("active")` from the dashboard’s region renderer, a local mapping, a command or a prefix callback. Use `"archived"` for archived sessions and individually archived threads. A thread hidden only by its session’s archive flag returns to the active list when you restore the session.

| Field | Contents |
| --- | --- |
| `workspace`, `selected_session` | The pane’s workspace (`nil` for All sessions and `""` for Unassigned) and its selected session address when visible |
| `workspaces` | Rows with `name`. A scoped pane sees only its current workspace. Use the host chooser to switch. |
| `hosts` | Execution choices with `host` and `online` |
| `sessions` | `session_host`, `session_id`, `session_name`, `workspace_name`, `online`, `archived` and `deletion_pending`. Online status refers to the owner. |
| `threads` | [Public thread summaries](#client-api-v1) with `workspace_name`. Online status refers to the execution host. |

Use the full pair `session_host/session_id` for a session and `execution_host/thread_id` for a thread. Names can change and IDs can repeat across hosts. Keep those address strings for selection and look up a fresh row in each callback. Orbmux rejects copied rows, changed identities and rows retained from earlier callbacks.

**Private titles.** Lua sees the public title or a neutral label. In a dashboard region renderer, call `canvas:title(thread, row, column, width[, highlight])` with a thread from that callback’s snapshot. Orbmux draws the operator’s title in those cells without returning the text to Lua. The coordinates start at one and the width is in terminal cells. A fixture has no private title to display.

#### Dashboard operations

Call `orb.dashboard.request` once from a foreground command or key callback. Renderers, events, exports and background callbacks cannot request actions. A return value of `true` means the request was staged. The host checks that the original view, scope and target are still valid. The operator enters all names and confirmations directly in Orbmux.

```lua
orb.command("ChooseWorkspace", function()
  orb.dashboard.request("workspace.browse")
end)
```

Pass the operation name first, then the original rows listed below. Use active rows unless the operation explicitly accepts archived rows.

| Operation | Rows | What the operator does |
| --- | --- | --- |
| `workspace.browse` | None | Choose a workspace or All sessions with a digit or Enter. |
| `workspace.create` | None | Type a name and press Enter to create and switch. |
| `workspace.select` | Workspace | Review the destination and press `y` to switch. |
| `workspace.rename` | Named workspace | Edit the name and press Enter. |
| `session.create` | None | Name a local session and press Enter to create it empty. |
| `session.select` | Session | The initiating key makes this the current session. |
| `session.rename` | Session | Edit the name and press Enter. For a remote session, the owning orb must be reachable. |
| `session.membership` | Session | Select a named workspace and press `m` to add the unassigned session. |
| `session.archive`, `session.restore` | Active or archived session respectively | Check the target and press `y`. |
| `session.delete` | Active or archived session | Review affected agents, hosts and history. Enter initially cancels. Select the destructive option explicitly and press Enter to confirm. A retry requires a fresh review. |
| `thread.create` | Session, optional host | Compose a draft. Opening the form creates no thread and sends nothing. Use the ordinary send or park controls. |
| `thread.open` | Active or archived thread | Open in the [connected reader](#connect-plugin-views) when it can follow. Archived threads open in the current window. Backspace returns to the original selection. |
| `thread.rename` | Thread | Edit the name and press Enter. |
| `thread.pair` | Thread | Select another thread and press Enter to pair or `u` to unpair. |
| `thread.archive`, `thread.restore` | Active or archived thread respectively | Check the target and press `y`. |

### Replace all three roles

Start with a thread list, then add a second window that follows your selection. Enter opens the conversation there. The composer adapts its controls to the window width. Each plugin works independently. Your [personal script](../examples/interfaces/plugin/route.lua) decides what follows the selection and what happens when you return from tmux.

| Source | Public entry points | Offline source |
| --- | --- | --- |
| [Dashboard](../examples/dashboard.orbmux/plugin/dashboard.lua) | `orb.ui.dashboard` registers `home`. The filtered list binds rows to full addresses. | `:help dashboard` |
| [Reader](../examples/reading.orbmux/plugin/reading.lua) | `orb.ui.reader` registers `live`. An optional `preview` dashboard exports `show`. | `:help interface-reader` |
| [Composer](../examples/reply.orbmux/plugin/reply.lua) | `orb.ui.composer` registers `draft`. Below 60 columns the hint row shows only Ctrl+G. | `:help interface-composer` |
| [User policy](../examples/interfaces/plugin/route.lua) | `orb.on` handles `ThreadSelected` and `OrbAttached`. `orb.call` forwards a verified selection. | `:help interface-policy` |

Press `e` in each help topic to read the installed example.

**Test the three roles offline.** From the checkout, build once and use the [synthetic pane](../examples/interfaces/pane.json). No daemon, accounts or plugin approvals are needed for these commands.

```sh
cargo build --locked
sample=examples/interfaces/pane.json
for width in 50 120; do
  target/debug/orbmux plug test examples/dashboard.orbmux --fixture "$sample" --width "$width" --dashboard home
  target/debug/orbmux plug test examples/reading.orbmux --fixture "$sample" --width "$width" --reader live
  target/debug/orbmux plug test examples/reply.orbmux --fixture "$sample" --width "$width" --composer draft
done
```

Both hosts have a thread called `main`. The filter selects `devbox/main` at index 2. Expect `{"kind":"reader"}` and `{"kind":"composer"}` for the other two checks. They validate layout callbacks without returning conversation or draft text.

**Install only the dashboard.** Run this from the checkout in a terminal with Python 3 and Cargo. Keep the same shell for both stages. The demo uses a temporary orb and a scripted provider. The links let Plug review the actual local directories. Review those sources first. Later edits there can run on reload.

```sh
profile=$(mktemp -d)
cfg="$profile/config/orbmux"
mkdir -p "$cfg/plugin"
for name in dashboard reading reply; do
  ln -s "$PWD/examples/$name.orbmux" "$cfg/$name.orbmux"
done
cp examples/interfaces/dashboard.lua "$cfg/init.lua"
XDG_CONFIG_HOME="$profile/config" XDG_STATE_HOME="$profile/state" XDG_DATA_HOME="$profile/data" \
  python3 examples/dashboard_demo.py
```

At `local approval required`, run `:Plug install`, check the directory and press `y` to approve. The [first configuration](../examples/interfaces/dashboard.lua) uses `plug.setup` to name the local checkout `inbox`. Check `:Plug health` for `Dashboard · inbox` and both bundled thread roles. Press `q` to close health and `q` again to exit the demo.

**Add the reader and composer.** The [full configuration](../examples/interfaces/init.lua) selects each provider separately and names the two windows. The personal script goes under `plugin/` in this profile. It runs as your own code.

```sh
cp examples/interfaces/plugin/route.lua "$cfg/plugin/"
cp examples/interfaces/init.lua "$cfg/init.lua"
XDG_CONFIG_HOME="$profile/config" XDG_STATE_HOME="$profile/state" XDG_DATA_HOME="$profile/data" \
  python3 examples/dashboard_demo.py
```

1. Run `:Plug install` and review the two new sources. After approval, `:Plug health` shows `Reader · reading` and `Composer · reply`. All three bundled providers are unloaded.
2. Press `q` to close health. Move with `j/k` and watch the address in the lower window. Type `/Scratch` and press Enter to filter. The preview should show `devbox/oauth`. Press Enter again to open it.
3. Press `i` to see `Draft · prompt`. Type a test line, use Ctrl+G to edit externally and Esc to keep the draft unsent. Press `i` again to recover it. Use [`:DraftDiscard`](#recover-and-discard-private-drafts) for deliberate deletion.
4. In reader navigation mode, run `:Window pin`. Press your prefix then uppercase K to focus the list. Clear the filter with `/`, Ctrl+U and Enter. Open the other thread. The pinned window stays put. Press Backspace, focus the book with prefix J and run `:Window unpin`.

The host can draw the transcript while the reader shows `readable 0`. A separate [reader grant](#customize-the-conversation-reader) lets this example count readable entries. Run `:Plug unreader reading` to revoke it. The composer needs no draft grant.

**Repeat with tmux and two hosts.** Run `cargo test --locked --test interface_replacement` from the checkout. The [authoring report](decisions/interface-replacement.md) describes the two clean installs, waiting-thread return, failed reload, private draft recovery and stale request checks. The demo leaves the profile under `$profile`. Its settings apply only to the commands above.

### Customize a view

To start new threads with `b` on the bundled dashboard, add this [example](../examples/interface-style/init.lua) to `~/.config/orbmux/init.lua`. Run `:Plug reload`. The dashboard now shows `b new thread` and a live count of threads waiting for you.

```lua
require("plug").style({
  dashboard = {
    highlights = { Title = "fg=cyan,bold", StatusLine = "fg=black,bg=cyan" },
    statusline = { "Waiting ", { count = "waiting_for_you" }, "  ", { formatter = true } },
    keys = { b = "n", n = false },
  },
})
```

Open `:help bindings` on that dashboard. The entry `b new · plug.style from n` shows where the action came from. Press `e` to read the example offline. Each key refers to the plugin’s original mapping, so you can swap two keys in one reload. Here `n = false` removes the old shortcut. Omit it to keep both.

Call `plug.style` once. Use `dashboard` for a single dashboard. With a [window layout](#arrange-windows), use `windows` and the names from `plug.layout`. For example, this changes just the `threads` window in the [sample layout](../examples/layout/init.lua) and gives the reader and composer their own colors.

```lua
require("plug").style({
  windows = {
    threads = {
      highlights = { Title = "fg=colour45,bold", Visual = "reverse" },
      statusline = { "Parked ", { count = "parked" } },
      keys = { x = "j", j = false },
    },
  },
  reader = { highlights = { Title = "fg=brightblue" } },
  composer = { highlights = { Accent = "fg=green,bold" } },
})
```

- **Scope** — Address a window in a [named attachment layout](#choose-what-opens-on-attachment) as `["page/window"]`. Other instances of the same plugin keep their own settings.
- **Highlights** — All roles accept `Title`, `Accent` and `StatusLine`. Dashboard and window canvases also accept `Normal`, `Visual`, `Comment`, `Success`, `Warning` and `Error`. Combine `fg=` and `bg=` with terminal colors, `colour0` through `colour255` or `#RRGGBB`. Attributes include `bold`, `italics`, `underscore` and `reverse`. With `NO_COLOR`, Orbmux keeps the plain theme.
- **Status line** — Combine up to 16 segments of plain text, [per-pane counts](#show-counts-while-reading) and one optional `{ formatter = true }`. That segment uses the registered Lua formatter or contributes no text. Counts work on their own. Omit `statusline` to keep the default or set it to `false` to hide the line.
- **Keys** — Map single characters on dashboards and layout windows. Editable buffers apply mappings in Normal mode. Reader and composer keys, tmux shortcuts, Ctrl+G, paste and confirmation prompts stay under host control.

To check rollback, try `keys = { q = "n" }` in the first example and reload. The error identifies `init.lua`, `plug.style`, `dashboard` and the reserved key `q`. Close the error with `q`. The previous `b` mapping still works. Use `:Plug health` to see the diagnostic again, then restore the working configuration and reload.

### Arrange windows

Open a thread list beside an editable scratchpad and a live activity count. All three windows share one Orbmux client inside a single tmux pane.

```sh
python3 examples/dashboard_demo.py --layout
```

1. Press your prefix then uppercase **L** to focus **notes**. Press `i`, type a note and press Esc.
2. Press your prefix then **J** to focus **activity**. Run `:Window resize height +2`, then `:Window zoom` twice to zoom and restore.
3. Press your prefix then **H** for **threads**. Type `/linux`, press Enter to filter and Enter again to read the thread. Backspace in reader navigation mode returns to the same selection. Press `q` on the dashboard to quit the demo. Notes live in memory until client exit.

**Use this layout in your own setup**

Review [dashboard.lua](../examples/dashboard.orbmux/plugin/dashboard.lua) and [workspace.lua](../examples/layout/plugin/workspace.lua), then copy both into your Orbmux `plugin/` directory. Add the [layout](../examples/layout/init.lua) to `init.lua`, replacing any `plug.dashboard` declaration. Use one startup declaration per client.

```lua
require("plug").layout({
  focus = "threads",
  columns = {
    { name = "threads", plugin = "dashboard.lua", view = "home", size = 32 },
    { rows = {
      { name = "notes", plugin = "workspace.lua", view = "notes" },
      { name = "activity", plugin = "workspace.lua", view = "counts", size = 10 },
    } },
  },
  keys = {
    ["<prefix>H"] = "focus threads",
    ["<prefix>L"] = "focus notes",
    ["<prefix>J"] = "focus activity",
    ["<prefix>>"] = "resize width +4",
    ["<prefix><"] = "resize width -4",
  },
})
```

Each window selects a plugin and one of its [registered dashboard factories](#start-in-a-lua-dashboard). Give each window a unique `name` so Orbmux can match it across edits. Choose the initial `focus` or leave it out to start in the first window. The direction names `left`, `right`, `up`, `down` and `next` are reserved.

**Sizing.** Use `columns` for left to right and `rows` for top to bottom. A child's `size` fixes its width or height in terminal cells, including headers and separators. Each group needs at least two children and at least one without a size. Flexible children share the remaining space, with spare cells going to earlier children. Each window needs at least 25 columns and 9 rows. The example needs 57 columns and 19 rows. If the tree no longer fits, only the focused window appears. Expanding the terminal restores the split sizes. A layout can contain up to 16 windows and eight levels of splits.

**Controls.** Run `:Window` for offline help. Use Tab to complete actions and window names. In `keys`, write the action without `:Window`. The client uses your current prefix. Built-in bindings take priority, followed by [tab mappings](#switch-client-tabs), layout mappings and plugin shortcuts. Check `:Plug health` for conflicts.

| Command | Effect |
| --- | --- |
| `:Window focus notes` | Focus a named window. You can also use a direction or `next`. |
| `:Window pin` or `:Window unpin` | Keep this window on its current thread or let it follow [linked selections](#connect-plugin-views) again. |
| `:Window resize width +4` or `:Window resize height -2` | Move the nearest divider on that axis, keeping both sides usable. |
| `:Window split` or `:Window vsplit` | Open another window below or to the right. Two views of the same named buffer share edits and keep independent cursors. |
| `:Window zoom` | Toggle between the focused window and the full layout. |
| `:Window close` | Press `y` to close the focused window. The last window stays open. |

Runtime adjustments affect this client. Edit `init.lua` for future launches. Run `:Plug reload` to apply a changed layout. Orbmux checks all the factories before switching. Duplicate names, missing views and failed factories leave the last working layout in place while its plugins remain available and approved. A reload that would remove a window holding an unsent prompt is refused. Revoking a plugin's preview access unloads its callbacks immediately.

Ordinary plugin commands still use [placement preferences](#choose-where-a-plugin-opens). An explicit `--thread` opens the reader directly. Use `orbmux --clean` to bypass user Lua.

### Switch client tabs

A **tab** keeps a layout inside one Orbmux client. A **workspace** groups sessions and filters which threads a window sees. Each new tab inherits the focused window’s workspace and starts with fresh views of your configured dashboard or layout. Switching tabs leaves session membership and [tmux windows](../README.md#optional-thread-tabs-in-tmux) unchanged.

Try comparing two threads in the [layout demo](#arrange-windows) with `python3 examples/dashboard_demo.py --layout`.

1. In **threads**, type `/linux`, press Enter and run `:Window zoom`.
2. Run `:Tab new review`. The full layout opens again. Filter by `/macos` and press Enter.
3. Run `:Tab prev` to return to the zoomed Linux list. Run `:Tab select review` to return to the macOS list. Press Tab while typing to complete actions and tab names.

| Command | Effect |
| --- | --- |
| `:Tab new` or `:Tab new review` | Open a tab. Automatic names start at `tab2`. Each client supports up to 16 tabs. |
| `:Tab rename checks` | Give the current tab a unique name. Use the same naming rules as [dashboard views](#start-in-a-lua-dashboard). |
| `:Tab select checks` | Switch by name. |
| `:Tab next` or `:Tab prev` | Cycle through tabs in either direction. |
| `:Tab resume` | Return to the tab suspended when [your attachment script](#choose-what-opens-on-attachment) opened a dashboard. |
| `:Tab close` | Press `y` to close the current tab. Focus moves to the next tab, or the previous one at the end. |

The last tab stays open. Orbmux also refuses to close a tab containing an unsent local draft. Closing a tab leaves its agents running. Tabs survive a trip to tmux and back, and disappear when the client exits. Another terminal has its own tabs. Plugins can [search open tabs](#search-open-tabs) with `orb.ui.tab_picker`.

**Plugin state.** Each window keeps its cursor, selection, filter and local keys. Put per-view Lua state inside the dashboard factory. The client shares plugin registrations across tabs. Two views of the same named buffer share text and undo history. Only the active tab draws and contributes visible threads to `ThreadStatusChanged`. When you return to a tab, Orbmux refreshes its views and establishes a baseline for newly visible threads.

**Optional mappings.** Add this [`plug.tabs` example](../examples/tabs/init.lua) once to `init.lua`, on its own or alongside `plug.dashboard` or `plug.layout`. The first tab defaults to `main`. In `keys`, use the command without `:Tab`. For example, `"select main"` jumps to the first tab by name.

```lua
require("plug").tabs({
  name = "main",
  keys = {
    ["<prefix>T"] = "new",
    ["<prefix>N"] = "next",
    ["<prefix>P"] = "prev",
    ["<prefix>X"] = "close",
  },
})
```

Run `:Tab` or `:help tabs` and press **e** to read the example offline.

### Connect plugin views

Use your own Lua script to decide which views follow a selection. The [example layout](../examples/connections/init.lua) puts a thread list on the left, a preview on the right and counts for the selected thread’s session below it.

```sh
python3 examples/dashboard_demo.py --connections
```

1. Press `j` or `k` in **threads**. Both views update while focus stays on the list. The session counts cover visible threads in the same session, even when the list has a filter.
2. Press Enter on a waiting thread. Orbmux opens its reader and composer in **conversation**. In reader navigation mode, press Backspace to return to the same selection and filter.
3. Focus **conversation** with your prefix then **L**. Run `:Window pin`, press your prefix then **H** to return to **threads** and move again. The preview stays put. Enter now opens the thread in **threads**. Return with Backspace, focus **conversation** and run `:Window unpin` to follow future selections.

**Connect your own windows.** Copy [dashboard.lua](../examples/dashboard.orbmux/plugin/dashboard.lua) and the [three personal scripts](../examples/connections/plugin) into your Orbmux `plugin/` directory after reviewing them. Use the example layout in `init.lua`. Its last line selects the personal script and the window to use for committed opens.

```lua
require("plug").connect({ script = "links.lua", reader = "conversation" })
```

The [personal script](../examples/connections/plugin/links.lua) translates one event into the two operations the views understand. The window names come from `plug.layout` and resolve within the originating tab. The same layout in another tab has separate callbacks.

```lua
-- plugin/links.lua
orb.on("ThreadSelected", function(event)
  if event.window ~= "threads" then return end
  local thread = event.thread
  orb.call("conversation", "preview", thread)
  orb.call("session", "show", { host = thread.session_host, id = thread.session_id })
end)
```

Delete the `orb.call("session", ...)` line and run `:Plug reload` to keep only the preview connected. Omit `reader` in `plug.connect` to open threads in the invoking window. Orbmux also opens locally if the reader is closed, pinned, busy editing a draft or unable to see the thread in its workspace. A highlight never moves an unsent draft. An open checks the execution host, thread ID, owning session, availability and workspace before navigation.

**Provide an operation.** Inside the dashboard factory, register an export that updates state local to the view. Orbmux draws the view again after delivery. The [preview](../examples/connections/plugin/preview.lua) saves the full address and looks it up in its own visible summaries on each draw. The [session view](../examples/connections/plugin/session.lua) only needs a session address. Neither imports the other.

```lua
-- Inside the preview factory, before returning its buffer
local host, id
orb.export("preview", function(thread, event)
  host, id = thread.execution_host, thread.thread_id
end)
```

**Events.** Subscribe with `orb.on` in the selected routing script. All four kinds below include `event.tab` and `event.window`. Existing `ThreadEnter` listeners still receive a thread summary after a successful open. `DashboardEnter` and `ThreadStatusChanged` keep their original arguments.

| Name | Additional fields | When to use it |
| --- | --- | --- |
| `ThreadSelected` | `thread`, a verified [summary](#client-api-v1) without excerpts | Preview the initial selection or a change of highlight. |
| `WindowFocused` | — | React when focus moves to a window. |
| `BufferChanged` | `buffer`, the document name, and `revision` | React to ordinary document edits. The event excludes text and private drafts. |
| `notes.lua:Saved` | `data`, the value supplied by the plugin | Handle a custom event from the plugin named `notes.lua`. |

Use `orb.emit("notes.lua:Saved", { revision = 4 })` in a mapped key of a named dashboard or a connected callback. The prefix before the colon must match the emitting plugin’s exact name. The host reserves built-in events. Test handlers with [synthetic events](#choose-the-plugin-and-input) before wiring them to a live dashboard.

**Calls and permissions.** The routing script can call exports directly. To let one export call another window, add a directed permission such as `allow = { conversation = { "session" } }` to the same `plug.connect` table. To receive a result, pass a fourth argument to `orb.call`, a callback taking `(result, event)`. The host queues delivery. Each operation runs in the provider’s own Lua state. Background callbacks cannot take focus, send prompts or answer requests.

Arguments, results and custom event data can contain `nil`, booleans, finite numbers, UTF-8 strings, dense arrays and string-keyed tables. Each payload can have up to 256 values including the root, eight levels and 16 KiB of UTF-8 across keys and values. When passing a thread, include `execution_host`, `thread_id`, `session_host` and `session_id` together. The thread must be online and visible to both windows.

A factory can register up to 64 exports. One event can trigger up to 32 messages and eight levels of calls within 100 ms. Orbmux rejects cycles and stale deliveries. Check `:Plug health` for callback errors.

After a Lua state receives [conversation excerpts](#allow-conversation-excerpts), even a later custom event, argument or result requires a recipient with matching permission and visibility into all those threads. The restriction persists for that state’s lifetime. After private reads from more than 256 distinct threads, reload the plugin before sending data again.

### Choose what opens on attachment

By default, pressing `prefix a` in tmux returns you to the Orbmux view you left. Use this [two-file example](../examples/attachment) to open the dashboard when an agent needs you. A desktop notification alone leaves you in tmux.

1. Save [attach.lua](../examples/attachment/plugin/attach.lua) as `plugin/attach.lua` under the config directory shown by `:Plug health`.
2. Add this [line](../examples/attachment/init.lua) once to `init.lua` in that directory. The example works with the bundled dashboard or your existing `plug.dashboard` or `plug.layout`.

   ```lua
   require("plug").attach({ script = "attach.lua" })
   ```

3. Start a fresh client. While no agent is waiting, begin a reply and switch to tmux and back with `prefix a`. Your cursor returns to the unsent reply.
4. Switch to tmux again. When another agent in the same workspace asks a question or requests approval, press `prefix a`. The dashboard opens. Run `:Tab resume` to return to the suspended tab with the same focus, scroll position and draft.

**Choose a view.** Register one `OrbAttached` handler in the script selected by `plug.attach`. Orbmux asks only that script before the first frame on launch and each successful return from tmux. The event excludes conversation text and drafts.

```lua
-- plugin/attach.lua
---@param event OrbAttached
---@return OrbAttachChoice
local function choose(event)
  if (event.waiting or 0) > 0 then
    return "dashboard"
  end
  return "resume"
end

orb.on("OrbAttached", choose)
```

| Field | Value |
| --- | --- |
| `event.reason` | `"initial"` when the client first takes the terminal, `"tmux"` on return. |
| `event.can_resume` | `true` when this client has a previous view to restore. |
| `event.waiting` | Count of online threads with status `waiting_for_you` in the focused workspace’s active list. An unreliable snapshot gives `nil`. |

Return `"resume"` to continue where you left off or `"dashboard"` to show your configured home. With the bundled dashboard, `"dashboard"` explicitly opens the list of active threads across the focused workspace.

If you left a reader or draft open, Orbmux keeps it in its own tab. Repeated trips can reuse the dashboard tab while it still shows that home. Use `:Tab resume` from the dashboard tab to return to your work. If the daemon disconnects, you can still resume and edit the local draft. After restarting the client, [recover the text and caret](#recover-and-discard-private-drafts) in the original thread.

**Choose another layout.** To open a thread list beside activity counts only when work is waiting, copy [dashboard.lua](../examples/dashboard.orbmux/plugin/dashboard.lua) and [workspace.lua](../examples/layout/plugin/workspace.lua) into `plugin/`. Replace the `plug.attach` line in `init.lua` with the following declaration. You can name up to 16 [layouts](#arrange-windows), each with up to 16 windows.

```lua
require("plug").attach({
  script = "attach.lua",
  layouts = {
    inbox = {
      columns = {
        { name = "threads", plugin = "dashboard.lua", view = "home" },
        { name = "activity", plugin = "workspace.lua", view = "counts" },
      },
    },
  },
})
```

In `plugin/attach.lua`, change `return "dashboard"` to `return { layout = "inbox" }`. The decision only chooses a view. It cannot send a prompt or approve a request.

**Fallbacks.** Orbmux allows 100 ms for a decision. If the handler is missing, fails, times out or returns an invalid choice, Orbmux resumes your previous view. It also resumes if the snapshot is unreliable, a factory fails or the layout would exceed the limits of 16 tabs or 64 documents. On first launch there is no suspended tab, so `"resume"` opens the configured home. The bundled dashboard highlights the last active session in the session chooser and waits for you to open it.

Explicit `--thread` targets, dedicated tmux readers and `--clean` bypass the handler. Switching away, a failed handoff, resizing, reloading, reconnecting the daemon and returning from Ctrl+G leave it idle.

### Edit a scratchpad

Save [scratch.lua](../examples/scratch.orbmux/plugin/scratch.lua) as `plugin/scratch.lua` under the config directory shown by `:Plug health` (usually `~/.config/orbmux`). Run `:Plug reload` and `:Scratch`.

1. Press `i`, type a task and press Esc. Press `t` to add a checkbox and `t` again to check it. Use `u` to undo and Ctrl+R to redo.
2. Press your prefix then `%` and run `:Scratch` in the new pane. Both views share text and undo history. Each has its own cursor, selection, mode and scroll position.
3. In Normal mode press `q` to close the view or `:` to run a command. Reopen with `:Scratch` to pick up where you left off.

**Notes live in memory until client exit or explicit discard.** A full `:Plug reload` keeps the text and detaches local keys. Run `:Scratch` again to restore the bindings. If the plugin breaks or disappears, run `:Plug buffers`, select with `j` or `k` and press Enter to reopen without callbacks. To discard a document, close all its views, select it in `:Plug buffers` and press `D` then `y`.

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

The name belongs to one plugin and source in this client. Only the first open uses `text`. Set `editable = false` for a read-only view with navigation, selection and yank. For local keys in a read-only view, opt into [selectable regions](#select-rows-and-cards). Request a fresh handle inside each command, prefix callback or view factory. Attach keys before opening the view or returning the handle. Either action consumes it. Check `if orb.buf then` when supporting older v1 clients.

A local key is one character other than `q`, `:` or a control character. It runs only in Normal mode with no pending command or count. Typing in Insert mode and pasting never trigger it. In an editable view the plugin receives its own current logical line in `cursor.line`, plus one-based `cursor.row` and `cursor.column` (counted in graphemes). Private prompts and their keystrokes stay separate.

Return a string to replace the line in one undo step. The string can include newlines. Returning nil leaves the line alone. Orbmux ignores failed callbacks and stale results. The initial text, input line and replacement each have a 64 KiB limit. Use a nonblank UTF-8 name up to 128 bytes without control characters. Each invocation can declare up to eight buffers, each view supports 64 mappings and the client retains up to 64 documents.

Use `:help scratch` in the client or inspect the declared view from a checkout without starting a daemon. The fixture reports the editable `notes` buffer and the `t` mapping with its description. It leaves the mapping unexecuted.

```sh
orbmux plug test examples/scratch.orbmux --fixture examples/fixtures/pane.json --command Scratch
```

### Rebuild an open view

To keep a view open during a [named reload](#reload-one-local-plugin), move the buffer setup and mappings from the command into a factory. Register the factory once at load time. Keep actions that should happen only at the user's request in the command.

```lua
orb.view.define("notes", function()
  local notes = orb.buf.get_or_create("notes", { text = "Review the patch" })
  orb.keymap.set("!", function(cursor)
    return "! " .. cursor.line
  end, { buffer = notes, desc = "Flag line" })
  return notes
end)

orb.command("Notes", function()
  orb.view.show("notes")
end)
```

The factory takes no arguments. Return the handle and, optionally, the options you would have passed to `orb.view.open`. Keep the view and document names stable. Orbmux calls the replacement factory once per open window to reattach the new mappings and drawing code. The text belongs to the existing document. The factory cannot open another view or navigate.

When migrating a direct `orb.view.open` call, close the old view before the first named reload. Reopen it once through the new command. See `:help orb.view.define` and press `e` to read the Kanban implementation.

### Choose where a plugin opens

To open the [agent board](#read-the-agent-board) or [Worklog](#draw-around-a-buffer) beside a thread and bring up [Scratch](#edit-a-scratchpad) over it, add this [example](../examples/placement/init.lua) to `~/.config/orbmux/init.lua`. The personal scripts stay unchanged.

```lua
require("plug").place({
  ["scratch.lua"] = "popup",
  ["board.lua"] = "vsplit",
  ["worklog.lua"] = "vsplit",
})
```

Run `:Plug reload` and open `:Scratch`, `:AgentBoard` or `:Worklog`. The rule takes effect the next time the plugin calls `orb.view.open` or `orb.view.show`. Existing views stay where they are. Reopening restores their local keys and drawing after a full reload, with the same text and undo history.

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

### Select rows and cards

Save [regions.lua](../examples/regions.orbmux/plugin/regions.lua) as `plugin/regions.lua` in your config directory. Run `:Plug reload` and `:Steps`. Use `j` and `k` to move through the three steps. Press `q` to close. To add a shortcut to the last step, put this mapping before `orb.view.open`.

```lua
orb.keymap.set("G", function(view)
  local last = view.regions[#view.regions]
  return last and last.id
end, { buffer = buf, desc = "last" })
```

Open an `editable = false` buffer with `orb.view.open(buf, { regions = draw })`. Orbmux calls `draw(canvas)` on open, resize and successful movement callbacks. Draw the whole layout each time. Use `canvas.width` and `canvas.height` for the visible area and `canvas:text` for headings and labels. A region view uses the full drawing area. Leave out `render` and `canvas:buffer`.

```lua
local selected = canvas:region("review", 4, 1, 24, 2)
canvas:text(4, 1, selected and "> Review" or "  Review")
canvas:text(5, 3, "Read the patch")
```

`canvas:region(id, row, column, width, height, highlight?)` registers one rectangle and returns whether it is selected. Coordinates and extents use one-based terminal cells through 65,535 on each axis. A region can extend beyond the visible area. The selected rectangle uses the [named highlight](#draw-around-a-buffer) you supply, defaulting to `Visual`. Use up to 256 non-overlapping rectangles and unique, nonblank UTF-8 IDs of up to 128 bytes without control characters. The same 256 text calls and 64 KiB limit apply.

The first region gets the initial selection. Each mapping receives a fresh copy of the layout with `width`, `height`, `selected` and `regions` in declaration order. Each item has `id`, `row`, `column`, `width`, `height` and `highlight`. Return an existing ID to select it or `nil` to stay. Lua chooses what each direction means. Orbmux scrolls to reveal the selection, aligning oversized items at the leading edge. Each open view keeps its own selection and scroll. Reordering preserves the ID. If the item disappears, `selected` is nil until a mapping picks another item.

Paste and unmapped keys stay in the view. Prefix navigation, `:` and `q` remain available. Each view queues up to 64 movement keys and drops pending moves on resize or loss of focus. A failed movement keeps the last selection. Inspect `:Plug health` for errors. On reload, the underlying read-only text remains available. Run `:Steps` again to restore the interactive view.

Inspect the initial layout offline. The report lists both keys without running them and shows `"plan"` in `regions.selected`.

```sh
orbmux plug test examples/regions.orbmux --fixture examples/fixtures/pane.json --command Steps
```

### Open a thread from a region

Set `threads = true` alongside `regions` to receive the same [visible summaries](#interactive-thread-pickers) as a picker. The array includes the workspace name and offline threads. Drafts and private titles stay out of it. Existing static region views keep their single-argument draw callback.

Save this as `plugin/live.lua` under your config directory, run `:Plug reload` and open `:Live`. Press `j` to cycle through rows. Press Enter to open the selected online thread, then Backspace in reader navigation mode to return. Press `q` in the view to close it.

```lua
orb.command("Live", function()
  local buf = orb.buf.get_or_create("live", { editable = false })

  ---@param view OrbRegionContext
  local function next_row(view)
    for i, item in ipairs(view.regions) do
      if item.id == view.selected then
        return view.regions[i % #view.regions + 1].id
      end
    end
    if view.regions[1] then return view.regions[1].id end
  end
  orb.keymap.set("j", next_row, { buffer = buf, desc = "next" })

  ---@param canvas OrbLiveCanvas
  ---@param threads OrbPickerThread[]
  local function draw(canvas, threads)
    canvas:text(1, 1, "Threads", "Title")
    for index, thread in ipairs(threads) do
      if index > 255 then break end
      local active = canvas:thread(index, index + 1, 1, canvas.width, 1)
      local state = thread.online and thread.status or "offline"
      canvas:text(index + 1, 1, (active and "> " or "  ") ..
        thread.execution_host .. " " .. thread.thread_name .. " " .. state)
    end
  end
  orb.view.open(buf, { regions = draw, threads = true })
end)
```

`canvas:thread(index, row, column, width, height, highlight?)` binds one rectangle to an entry in the original snapshot. It returns whether that thread is selected. If you sort or group rows, keep their original one-based indices. Each thread can appear once. Orbmux generates the stable ID `execution_host/thread_id`. Live views reserve `/` for these IDs. You can mix in ordinary `canvas:region` items, which ignore Enter.

Movement callbacks can read `view.threads[item.thread]` for a bound item. The index belongs to this layout only. Lua receives a fresh copy for each callback. Editing that copy cannot redirect Enter. A rename or reorder triggers a redraw even when status counts stay the same. If a thread disappears, press a movement key to choose again.

Enter never submits a prompt or answers a request. Orbmux checks the current selection, workspace and connection before opening. If the view changes while loading, select the thread again and press Enter. Backspace still edits text while you type in a reply.

To inspect bindings offline, run the following from the checkout with the script saved as `live.lua`.

```sh
orbmux plug test live.lua --fixture examples/fixtures/pane.json --command Live
```

In the report, `regions.selected` is `laptop/review`. The next entry has ID `devbox/review` and `thread` equal to 2. The two threads share a local ID and open on different hosts.

### Filter a live view

Add `filter = true` to reserve `/` in this view. Press `/` to edit the current filter. Type or paste text, then press Enter to apply it or Esc to cancel. Press Enter again on a selected row to open the reader. Each view keeps its own query, even when two panes share a buffer.

In the Live example, replace the draw function and the call to `orb.view.open` with the following code. It searches names, projects, agents and any available excerpts. Keep the original index for `canvas:thread` and use a separate counter for the displayed row.

```lua
  local function matches(thread, query)
    if query == "" then return true end
    for _, value in ipairs({
      thread.thread_name, thread.workspace_name, thread.session_name,
      thread.provider or "", thread.last_user_message or "",
      thread.last_agent_message or "",
    }) do
      local text = value:lower()
      for i = 1, #text - #query + 1 do
        if text:sub(i, i + #query - 1) == query then return true end
      end
    end
    return false
  end

  ---@param canvas OrbLiveCanvas
  ---@param threads OrbPickerThread[]
  ---@param query string
  local function draw(canvas, threads, query)
    local row = 1
    for index, thread in ipairs(threads) do
      if row > 256 then break end
      if matches(thread, query:lower()) then
        local active = canvas:thread(index, row, 1, canvas.width, 1)
        canvas:text(row, 1, (active and "> " or "  ") ..
          thread.execution_host .. " " .. thread.thread_name)
        row = row + 1
      end
    end
    if row == 1 then canvas:text(1, 1, "No matches") end
  end
  orb.view.open(buf, { regions = draw, threads = true, filter = true })
```

Try `--query Studio` with the fixture above. The selected ID should be `devbox/review`. This example folds ASCII case. Lua controls matching and order. The mapping receives the committed string in `view.query`. A changed filter selects its first result. Canceling keeps the previous query, selection and scroll. Use Ctrl-U to clear the prompt.

### Allow conversation excerpts

**Excerpts are off by default.** Run the plugin once to load it, then use `:Plug previews live.lua` for the personal script above. For an installed plugin, use its name from `:Plug`. Review the source and scope, then press `y` to allow or Esc to decline.

The grant covers that loaded plugin’s thread pickers, custom pickers and live views in **this client**, across all workspaces. Each callback sees only threads visible in its invoking pane. The plugin can remember text and display it elsewhere while loaded. Grant access only to code you trust. Installation and approval of a checkout grant no excerpt access.

| Optional field | Source |
| --- | --- |
| `last_user_message` | Tail of the last user prompt that started a turn. Queued work has to start first. |
| `last_agent_message` | Tail of the last ordinary agent message from a completed turn. |

Orbmux clips each tail at a grapheme boundary within 256 Unicode code points. Excerpts arrive asynchronously and can be absent, including on offline threads and older servers. Keep metadata search usable when either field is `nil`. Orbmux excludes drafts, tools, provider commands, questions and answers, approvals, submitted results, private reasoning, peer and scheduled inputs, and ambiguous sources.

Use `:Plug revoke live.lua` to unload that instance and clear its preview displays across panes. Text already copied into notes stays in those documents. Run `:Plug reload` to use the plugin again with metadata alone. Reloading or restarting clears all grants, including for personal scripts. Other clients have independent grants. Callback errors from a granted instance hide their message in `:Plug health`.

To try this offline, add `"previews": true` to your fixture and supply synthetic excerpt strings on individual threads. This affects only the fixture run.

### Navigate the Kanban board

From the checkout, start a private orb with a temporary copy of [kanban.lua](../examples/kanban.orbmux/plugin/kanban.lua) and four scripted threads.

```sh
python3 examples/dashboard_demo.py --kanban
```

Run **`:Kanban`**. Two checks need approval. Two other threads are parked. At 120 columns you see Waiting, Working, Review and Other side by side. Below 100 columns the board stacks the nonempty groups. Each card shows a title above its status and address. Offline threads appear under Other.

| Key | What happens |
| --- | --- |
| `j` / `k` | Move down or up within a group. Stop at the edge. |
| `h` / `l` | Go to the previous or next nonempty group. Keep the same position or land on the last card of a shorter group. |
| `/` | Edit this view’s filter. Enter applies it, Esc cancels and Ctrl-U clears the prompt. |
| Enter | Open the selected online thread. The request stays pending. |
| Backspace | Return from reader navigation mode to your selection and filter. |
| `q` | Close the board. Quit the dashboard to remove the temporary files. |

Try `/linux`, Enter, then Enter again to inspect the approval. Press Backspace to return. Search matches literal text in a public name, workspace, session, provider or full `host/id`, ignoring ASCII case. The board draws the first 60 matches in snapshot order, grouped by status. If it says `60 of 100`, narrow the query to find a later card.

To keep the board, save the script as `plugin/kanban.lua` under your usual Orbmux config directory, run `:Plug reload` and reopen `:Kanban`. To place it below your reader, add `["kanban.lua"] = "split"` to your [placement rules](#choose-where-a-plugin-opens). Each view keeps its own selection and filter.

**Optional excerpt search** requires [permission](#allow-conversation-excerpts). For a trusted personal copy, run `:Plug previews kanban.lua` and review the scope. The script searches available message tails without printing them. Unsent drafts stay private. Use `:Plug revoke kanban.lua` to unload the instance.

#### Change horizontal movement

1. In a fresh demo, run `:Kanban`. Press `j` to select **macOS checks**, then `l`. You land on **Scratch thread**, the second card in Other. Moving leaves both threads unchanged.
2. Press `q` and use `:Plug health` to find the temporary config directory. Edit `plugin/kanban.lua` in another terminal. In `move`, replace `target[math.min(position, #target)]` with `target[1]`.
3. Run `:Plug reload`, reopen `:Kanban` and press `jl` again. This time you land on **OAuth callback**, the first card in Other. If a mapping returns an unknown ID, check `:Plug health` for the key and source line. Fix it, reload and reopen.

The mapping uses `view.regions` from the focused board. It returns an ID. Orbmux keeps that card visible and checks the address again on Enter. See `:help kanban`, then press `e` to compare with the bundled source, even in a clean client.

#### Check the layout offline

Two hosts on the [synthetic board](../examples/fixtures/kanban.json) share the local thread ID `review`. Run these commands without a daemon.

```sh
sample=examples/fixtures/kanban.json
orbmux plug test examples/kanban.orbmux --fixture "$sample" --command Kanban --width 50
orbmux plug test examples/kanban.orbmux --fixture "$sample" --command Kanban --width 120
orbmux plug test examples/kanban.orbmux --fixture "$sample" --command Kanban --query staging
```

Both widths report `regions.selected` as `devbox/review`. The first two rectangles in `regions.regions` show why the script saves the original index for [`canvas:thread`](#open-a-thread-from-a-region).

| Card ID | Snapshot index | Row, column at 50 | Row, column at 120 |
| --- | --- | --- | --- |
| `devbox/review` | 2 | 4, 1 | 4, 1 |
| `laptop/review` | 1 | 8, 1 | 4, 31 |

The last command finds only `devbox/review` through a synthetic agent excerpt. Set `"previews": false` in a fixture copy to see `No matches`. The [fixture runner](#test-a-local-plugin-without-a-daemon) reports the initial layout. Use the demo to exercise the keys.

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

**For plugin authors**, only the title lives in the read-only buffer. The renderer draws the live numbers from `counts` on each refresh. Seed text applies only when the document is first created. This read-only canvas accepts navigation and yank, and rejects editing and local mappings. To select an individual thread, open a [thread picker](#interactive-thread-pickers) from a separate command, as [`:Counts`](../examples/statusline.orbmux/plugin/statusline.lua) does. A renderer receives totals and cannot open another view.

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

Command callbacks, prefix key callbacks and a custom picker’s [`on_select`](#pick-a-custom-action) can request navigation. The client applies the last request to open a thread, composer, team preview, panel, picker or buffer after the callback succeeds. It drops the request if the pane closes, changes workspace or reloads plugins. When supporting older v1 clients, check `if orb.thread and orb.thread.next then` before registering the command and mapping.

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

Opening the composer creates no thread and sends no prompt. If the workspace has no session, Orbmux offers to create one first. Press F2 to choose a provider, then type a prompt and press F5 to park it on the daemon or Enter to send. With multiple hosts, confirm the execution host first. Esc backs out of the host or provider picker. **Esc in the composer closes only this view and keeps the text locally.** Running `:ThreadNew` again starts a separate prompt.

### Recover and discard private drafts

Press `i` in the original reader to reopen a first prompt, follow-up or answer. If several questions are open, select the right one with `Tab` first. Each answer belongs to its original turn and request. To recover a prompt before a thread exists, use `:Drafts`. Review the original session, provider and host before sending.

Try editing a reply in two windows of one client. Type part of a reply, switch to another window, open the same thread and press `i`. Press `Home`, insert a line with `Alt+Enter` and switch back. The first window still points into the same text. Arrow keys, `Home` and `End` move each caret independently. `Ctrl+Z` undoes a shared edit and `Ctrl+Y` redoes it. Autosave keeps the text and last active caret across restarts. Undo history stays in memory.

`Ctrl+G` hands the draft to your external editor. Save and close to review the result as one undoable edit. An unsuccessful edit leaves the original intact. `F5` parks a new or first prompt on the daemon and keeps a follow-up or answer local to the reader. Autosave alone never parks, queues or sends a message.

Run `:Drafts` from a dashboard or reader in navigation mode.

| Key | Action |
| --- | --- |
| `j` / `k` | Select a private draft or conflict copy. |
| `Enter` | Review the selected draft. A closed question's answer stays separate from every later question. |
| `D` | Request discard of the selected revision. Confirm with `y` or cancel with `n`. |
| `r` | Retry saving after fixing a storage error. Keep this client open until the save succeeds. |
| `Esc` | Return to your previous view. |

From a reader, press `Esc` to close the composer and run `:DraftDiscard`. Confirmation clears this draft, its undo history and its local recovery entry across views. If the revision changed, reopen `:Drafts` and review it again. Discard leaves daemon-parked prompts and drafts created through the external `compose` protocol intact.

If two clients edit the same saved revision, Orbmux preserves both versions. Open the copy you want in `:Drafts` and review it before sending. If a submission is marked **uncertain**, check the original thread for delivery first. Recovery never replays a submission. When the original session, host or question is unavailable, you can still read the saved text and scroll with `j` and `k`.

If you see **Draft not saved**, keep the client open. Orbmux retries before quitting or switching back to tmux and keeps the client open if the save still fails. Check the directory permissions and free space, then press `r` in `:Drafts`. Closing the terminal forcibly can lose changes that are still in memory.

The client stores drafts in `private-drafts/<host>+<id>.json` relative to the local orb configuration directory. The directory uses mode `0700` and the plaintext file uses `0600`. The identifiers come from the local orb's configured thread address. Lua can open a fresh composer, but the client keeps private text and recovery entries out of plugin search, events and public protocol reads.

### Grant a plugin access to a draft

Plugins start with no draft access. Installing a plugin, opening a composer, reading conversation excerpts or holding a public API token grants no draft permissions. Grant only the operations you want the plugin and its dependencies to perform.

Try [format.lua](../examples/draft-format.orbmux/plugin/format.lua) with a sample reply. It uppercases ASCII letters in the selection, or the whole draft when there is no selection.

1. Copy the file to `~/.config/orbmux/plugin/format.lua` and run `:Plug reload` in a reader. Open a reply with `i` and type `check logs`. Hold `Shift` and press Left four times to select `logs`. Shift also works with the other arrows, Home and End.
2. Press `Ctrl+O` to open the command line, type `Plug draft format.lua read edit` and press Enter. Check the target, permissions, loaded plugin and its dependencies. Use `j` and `k` to scroll. At the end, press `y` to allow or Esc to cancel.
3. Press `Ctrl+O`, type `FormatDraft` and press Enter. The reply becomes `check LOGS`. Press `Ctrl+Z` once to undo. The formatter has no permission to send.
4. Press `Ctrl+O` and run `Plug undraft format.lua edit`. Try `FormatDraft` again. The replacement fails and the text stays unchanged. Use `Plug undraft format.lua` to revoke the remaining access.

For a reply held locally with `F5`, use `:` in reader navigation mode. A plugin can also register a prefix mapping to its command or callback. A grant covers that plugin instance on this draft in this pane and client. Changing panes or tabs or losing terminal focus ends access, even if the other view shares the same text. Grant access again after leaving the view, opening an external editor with `Ctrl+G`, reloading plugins or changing the source.

Use `:Plug draft <name> <permissions>` with the loaded plugin name and one or more space-separated permissions. Confirming replaces its current grant. Use `:Plug undraft <name> [permissions]` to remove individual permissions or omit them to remove all.

The review shows the Git commit for a managed plugin or a SHA-256 digest of local Lua sources. For a personal script, the digest covers that file and the modules it can load from `lua/`. Changes to a dependency or a module can invalidate access. Reload the plugin and review the new sources. Local and personal Lua files must fit within 16 MiB across the reviewed sources. Use regular files in the reviewed directories. Orbmux rejects symlinks inside them.

| Permission | What a foreground command or prefix callback can do |
| --- | --- |
| `read` | Read **the entire draft** and this view's selection. Selecting a word does not limit what a trusted plugin can read. |
| `edit` | Insert or replace text or change the selection. With edit alone, the plugin receives no previous text or selection. |
| `submit` | Request one ordinary send of the current revision as a first prompt or reply on an existing thread. The host checks the target before sending. |

Use Orbmux's own controls for new threads, answers, approvals, interruptions, accepting results and discarding drafts. Events, exports and renderers cannot submit. Draft access never exposes raw keystrokes, registers or undo history.

Orbmux runs granted callbacks in a separate Lua state with the reviewed dependency code. **Trusted code can remember text while loaded.** This state cannot publish messages to other plugins or open ordinary plugin views. Lua 5.1 shares its random number generator across states, so `math.random` and `math.randomseed` are unavailable in the private state, including during setup. Error reports hide the callback's message. Revocation unloads the private state and invalidates pending work. Review edits before sending.

#### Work with a draft handle

Call `local d = assert(orb.draft.current())` inside each granted callback. The handle expires when the callback returns. It addresses one revision. A stale response cannot change a newer draft. Each range starts at a zero-based UTF-8 byte offset and ends just before `finish`. Both ends must fall on grapheme boundaries. For example, in `αb`, the range `0, 2` covers `α`. Lua's `#text` gives the byte length.

| Method | Result or requested change |
| --- | --- |
| `d:read()` or `d:read(start, finish)` | Get text, up to 64 KiB per read. |
| `d:selection()` | Get `start, finish`. Equal offsets identify the caret. |
| `d:select(start, finish)` | Set the selection in this view. Use equal offsets to move the caret. |
| `d:insert(at, text)` | Insert UTF-8 text at a boundary. |
| `d:replace(start, finish, text)` | Replace a range. Pass `""` to delete it. |
| `d:edit({{start = 0, finish = 2, text = "a"}, ...})` | Apply an array of replacements as one undo step. |
| `d:submit()` | Request an ordinary send. Success here means the request was staged. The host checks it again after the callback. |

Use disjoint ranges with distinct starts, ordered by offset in the original text. Reads still see that original text during the callback. All text edits in one callback share a limit of 64 edits and 64 KiB of replacement text. They commit together as one undo step. Use separate callbacks to change a selection, edit text or submit.

Missing permission returns `nil, "draft access denied"`. Mutations return `true` when staged. Invalid arguments and stale handles raise errors. Orbmux rejects an invalid batch as a whole, including when a write-only caller supplies offsets that split a grapheme.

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
- Orbmux calls `items(threads, query)` on open and when the query, visible summaries or permitted excerpts change. Rapid edits may be combined. Thread pickers, custom pickers and live views receive `workspace_name`, the owning session’s workspace or `""` if unassigned.
- Return a dense array of rows. Each row needs a string `label` and a unique one-based `index` into that call’s original thread array. Keep indices intact when sorting. The client resolves the selection by host and thread ID and checks visibility again before opening it.
- Optional `highlights` are one-based Unicode code point positions in the label. For `"東京X"`, `{ 2, 3 }` marks `京X`. Optional `preview` is an array of up to 32 strings. An empty preview shows the thread address.
- Input and displayed strings are limited to 512 characters with control characters removed. Each returned string must be valid UTF-8 of at most 64 KiB. A row can have up to 4,096 highlight positions. The expanded result is limited to 2 MiB.

Type or paste to edit, use Left, Right, Home, End, Backspace or Delete, and clear with Ctrl-U. All printable characters, including `j`, `k`, `q` and `:`, enter the query. Use ↑/↓ or Ctrl-P/Ctrl-N to select, Enter to open and Esc or Ctrl-C to cancel. From reader navigation mode, Backspace returns to the picker with its query intact.

Live refreshes follow the selected thread by host and thread ID. If it disappears, the highlight and preview clear. Select a row or edit the query before pressing Enter again.

For literal substring search, see [`:Find`](../examples/finder.orbmux/plugin/finder.lua). The restricted Lua library omits `string.find` even with the plain flag. The example uses `string.sub` and folds ASCII case. Press Backspace from a match, then Esc from the picker to return to the original draft.

### Search open tabs

Save this command in `plugin/tabs.lua`, run `:Plug reload` and try `:FindTab`. Type the start of a tab name. Enter switches to that tab with its existing windows and focus. Esc leaves the layout alone.

```lua
orb.command("FindTab", function()
  orb.ui.tab_picker({
    title = "Tabs",
    items = function(tabs, query)
      local rows = {}
      for i, tab in ipairs(tabs) do
        if tab.name:sub(1, #query) == query then
          rows[#rows + 1] = {
            index = i,
            label = tab.name,
            preview = { tab.workspace_name, tab.session_name, "Windows " .. tab.windows },
          }
        end
      end
      return rows
    end,
  })
end)
```

Each entry describes one open Orbmux tab in this client. It has an opaque `id`, a `name`, an `active` flag and a `windows` count. Orbmux looks up the focused window’s session in the invoking pane’s visible summaries. Without a match, `workspace_name` and `session_name` are empty strings. Tab entries contain no conversation text or drafts.

Keep the one-based `index` from the original `tabs` array when sorting or filtering. Orbmux resolves it to the original tab ID, so a change to the label or the Lua copy cannot redirect a selection. The [thread picker](#interactive-thread-pickers) prompt, query, keys, highlights, preview format and size limits apply here and to custom pickers. An empty preview shows the label. Use a plain Enter press to activate a result. Check for each function on older v1 clients.

### Pick a custom action

Use `orb.ui.picker` when the results belong to your plugin. This command lets you choose a status, then opens a live list of matching threads.

```lua
orb.command("ByState", function()
  orb.ui.picker({
    title = "Thread status",
    items = function(_, query)
      local rows = {}
      for _, status in ipairs({ "working", "waiting_for_you", "parked" }) do
        if status:sub(1, #query) == query then
          rows[#rows + 1] = { id = status, label = status }
        end
      end
      return rows
    end,
    on_select = function(id)
      orb.ui.threads({
        title = id,
        filter = function(thread) return thread.status == id end,
      })
    end,
  })
end)
```

- `items(threads, query)` gets the same visible summaries as a thread picker. You can ignore them, as above. Return a dense array of up to 4,096 rows even when there are no threads.
- Give every row a `label` and a unique, stable `id`. Use a nonblank UTF-8 string of at most 256 bytes without control characters. Keep the same ID for the same choice across queries and refreshes.
- Enter closes the picker and calls the required `on_select(id)` once for a current result in the invoking pane. It can open another picker or view. The callback receives no dashboard snapshot. Esc and Ctrl-C cancel without calling it.

## Manage versions and recover

Open `:Plug` to review plugin state. Use the arrows or `j` and `k` to move, Enter for details and `q` or Esc to close. Run `:Plug install waiting.orbmux` to limit an operation to one plugin and its requirements. During review, `d` shows the diff, `y` confirms and `n` cancels.

Disk operations also work from a terminal with `orbmux plug <action> [name]`, even without a running orb. A noninteractive shell prints pending decisions and exits unsuccessfully when confirmation is needed.

| Action | When to use it |
| --- | --- |
| `explain NAME` | [Find the source of each setting](#explain-plugin-settings) and compare the active selection with disk. |
| `install` | Install missing declarations or review a replacement after changing a source or requested ref. The old snapshot remains on disk while the replacement is pending. |
| `check` | Fetch a preview without changing active code or the lockfile. Inspect moved tags here. |
| `update` | Review new commits for installed tracking plugins. |
| `update NAME` and `follow NAME` | [Track a distributed plugin independently or return to its recommendation](#update-one-plugin-independently). |
| `sync` | Review installs, updates and removals together. |
| `clean` | Review stale lock entries and unused managed snapshots. Plug [keeps copies needed for recovery or by open clients](#recover-a-complete-selection). |
| `restore` | [Reproduce the current lock](#recover-a-complete-selection), including exact distribution and plugin commits and tracking choices. |
| `log` and `rollback` | Press `L` to inspect recent changes and failures, then `b` to [review the previous lock](#recover-a-complete-selection) against today's personal configuration. |
| `reload` | Re-read config and local code in this client without fetching. Use it after making changes from another client or the shell. |
| `reload NAME` | [Reload one approved local checkout](#reload-one-local-plugin) and its loaded dependents in this client. |
| `dev NAME` and `dev NAME off` | [Start or stop watching](#watch-a-local-plugin) an approved local checkout in this client. |
| `health` | Diagnose bad declarations, missing tools and loading errors. In a running client, inspect recent callback errors too. |

Snapshots live under `${XDG_DATA_HOME:-~/.local/share}/orbmux/plug`. Approvals, history and the previous lock live under `${XDG_STATE_HOME:-~/.local/state}/orbmux/plug`. Open [`:help distribution-recovery`](#recover-a-complete-selection) for offline help.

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
