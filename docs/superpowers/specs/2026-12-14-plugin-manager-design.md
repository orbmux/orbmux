# Plug, the Orbmux plugin manager

Design for review · 14 December 2026

**Sharing a plugin should take a Git repository and one line in a README.** Someone who writes a useful command in their dotfiles should be able to publish that same file. Someone else should be able to try it in a running Orbmux client and share the exact versions they use with a teammate.

The requested experience is **lazy.nvim-style Lua specs and a built-in `:Plug` screen**. The names, API and release boundaries below are proposals. The examples use a fictional repository, `alice/waiting.orbmux`.

## From a personal shortcut to a public plugin

Alice puts this file in `~/.config/orbmux/plugin/waiting.lua` and runs `:Plug reload`. Typing `:Waiting` opens a list of threads that need a reply or approval in the current workspace.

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

She moves `plugin/waiting.lua` into a Git repository with the same relative path. She can now test the working copy with `{ dir = "~/src/waiting.orbmux" }`, edit it and run `:Plug reload` without committing anything. Moving the file avoids registering the command twice.

She pushes the repository and puts the following installation line in the README.

```lua
require("plug").setup({ "alice/waiting.orbmux" })
```

That is the entire setup for a new user. Plug ships with the client. A plugin needs no registry account, package manifest, build step or release tag. Recommend the `.orbmux` suffix and the `orbmux-plugin` repository topic for discovery. Both are optional. A future catalog can index these same repositories.

Bob copies the line into `~/.config/orbmux/init.lua`, or adds `"alice/waiting.orbmux",` to his existing list. He runs `:Plug install`, which reads the saved config, finds missing plugins and shows the source and resolved revision before first use. Bob confirms once for the batch, then runs `:Waiting` without restarting the client or daemon. He can select a thread on another host, press Enter to open the existing reader and return to the list with Backspace.

The release test is to do this with two fresh config directories and a Git remote. The only material shared between Alice and Bob is the repository URL and the README snippet.

## A configuration that grows with the user

Keep the small configuration valid as plugins gain features. Users can replace a string with a table to change how their copy loads. For example, Bob wants to load the command only when he uses it and bind it to his current Orbmux prefix followed by `W`.

```lua
-- ~/.config/orbmux/init.lua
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

For a larger setup, `require("plug").setup("plugins")` reads `lua/plugins/init.lua` if present, then the other `lua/plugins/*.lua` files in filename order. Each file returns a list of specs. Support `{ import = "plugins" }` in an inline list with the same rules. Report import cycles with their file paths. The singular `plugin/` contains runnable personal scripts. The plural `lua/plugins/` contains user declarations.

These conventions follow [Neovim’s plugin layout](https://neovim.io/doc/user/lua-plugin/), [lazy.nvim’s plugin specs](https://lazy.folke.io/spec) and [its modular configuration](https://lazy.folke.io/usage/structuring). Orbmux supplies its own `orb` API. A plugin that calls Neovim’s `vim.*` API needs a port.

### First version of the spec

| Field | Meaning |
|---|---|
| First string, `url` or `dir` | Choose one. Expand `owner/repo` to GitHub. Accept full HTTPS and SSH Git URLs, or an explicit local directory. Expand a leading `~/` and resolve relative directory paths from the client config root. |
| `name` | Stable, unique name used by commands and the lockfile. Defaults to the repository or directory basename without `.git`. |
| `branch`, `tag`, `commit` | Choose at most one. Follow the default branch when omitted. Track branches on explicit update. Keep tags and full commit IDs fixed. Report a moved tag for review. |
| `pin = true` | Install once, then skip updates while retaining the lock. A restore still honors the lockfile. |
| `enabled = false` | Skip loading, installation and triggers. Keep existing files and lock entry while the declaration remains. |
| `dependencies` | List of strings or nested specs in the user's configuration. Include all requirements in the README snippet. Load dependencies before the parent. |
| `cmd`, `keys`, `event` | Activate on the first matching command, key or client event. Command and event accept a string or list. A key entry maps a prefix chord to a command with an optional description. |
| `opts`, `main` | Pass a table of data to `require(main).setup(opts)` after sourcing the plugin. Default the module name to the basename without `.orbmux`, replacing hyphens with underscores. Override it with `main`. |

Normalize specs before any installation. Coalesce identical references, including a bare dependency and its configured top-level spec. Reject incompatible definitions, conflicting names, dependency cycles and unknown fields with the originating file and the chain of affected plugins. A disabled dependency blocks its dependents. Unrelated plugins remain available. No downloaded script can silently add another repository.

## The built-in manager

Press `:` in a dashboard list or a reader in navigation mode. Complete commands with Tab and run with Enter. Esc cancels. In a prompt, editor or name field, a colon stays ordinary text. The existing provider command `/plugins` still lists Codex plugins on the execution host. The new `:Plug` command always manages this client’s extensions.

```text
Plug   2 loaded   1 on demand   1 missing

  Install I    Update U    Sync S    Check C    Clean X    Restore R

  Missing
    alice/waiting.orbmux      Waiting                       i install
  On demand
    sam/review.orbmux         :Review                        b705f14
  Loaded
    kai/compact.orbmux        DashboardEnter                 83a5efe
    notes.orbmux              ~/src/notes.orbmux             local

  Enter details   d diff   ? help   q close
```

Use the existing chooser style, reverse video for selection and ordinary text for status. Keep the name and state visible in narrow panes and wrap details below the selection. Move with `j/k` or arrows. Enter expands the source, config location, revision, dependencies, trigger, load time and any error. Keep selection by plugin name as operations finish. `q` or Esc returns to the previous pane with its draft and scroll position intact.

Use [lazy.nvim’s familiar actions](https://lazy.folke.io/usage) and [key conventions](https://github.com/folke/lazy.nvim/blob/main/lua/lazy/view/config.lua). Uppercase applies to the eligible set, lowercase to the selected row when shown. Every action can also run as `:Plug <action> [name]`. The shell equivalent is `orbmux plug <action> [name]` for operations on disk. It works without a running orb or valid provider configuration.

| Keys | Action | Result |
|---|---|---|
| `I` / `i` | `install` | Install missing or explicitly changed declarations, using matching locked commits when present. Leave unchanged installations alone. |
| `C` / `c` | `check` | Fetch available revisions and preview changes. Leave the active code and lockfile alone. |
| `U` / `u` | `update` | Preview and apply new revisions for installed, tracking plugins. |
| `S` | `sync` | Review one combined install, update and clean plan. Show removals separately before confirmation. |
| `X` / `x` | `clean` | Remove unused managed installations and stale lock entries after confirmation. Never touch local directories. |
| `R` / `r` | `restore` | Fetch missing locked revisions and use them exactly. Report missing or mismatched entries. Never resolve a newer branch tip. |
| `L` | `log` | Show revision changes and failures, with the most recent first. |
| — | `reload` | Re-read config and local code in this client without fetching. |
| — | `health` | Explain bad specs, missing tooling, load failures and binding conflicts. |

Removing a spec and reloading unloads its registrations. Cleaning is a separate choice. Plug never rewrites user Lua. A new user opening `:Plug` with no specs sees the example line, their config path and the install action.

**Switching to a fork or a new pin.** A change of source, requested ref or source type under the same name appears as **Replacement pending**. `install` and `sync` show both versions for review, even for an explicitly changed fixed commit. Until accepted, keep the old snapshot on disk and suspend that plugin and its dependents in the reloaded client. Cancel leaves the lock untouched. Reverting the declaration and reloading makes the old version available again. Switching to `dir` releases the managed lock entry only after the user accepts the local checkout.

## What authors can build

Start with commands, event callbacks, prefix mappings and filtered thread panels. This lets a plugin add a useful view to an existing pane without implementing a terminal renderer. The same public view model should eventually serve the bundled dashboard, custom panels and a complete replacement dashboard, as proposed in the [product design](2026-11-27-orbmux-design.md#providers-and-plugins).

| API v1 | Contract |
|---|---|
| `orb.command(name, callback, { desc = ... })` | Register a named client command. Show it in completion and help. |
| `orb.keymap.set(lhs, rhs, { desc = ... })` | Bind a navigation-mode prefix chord to a command or callback. Resolve `<prefix>` from the effective terminal settings. |
| `orb.on(event, callback)` | Subscribe for this client’s lifetime. Begin with `DashboardEnter`, `ThreadEnter` and `ThreadStatusChanged`. |
| `orb.ui.threads({ title, filter })` | Open a live view in the invoking pane. Run the predicate on each visible active thread summary. Rust handles selection, layout, offline indicators and opening the reader. |
| `orb.api_version` | Integer major version. Keep documented fields and behavior compatible within a major version. |

Use the dashboard’s active workspace and host visibility rules. Give Lua a copy containing execution host, thread ID, session host and ID, display names, provider, a stable status such as `waiting_for_you`, pending request kind and online state. Exclude message bodies, question text, drafts and tokens. Preserve selection by execution host and thread ID. Recheck membership when opening. If the row disappeared or its host is offline, show the reason in the panel. Deduplicate rows by execution address.

**Workspace scope.** A panel sees only its invoking pane’s workspace. A plugin instance is shared across panes, so its events cover the union of threads visible in those panes. Tell the user this at install time. Workspaces are filters. A plugin can remember information it saw before a workspace switch. Never send summaries from a workspace the client has never exposed to the plugin, even if a raw host response includes them.

An event describes a change the client has observed. The first snapshot establishes the baseline. Emit one status change per observed transition per thread across panes. A plugin cannot rely on receiving every transition while a client is disconnected or closed. A background callback cannot steal focus. Opening a panel requires a user command or mapping.

### Loading and developing

1. Read the user’s `init.lua` under `${XDG_CONFIG_HOME:-~/.config}/orbmux`. Keep that root independent of the daemon’s `-c` file and the current checkout. Never discover config by walking up from the thread directory. An absent config leaves the current dashboard unchanged.
2. Register declared triggers before loading plugins. Load untriggered top-level plugins in declaration order, dependencies first. A dependency used only by another plugin waits for its parent. Source personal `plugin/*.lua` files in filename order after eager plugins. A plugin loads once per client, shared across its panes.
3. On activation, source the plugin’s `plugin/*.lua` in filename order. Resolve `require("waiting")` from `lua/waiting.lua` or `lua/waiting/init.lua` within the plugin and its declared libraries. Reject ambiguous imports. If `opts` is present, call the main module’s `setup` once. The one-file example needs no setup function.
4. Deliver the triggering command, key or event exactly once after registration succeeds. Reject a missing promised command with its plugin name. Keep built-in shortcuts, user mappings and first registered plugin bindings in that priority order. Report both owners of collisions. Recompute the `?` view from effective registrations, including deferred mappings.
5. On reload, a failed config evaluation preserves the last valid configuration. Once the declarations parse, unload removed, disabled and blocked plugins first. For the remaining plugins, stage fresh registrations and module caches per connected dependency group. Swap each successful group together. A local code error keeps that group’s previous working version with a diagnostic. Other groups can still reload. Return any closed plugin view to the built-in list.

Ship LuaLS annotations, a short author guide and the working waiting-panel example with the first release. Include an example of adding `lua/waiting/init.lua` and `opts` without changing the existing one-line install. Recommend a README with the command, options, dependency specs and supported API major.

## Where code runs

The Rust manager runs locally. Each interactive client hosts Lua independently. Attaching to a remote thread never installs or executes the plugin on that orb. The daemon, provider adapters, reviewer HTTP API and tmux Plugin Manager keep their current responsibilities.

Use [mlua](https://github.com/mlua-rs/mlua) with a bundled Lua 5.1 interpreter to match [Neovim’s Lua language target](https://neovim.io/doc/user/lua/#lua-compat). Keep Git work and Lua callbacks off the terminal input and draw loop. Give each plugin its own Lua state, bounded memory and execution budget. Deliver validated data and UI requests through Rust. Discard stale responses after a pane closes, changes workspace or reloads. A runaway callback must leave input and built-in recovery commands usable.

Start with the listed UI and event APIs. Display that access in the install review. Provide a limited standard library and a source-only module loader rooted in explicitly configured directories. Exclude raw file, process, network, debug and native-module access. A library imported into a plugin runs with the caller’s access. Never expose a raw API client, control credentials, prompt submission, approval or result acceptance. Treat third-party code as a trust decision. The design makes no claim of OS-level isolation.

| Source | When it runs |
|---|---|
| User `init.lua` and imports | Evaluate on startup, reload and manager actions that need declarations. Use a separate config interpreter with only data, local config imports and Plug declarations. It cannot load installed plugins or see thread data. |
| Personal `plugin/*.lua` | The user’s config directory is trusted for automatic loading. Apply the same restricted runtime as for published plugins. Tell users to review shared dotfiles before copying them here. |
| Explicit `dir` checkout | Ask once per canonical local path, explaining that edits run on reload. A changed path requires fresh consent. Never treat a managed snapshot as a development checkout. |
| Git plugin | Run only locally approved source and commit pairs. A shell preview evaluates declarations alone. An approved shell installation can check registration in a temporary runtime with no live client data. |

Constrain each loader to its own root and reject path and symlink escapes. Render plugin titles, help, Git metadata and diagnostics as bounded plain text with terminal control characters removed.

Any wider access would need a separate, named permission with a user-visible explanation and a local grant. A downloaded plugin, dependency, lockfile or project cannot grant itself access. Keep the first release usable without requesting any such permission.

## Sharing exact versions and recovering from mistakes

Follow the [lazy.nvim lockfile workflow](https://lazy.folke.io/usage/lockfile). The Lua declarations describe what the user wants. Generated `plug-lock.json` beside `init.lua` records a format version and each managed plugin’s name, normalized source, requested ref and full resolved commit, including dependencies. Sort entries for readable diffs. Exclude secrets, machine paths, local development directories and approvals. Users can commit the file with their dotfiles and run `orbmux plug restore` on another machine.

Store immutable Git snapshots under `${XDG_DATA_HOME:-~/.local/share}/orbmux/plug`, keyed by source and commit. Keep logs and local approvals under `${XDG_STATE_HOME:-~/.local/state}/orbmux/plug`. Apply the following rules.

- **Startup.** Use approved, available, matching locked revisions immediately. Offer to install missing declarations in the manager. Avoid network checks on a normal launch. Show unresolved plugins without blocking the dashboard. A changed source under an existing name requires a new review.
- **Review.** Fetch candidates to staging and show the exact source, old and new revisions, dependencies and removals. Offer the diff before confirmation. Approve only the reviewed revisions on this machine. A cloned lockfile can select revisions but cannot authorize running them. A noninteractive invocation requiring a new decision prints the pending plan and exits without applying it.
- **Apply.** Each confirmed disk operation is one transaction. A named operation includes its required dependencies. Serialize writes per config, recheck the config and lock after the preview, and abort a stale plan. Materialize the reviewed commits, verify the expected source and revision, check Lua syntax and validate eager registrations in isolation. A failure anywhere in that batch leaves the old lock intact. Offer to retry an unaffected plugin by name. Publish the new lockfile by atomic replacement before cleanup. A crash before publication can leave unused snapshots for a later clean.
- **Multiple clients.** Apply a successful change to the invoking client. Other clients keep their current registrations until reload or restart. Show when a newer lock is available. Protect snapshots in use by any client from cleaning, including deferred plugins. A shell operation changes disk state only.
- **Rollback.** Restore an earlier `plug-lock.json` from dotfiles and run `:Plug restore`. Keep the previous lock snapshot locally for users without version control and offer it from `:Plug log`. A lazy activation can still fail after install. Disable the failed activation, show the error and offer rollback. Never substitute a different commit when the requested one is unavailable.
- **Cleanup.** Restrict deletion to unreferenced managed snapshots under the store. Keep the previous recoverable set, active client references and explicit local directories. Reject path traversal and symlink escapes. Never execute repository hooks, build commands or downloaded code during a preview.
- **Recovery.** `orbmux --clean` skips user Lua and plugin activation for this client. Keep `:Plug` diagnostics accessible. A bad config cannot disable the built-in dashboard or the ability to quit.

## Delivery and release checks

| Milestone | What must work |
|---|---|
| 1. Local authoring | Run Alice’s unchanged file from personal config and a `dir` checkout. Reload twice, observe one command and one callback, then break the file and verify the previous command still works. Check a narrow split, remote offline row, workspace switch and duplicate display names. |
| 2. Sharing | Install the same file from Git using only the README line. Inspect it in `:Plug`, open `:Waiting` and return to an unsent draft. Type `:` in that draft and browse Codex `/plugins` separately. Confirm the daemon, tmux settings and remote host were untouched. |
| 3. Reproducibility | Move a branch between preview and apply. Verify the approved commit wins. Reproduce it from the lockfile on a second machine, reject an unavailable commit and recover from a failed update. Race two clients and clean while one still uses the old revision. |
| 4. Composition | Exercise imported specs, shared dependencies, cycles, trigger replay, key conflicts, help and disabled plugins. Test a stalled callback, invalid terminal control text and an attempt to access a hidden workspace. Verify `--clean` recovery. |

These four milestones make up the proposed first release. Leave a community index, executable build hooks, version-range resolution, provider installation, unattended daemon plugins and full dashboard replacement for subsequent designs. The builder can choose the internal Rust module layout, job scheduling, storage locking mechanism and numerical callback limits, subject to the checks above.
