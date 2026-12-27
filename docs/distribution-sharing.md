# Share an Orbmux setup or just one board

A distribution is a Git repository containing ordinary Orbmux configuration.
Give someone the repository to follow future updates, or give them a single
Lua file to maintain on their own. Both paths use Plug.

Run `orbmux plug distribution-guide` for this walkthrough. In a running
client, `:help sharing` opens the short version. Press `e` to see the board.
The names `alice/setup`, `team/kanban` and `bob/base` are fictional. Use the
local demo below or replace them with repositories you trust.

## Try both paths offline

With Orbmux, Git and a POSIX shell available, start in an empty directory.
Print the demo and read it before running it.

```sh
orbmux plug distribution-example demo > demo.sh
cat demo.sh
sh demo.sh board
sh demo.sh full
```

Each run creates a separate temporary profile and local Git repositories.
The board run needs only the library and board. The full run adds Alice's
configuration. Neither run needs credentials, a hosted repository or a live
agent. The script prints the location of the files so you can inspect them.

When asked to fetch a new source, verify the name before pressing `y`.
A fetch allows contact with that repository for this review. At the final
prompt, press `d` to read the code, then `y` to approve the exact revisions
or `n` to cancel. Compare the two reports from `orbmux plug explain kanban`.
Only the full setup should list Alice as a distribution.

## Prepare a repository as the author

Start in a new directory. Export both files from the installed binary.

```sh
git init -b main
mkdir -p lua/plugins
orbmux plug distribution-example init > init.lua
orbmux plug distribution-example board > lua/plugins/kanban.lua
```

The root imports the `lua/plugins/` directory. Each file returns a list.
Keep the board's dependencies, options and mappings together so the list
works when copied alone. The example expects a library providing
`require("helper")` and a board providing `require("kanban").setup(opts)`
that registers `:Kanban` and accepts a title.

Replace the fictional sources. Test the files as an Orbmux profile with
`orbmux plug install` and open the board. To recommend tested commits, copy
the resulting profile's `plug-lock.json` beside `init.lua`. Check the
canonical sources, refs and commits before staging that optional file.
Recipients get your tested commits. They choose their own tracking mode.

```sh
git add -- init.lua lua/plugins/kanban.lua
git diff --cached
git commit -m "Share the Kanban configuration"
```

Share only files you reviewed. Omit machine-specific `dir` paths, `dev`
watches, credentials, approvals, history, drafts, agent data and storage.
Check Lua options and Git URLs for private information. Include `plugin/`
scripts only when you intend recipients to run them after review. Keep any
routing script in the same repository as its attachment or connection
policy. The repository needs no manifest or build step.

## Install only the board

Use `orbmux plug health` to find your configuration directory. Copy the
author's `lua/plugins/kanban.lua` to the same relative path there. A fresh
profile discovers it automatically. If you already have `init.lua`, add
`{ import = "plugins" }` once to your existing `require("plug").setup` list.

Run `orbmux plug install` from a terminal. Review the library and board.
In a running client use `:Plug reload`, then `:Kanban` or your prefix
followed by `K`. Edit the title directly in the copied file. Plug updates
the declared repositories without contacting the author's distribution.

## Follow the whole setup

From a fresh profile, substitute your trusted source for the example.

```sh
orbmux plug install-distribution alice/setup
orbmux plug explain kanban
```

The shortcut creates a personal `init.lua` and an empty `lua/plugins/`
directory after approval. In an existing profile, keep your files and add
the distribution to your setup list. This example shows the complete list
for a profile with one distribution and personal imports.

```lua
require("plug").setup({
  { distribution = "alice/setup" },
  { import = "plugins" },
})
```

Run `:Plug install` to review additions. For a second distribution, add
another `distribution` entry. Personal declarations take precedence over
both. To change only the title, save this as `lua/plugins/mine.lua`.

```lua
return {
  { "team/kanban", opts = { title = "Personal board" } },
}
```

Run `:Plug reload`, then `:Plug explain kanban`. Look for
`opts.title` from `personal/lua/plugins/mine.lua`. The library and mapping
still come from Alice. For complete ownership, replace this entry with
the author's full board declaration and add `inherit = false` inside it.
Keep the dependency and mapping you want. To disable the board instead,
replace the file with `return { { "team/kanban", enabled = false } }`.

If another distribution supplies `other/kanban`, `:Plug explain kanban`
shows the conflict. Choose one source in your **personal** entry, for
example `return { { "team/kanban", resolve = true } }`. For competing
versions also specify one `branch`, `tag` or full `commit`. Correct any
incompatible dependency requirements and review `:Plug sync`. See
`:help resolution`. Keep one declaration per name in your own root.

## Review changes and recover

- `:Plug check` previews changes after your overrides. Use `d` to see
  upstream code, or `orbmux plug check --diff` in the shell.
- `:Plug update` reviews tracking revisions. Use `:Plug sync` for new
  installations and removals. If the last declaration disappears, copy
  it into your profile before confirming to keep the board.
- `:Plug update kanban` follows the board's own branch independently.
  `:Plug follow kanban` reviews returning to the distribution's tested
  revision, which may be older. With no recommendation it resumes the
  declared ref. Change a pin, tag or fixed commit in Lua first.
- To reproduce the setup elsewhere, copy your personal Lua and matching
  lock. Run `orbmux plug restore` and review fresh local approvals. Plug
  needs Git for missing objects and uses only the exact locked revisions.
- To undo a change, review `:Plug rollback`. It restores the previous
  complete selection against today's personal files and grants. Resolve
  any reported mismatch first. A rejected review leaves your files intact.

After a shell change, reload each open client when ready. If a replacement
cannot draw, check `:Plug explain kanban` and `:Plug health`. A clean start
with `orbmux --clean` skips user Lua. For editor completion, save
`orbmux plug types plug` output in your LuaLS library outside the profile.
