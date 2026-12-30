# Daily · v0.0.1 release candidate

Daily is a Lua workspace for one operator. Start at a project dashboard, find a thread by typing a few letters, or browse live agent cards. A tmux switch and desktop alerts are optional. Orbmux owns the reader, composer, private drafts and confirmations.

## Try it without changing your setup

Use Git, Python 3.11+ and the tested Orbmux binary on your PATH. Run the commands here from the directory containing `release.py`. The tested host is Orbmux 0.1.0 at `ca4b385dbb4a45f1cbbdf364f688387f6cdcef61`. It includes a fix for a selected search result disappearing during refresh.

```sh
python3 release.py demo
```

Review the local sources before approving the fetches. Press `d` for the diff, then `y` to confirm or `n` to cancel. The demo uses a temporary home, a loopback daemon and a scripted worker. Run `:Find`, type `Cnry` and press Enter to inspect the sample approval. Press Backspace to return, Esc to close search and `:Kanban` to see the board. Press `q` on the board and again on the dashboard to quit. The temporary profile and its drafts disappear on exit.

## Install into your profile

Use your own [configured Orbmux host](https://github.com/orbmux/orbmux#run-a-thread-with-codex) for real work. Check `orbmux plug health` for your configuration directory. The four Git source names in this candidate are reserved for local testing. They have not been published. The helper routes Plug to the included copies for one command and blocks unrelated network fetches. Keep the kit for future restores.

**Fresh Plug profile** — Run the shortcut below. Review the distribution, its three plugins and the revisions in [plug-lock.json](plug-lock.json). Only an approved install creates your personal `init.lua` and `lua/plugins/`. Later launches use the installed copies offline.

```sh
python3 release.py plug install-distribution orbmux/daily.orbmux
orbmux
```

**Existing profile** — Keep your files. Add the distribution and a single personal import to the list in your `init.lua`. A minimal list looks like this.

```lua
local plug = require("plug")
plug.setup({
  { distribution = "orbmux/daily.orbmux" },
  { import = "plugins" },
})
```

Run `python3 release.py plug install` and review the plan. Then run `:Plug reload` in an open client. To pin the distribution, add `commit = "FULL_COMMIT_ID"` inside the distribution entry using the exact reviewed revision. A tracking entry can receive reviewed changes. If you have other uncached sources, install those separately with your normal Git settings first.

**Just one plugin** — Copy [lua/plugins/kanban.lua](lua/plugins/kanban.lua) into your personal `lua/plugins/` and use the same local install command. A fresh profile discovers it automatically. An existing setup needs the personal import above. The copied declaration works independently. [Home](home.orbmux/README.md), [Find](find.orbmux/README.md) and [Kanban](kanban.orbmux/README.md) also document local directory installs.

## Use the keyboard

| From | Default controls |
| --- | --- |
| Empty dashboard | `W` creates a workspace, `s` creates a session, `J` selects the first session on this page and `n` starts a prompt. F2 chooses the provider. Esc cancels, F5 parks a draft and Enter in the composer sends. |
| Dashboard | `j/k` move, `o` opens a thread or selects a session, `[` and `]` page. Waiting requests come first. `g` toggles the current project filter when available. `w` opens the workspace chooser. Choose **All sessions** there to widen a scoped pane. |
| Dashboard or reader navigation | `:Find` or prefix then `F` searches visible active threads. `:Kanban` or prefix then `K` opens the board. Standalone prefix is Ctrl+B. Use `:Commands` and `:help bindings` for active controls. |
| Find | Type a public name, workspace, session, provider or address. ↑/↓ or Ctrl+P/N select, Enter reads and Esc exits. If a selected thread disappears, move or edit the query before opening another result. |
| Kanban | `h/l` change lanes, `j/k` move, `/` filters and Enter reads. Lanes stack below 100 columns. Narrow the filter if more than 60 cards match. `q` closes the board. |
| Reader | Backspace in navigation mode returns to the previous view. `i` composes a reply. Ctrl+G uses your existing editor. Closing a view keeps your draft in a normal profile. `:Drafts` lists drafts and `:DraftDiscard` asks before erasing one across views. |

Opening a waiting thread leaves the request pending. For optional message matching, open `:Find` once, close it and review `:Plug previews find`. With consent, bounded tails of the last eligible user and agent messages become searchable. The preview identifies the matching field without copying that text. Use `:Plug revoke find` and `:Plug reload` to remove access. Unsent drafts stay private.

## Make it yours

Personal Lua wins through updates. For example, after `plug.setup` remap compose to `b`, change the title color, keep the built-in reader and put Kanban below the current pane.

```lua
plug.style({ dashboard = {
  keys = { b = "n", n = false },
  highlights = { Title = "fg=colour196,bold" },
} })
plug.reader("bundled")
plug.place({ kanban = "split" })
```

Use `plug.dashboard("bundled")` for the original home, or select a registered replacement with `plug.dashboard({ plugin = "mine", view = "home" })`. To disable the board, save this as personal `lua/plugins/board.lua`.

```lua
return { { "orbmux/kanban.orbmux", name = "kanban", enabled = false } }
```

Run `:Plug reload` and check `:help bindings` and `:Plug explain kanban`. The dashboard labels show defaults. If a key is reserved, correct your file and reload again. Use `NO_COLOR=1 orbmux` for plain text and `orbmux --clean` to recover with the bundled client.

## Optional Wayland alerts and tmux

Start your desktop notification service and install `notify-send`. Choose a thread from `orbmux list`. This example uses `jq` and a private grant file. Replace `devbox/default` with the exact address you want to watch.

```sh
config="${XDG_CONFIG_HOME:-$HOME/.config}/orbmux/orb.json"
thread=devbox/default
listen=$(jq -er .listen "$config") &&
  grant=$(mktemp "$HOME/.orbmux-attention.XXXXXXXX") &&
  orbmux integration grant attention --scope "thread:$thread" \
    --preset custom --allow events.subscribe > "$grant" &&
  python3 notify_waiting.py --address "$listen" --grant-file "$grant" --dry-run
```

Stop with Ctrl+C. For real alerts, repeat the last Python command without `--dry-run` using the same grant. The address and fixed wording can appear on the lock screen. Titles and messages stay out of notifications. Revoke with `orbmux integration revoke attention` and delete the private grant file when done.

An alert leaves focus alone. Switch manually, using prefix then `a` with the optional Orbmux tmux plugin. [The attachment script](plugin/daily-attach.lua) shows the dashboard for waiting work and otherwise resumes when possible. Choose a completed result manually. Use `:Tab resume` in the same client to return to a suspended view. Press prefix then `a` again to return to your original tmux pane.

## Updates and verification

For this unpublished candidate use `python3 release.py plug check`, `python3 release.py plug update` or `python3 release.py plug restore` from the appropriate kit. Regular remote fetch commands use the declared GitHub names. Review changes before accepting. A declined update keeps your selection. Use `:Plug rollback` to review recovery of the previous selection against your current personal Lua.

To reproduce the release, use an unused destination with `python3 release.py build /tmp/daily-sources`. This exports four independent Git repositories and prints the distribution commit. If you edit a plugin, review its changes and regenerate the lock with `python3 release.py lock > plug-lock.json`. Exporting never pushes or tags a repository.

Run the same checks as CI on Linux with tmux, Bash and the tmux entry and its adjacent runtime scripts from the tested host.

```sh
python3 tests/verify.py --tmux-plugin /path/to/host/orbmux.tmux
```

The check repeats twice with new homes, Git sources, synthetic agents and a fake notification sink. It compares revisions, exercises real terminal input at 50 and 120 columns, and checks grant revocation, editor failure, draft recovery, update and rollback. It needs no personal credentials or desktop session.
