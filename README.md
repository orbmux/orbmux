<p align="center">
  <img src="assets/logo-badge.png" alt="Orbmux Parallax logo" width="128" height="128">
</p>

# Orbmux

Orbmux pairs coding-agent threads on different machines. An **orb** owns a thread and runs its agent in a local workspace. A paired agent can ask a question, receive findings from the other machine, and use them in its next turn. **Autopilot** lets the owning orb start that next turn on a schedule toward a goal you set.

This repository builds two independent binaries. **`orbmux`** runs the terminal, CLI, tmux integration and personal Lua plugins on your master machine. **`orbmuxd`** runs providers, schedules work and connects execution hosts. Thread lifecycle and review state live in [orbmux-core](https://github.com/orbmux/orbmux-core).

## Control several machines from one terminal

Point `orbmux` at one root daemon. The root lists its descendants and forwards your commands to the machine that owns each thread. The master can run just the terminal. Closing it leaves the agents running.

[Set up a terminal-only master, SSH forwarding and daemon plugins](docs/terminal-daemon.md)

For a first run with both processes on one machine, build both binaries and start the daemon in its own shell.

```sh
cargo build --locked --release
target/release/orbmuxd init --host desk
target/release/orbmuxd check
target/release/orbmuxd profile "${XDG_CONFIG_HOME:-$HOME/.config}/orbmux/connection.json"
target/release/orbmuxd serve
```

In another shell run `target/release/orbmux hosts`, then `target/release/orbmux`. The generated daemon configuration uses Codex, which must be available on the execution host to run a turn. Both `init` and `profile` refuse to overwrite existing files.

## Attach to Orbmux

Run `orbmux` to use your default connection or `orbmux --connect /path/to/desk.json` for another root. A connection profile only attaches to a running daemon. Your themes, hotkeys and client plugins still come from your local `orbmux/init.lua`.

Orbmux opens on **Active sessions**. It highlights the last session you opened if it’s still active. Press `Enter` or a session’s bracketed digit to see its threads. Press `Esc` to return to sessions.

From **Active sessions**, press `Esc` to see active threads across all sessions, or `Tab` to see archived sessions. From the all-threads list, press `s` to return to sessions.

To create a session, press `n` in **Active sessions**, type a name, and press `Enter`. The new session opens with no threads. Press `n` there to start its first thread. Each session keeps its identity across renames and daemon restarts.

Type `/cd ~/projects/my app` once in the new-thread composer or an idle thread. Orbmux remembers the directory for new threads in that session on the same machine. Later `/cd` commands change only the current thread. To edit the default, select the session in **Active sessions** and press `F2`. Press `Enter` to save, `Ctrl+U` then `Enter` to reset, or `Esc` to cancel.

Press a bracketed digit to open that row immediately. For example, `2` opens session `[2]`, and pressing `1` there opens its thread `[1]`. In a thread reader, `prefix` then a digit switches threads using the numbers from the thread list. The standalone prefix is `Ctrl+b`. Numbering starts at `0` or at your tmux session’s `base-index`. Use the arrows and `Enter` for rows beyond `9`.

In a reader, press the prefix by itself to see the current session’s threads with your thread highlighted. Press a displayed digit, or use the arrows and `Enter`, to open a thread. Your unsent reply stays with its thread.

Press `o` in the reader to expand all action groups in the thread, including new ones as they arrive. Press `o` again to collapse them. Use `Shift+O` to toggle a single group, starting from the top of the pane.

To jump to a question or approval, type **`:NextWaiting`** and press Enter in a dashboard list or a reader in navigation mode. From a list, it opens the first waiting thread in this pane’s workspace. From a reader, it continues in dashboard order and wraps once, skipping the current thread. It skips archived threads, archived sessions and offline hosts. If nothing else needs you, the view stays open. The command works with `--clean` and never answers a request.

Run **[`:Commands`](docs/plugins.md#find-a-command)** to search built-in and Lua commands by name or description. Type `wait` to find `:NextWaiting` and, if installed, `:Waiting`. Use ↑/↓ or Ctrl-P/Ctrl-N to select, Enter to run and Esc to go back.

Press `prefix ,` to rename the open thread or the highlighted thread in a list. Edit the existing name, or press `Ctrl+u` to clear it. Press `Enter` to save or `Esc` to cancel.

Run **`:ThreadNew`** or press **`prefix c`** to open the composer in the current session. Opening it creates no thread and sends no prompt. Press **Esc** to return to the list or reader. The built-in command works with `--clean`. Lua commands and mappings can open the same composer with [`orb.thread.compose()`](docs/plugins.md#open-the-thread-composer).

Leave the empty composer or a thread awaiting its first prompt focused for **10 seconds** to see Orbit. The faded logo opens into a ringed planet and a moon keeps circling it. Typing hides the animation immediately. Clearing the prompt starts a fresh wait. The artwork needs 30 free columns and 11 free rows above the prompt. Set `NO_COLOR` to hide it along with other color styling.

In the composer or a parked draft, press **F2** to choose a provider. Use **Tab** to enter a model ID, or leave it blank to use that agent’s default. **Enter** saves the settings. In the composer, **Enter** sends the prompt and **F5** saves a draft. With multiple execution hosts, choose and confirm a host before either action takes effect. The draft keeps its selection when you reopen it, including in a tmux thread tab. [Supported providers](#choose-the-agent-for-a-thread)

**Existing local installs.** In the absence of `orbmux/connection.json`, the terminal still reads `${XDG_CONFIG_HOME:-$HOME/.config}/orbmux/orb.json`. With both binaries installed side by side the first local dashboard starts `orbmuxd`. Use `orbmux -c /path/to/orb.json` to select this mode explicitly. The legacy `start` and `serve` commands launch the sibling daemon in the background or foreground. Background startup writes to `orb.log` beside the config. [Local orb configuration](#run-a-thread-with-codex)

The [Wayland watcher](docs/public-protocol.md#get-wayland-notifications) alerts once when an online thread needs you. It leaves focus in your current terminal. The [editor example](docs/public-protocol.md#pipe-an-editor-selection-into-a-draft) pipes selected text into a private draft from Vim, Neovim, Emacs or another editor.

With the dashboard closed, a notification service can [find waiting threads in one workspace](docs/public-protocol.md#grant-access-to-one-workspace) and [follow changes](docs/public-protocol.md#follow-thread-events) with a read-only v1 grant. Try `orbmux events subscribe --snapshot` on the local orb. Editors can [prepare a private draft from stdin](docs/public-protocol.md#compose-from-stdin) with a separate grant. Issue a dedicated token with `orbmux integration grant` and remove access with `orbmux integration revoke`. Keep `orb.json` and its operator token private.

To [share a thread across editors](docs/public-protocol.md#bind-a-checkout-to-a-thread), run `orbmux bindings set --project . --thread HOST/ID` in a Git checkout. Check the target with `orbmux bindings resolve --project .` before using `orbmux conversation --project .`. An editor can pin a different thread for one buffer. Linked worktrees have independent bindings.

With a [public mesh](docs/public-protocol.md#connect-two-orbs), run `orbmux routes --host devbox` to see which path your local orb selected, then `orbmux conversation --thread devbox/main` to read through that path. Several paths to the same thread still produce one row in `orbmux threads list`. To connect directly through a configured loopback endpoint, use a [pinned profile](docs/public-protocol.md#connect-directly-with-a-profile). The dashboard and `orbmux hosts` continue to use the [operator host tree](#place-a-thread-on-a-descendant).

To [retry a prompt safely](docs/public-protocol.md#retry-a-prompt-safely), supply `--operation-id UUID` on the first `compose` or `submit` and keep that ID with the exact input. If a relay loses the reply, the local orb can recover the receipt through one other authorized path without starting a second turn.

To [queue work while offline](docs/public-protocol.md#queue-work-while-offline), use `orbmux queue add` for a remote thread your orb has already seen. By default, the local orb holds the submission until you run `orbmux queue release`, even if the destination reconnects. Failed submissions never enter the queue automatically.

### Back up or upgrade an orb

Let active turns finish and stop the daemon before copying its configuration directory. Keep `state.json` and `state.wal` (when present) together. The snapshot contains the catalog. The journal holds recent streamed output, provider readings and teammate reports until the next snapshot. The daemon replays it on startup before recovering interrupted turns.

If you include `private-drafts/` in a backup, close clients first and protect the backup like the original. It can contain unsent text or copies of drafts you later discarded.

Restoring an old `integrations.json` can reactivate revoked grants. Before restarting, review `orbmux integration list` and the restored workspace memberships, then revoke any unwanted grants.

The first startup upgrades older catalogs to **version 13** and replays journal entries from versions 10 through 12. Earlier binaries cannot read version 13. Keep a private backup from before the upgrade for rollback. Protect snapshots and backups because they can contain queued prompt text even after the live queue has cleared it. After restoring a backup, check each checkout's saved target with `orbmux bindings resolve --project .` before submitting work.

**Restoring an old snapshot can bring back pending work** that you later cancelled or delivered. It also loses prompt operation records created since the backup. Before restarting a restored orb, set `offline.default` to `review` and remove any `auto` overrides in `offline.hosts`. Run `orbmux queue list` on the origin and check the execution threads before releasing or resubmitting work. To see the latest state of a running orb, use `orbmux status`.

## Split the Orbmux view

Press the prefix (standalone default `Ctrl+b`), release it, then press a key below. From a reader, the new pane opens the current session’s thread list. Choose another thread there or use `prefix c` to compose one. You can split any pane again.

| After the prefix | Action |
| --- | --- |
| `%` | Open a pane on the right |
| `"` | Open a pane below |
| Arrow key | Focus a neighboring pane |
| `o` | Cycle through panes |
| `z` | Zoom the focused pane or restore the layout |
| `x` then `y` | Close the focused pane and keep its [private drafts](#recover-a-private-draft) |

Each pane keeps its own selection, caret and scroll position. Two panes editing the same reply share the text and undo history. Closing a pane leaves its threads running. The last pane stays open. If the terminal shrinks too far, Orbmux shows just the focused pane until the layout fits again.

The layout belongs to this client and survives switching to tmux and back. Dedicated tmux thread tabs use tmux’s own pane commands.

### Switch client tabs

Run `:Tab new review` to open a second layout inside Orbmux. Use `:Tab prev` to return to your original selection and `:Tab next` to switch back. Each tab keeps its own splits, filters and zoom. Closing a tab with `:Tab close` and `y` leaves agents running and tmux windows unchanged. See [Switch client tabs](docs/plugins.md#switch-client-tabs) or run `:help tabs` for prefix mappings.

## Customize your client

Run `orbmux plug init` to create [a starter configuration](examples/starter) in `~/.config/orbmux` or your XDG config directory. It adds missing files and preserves existing ones. Edit `lua/config/options.lua` for the interface, `keymaps.lua` for shortcuts and `autocmds.lua` for event handlers. The starter loads plugin declarations from `lua/plugins/` through `lua/config/lazy.lua`.

Run `:Plug reload` to apply changes. See [Organize your dotfiles](docs/plugins.md#organize-your-dotfiles) or `:help config` for examples and how to keep your existing `init.lua`.

## Add a client command with Plug

Run [`:help`](docs/plugins.md#find-help-offline) to search the plugin API offline. Try `:help statusline` or `:help literal search`, press `e` to read the bundled example and Esc to return to your draft. Help works with `orbmux --clean`.

Run [`orbmux plug guide`](docs/plugin-authoring.md) to read the offline walkthrough. Start with `orbmux plug new my-board`, edit the board in the playground and replay an agent question. Use [`:checkhealth`](docs/plugins.md#check-plugin-health) to check command owners, approvals and available tools. The [Preferences example](docs/plugins.md#save-local-preferences) shows how to save a setting and follow changes from a second client. The [shared board example](docs/plugins.md#try-the-board) shows how to grant access to one workspace, follow edits from a second client and [keep edits during a disconnect](docs/plugins.md#edit-shared-records-offline). The [merge example](docs/plugins.md#compare-a-three-way-merge-with-manual-review) compares a Lua resolver with manual review of the same competing edits.

Run [`:Inspect`](docs/plugins.md#trace-a-key-to-its-lua-registration) to find which Lua callback handles a key in the focused window. Enter opens a verified local source in your editor. Use [`:Messages level=warn`](docs/plugins.md#filter-logs-and-failures) to read warnings in this client.

Try [`:lua =orb.api_version`](docs/plugins.md#try-lua-in-the-client) for a quick result. Open `:Lua` to edit with Vim keys. Press Enter to run a line or Visual selection, then `q` to return to your draft. See `:help console` for a bundled example.

Use [`:Lua NAME`](docs/plugins.md#debug-a-live-plugin) to inspect or edit values that an approved local development plugin exposes with `orb.dev.expose`. Try the [Counter](examples/debug.orbmux/plugin/debug.lua) in the playground and reload it to undo a live edit.

From the checkout, run `orbmux plug playground examples/kanban.orbmux --command Kanban` to [try the board with synthetic threads](docs/plugins.md#open-a-plugin-in-the-terminal-playground). Save a Lua edit to refresh the board, or [replay a question and a reconnect](docs/plugins.md#replay-a-question-and-a-reconnect) in the terminal and CI. Ctrl+C exits. In a live client, [`:Plug dev NAME`](docs/plugins.md#watch-a-local-plugin) watches an approved local plugin until you stop the watch or exit.

Copy [waiting.lua](examples/waiting.orbmux/plugin/waiting.lua) to `~/.config/orbmux/plugin/waiting.lua`. In a dashboard list or reader in navigation mode, run `:Plug reload` and then `:Waiting` to see which threads need your input. Personal scripts run automatically, so review them before copying.

For a [scratchpad](docs/plugins.md#edit-a-scratchpad), copy [scratch.lua](examples/scratch.orbmux/plugin/scratch.lua) to `~/.config/orbmux/plugin/scratch.lua`, run `:Plug reload` and type `:Scratch`. Press `i` to write, Esc then `t` to toggle a task and `q` to close. Use `:Plug buffers` to reopen notes until this client exits.

For notes with live agent counts, copy [worklog.lua](examples/worklog.orbmux/plugin/worklog.lua) to `~/.config/orbmux/plugin/worklog.lua`, run `:Plug reload` and type `:Worklog`. The [canvas](docs/plugins.md#draw-around-a-buffer) moves the counts from a column beside your notes into the heading as you narrow the pane. Press `!` in Normal mode to flag a line.

For a [read-only agent board](docs/plugins.md#read-the-agent-board), copy [board.lua](examples/board.orbmux/plugin/board.lua) to `~/.config/orbmux/plugin/board.lua`, run `:Plug reload` and type `:AgentBoard`. The board shows live counts for eight thread states. Press `q` to close.

To try [selectable rows and cards](docs/plugins.md#select-rows-and-cards), copy [regions.lua](examples/regions.orbmux/plugin/regions.lua) to `~/.config/orbmux/plugin/regions.lua`, run `:Plug reload` and type `:Steps`. The script defines how `j` and `k` move. Orbmux keeps the selected item in view. See `:help regions` for the API.

Try the [Kanban board](docs/plugins.md#navigate-the-kanban-board) with `python3 examples/dashboard_demo.py --kanban` from the checkout. Run `:Kanban`, move between groups with `h/l`, select a card with `j/k` and filter with `/`. Press Enter to open a thread and Backspace in reader navigation mode to return. The demo uses a temporary copy of [kanban.lua](examples/kanban.orbmux/plugin/kanban.lua).

The [default Lua dashboard](src/plugins/bundled/dashboard.lua) ships inside Orbmux. Run `:help bundled-dashboard` and press `e` to read it offline, or use `orbmux plug source dashboard` in a shell to [make your own copy](docs/plugins.md#customize-the-bundled-dashboard). Replacing the dashboard keeps your reader and composer unchanged.

[Customize the conversation reader](docs/plugins.md#customize-the-conversation-reader) independently with `orbmux plug source reader`. The [bundled Lua reader](src/plugins/bundled/reader.lua) displays live replies without transcript access. Use `:help orb.ui.reader` for layout options and text permissions.

[Customize the prompt composer](docs/plugins.md#customize-the-prompt-composer) with `orbmux plug source composer`. The [bundled composer](src/plugins/bundled/composer.lua) uses ordinary typing. A replacement can opt into native Vim editing and arrange controls around the private editor. Ctrl+G still opens your external editor for review.

[Customize a view](docs/plugins.md#customize-a-view) in `init.lua` with `plug.style`. The [example](examples/interface-style/init.lua) changes dashboard colors, shows how many threads need your input and maps `b` to start a thread. Run `:Plug reload` and inspect the active keys with `:help bindings`.

[Replace all three roles](docs/plugins.md#replace-all-three-roles) in a temporary profile. Start with the dashboard, then add a reader that follows your selection and a composer with compact controls. Open `:help interfaces` for the [configuration](examples/interfaces/init.lua) and the [personal script](examples/interfaces/plugin/route.lua) that returns you to the dashboard when a thread needs attention.

To [try a different dashboard](docs/plugins.md#start-in-a-lua-dashboard), run `python3 examples/dashboard_demo.py --dashboard`. The demo selects [dashboard.lua](examples/dashboard.orbmux/plugin/dashboard.lua) in a temporary profile. Filter with `/`, move with `j/k`, open with Enter and press Backspace in reader navigation mode to return to the same selection.

To [manage sessions from a Lua dashboard](docs/plugins.md#manage-sessions-from-a-lua-dashboard), try [actions.lua](examples/dashboard-actions.orbmux/plugin/actions.lua). Press `s` to name an empty session, select it with `j/k` and press `n` to compose. Orbmux keeps names, prompts and confirmations in its own forms.

Try [three windows in one tmux pane](docs/plugins.md#arrange-windows) with `python3 examples/dashboard_demo.py --layout`. Press your prefix then `H`, `L` or `J` for threads, notes or activity. Use `:Window zoom` to zoom and restore, and `:help windows` for the layout configuration.

Try [connecting independent plugins](docs/plugins.md#connect-plugin-views) with `python3 examples/dashboard_demo.py --connections`. Move with `j/k` to preview a thread and its session. Press Enter to open the reader beside the list and Backspace in navigation mode to return. Your [personal script](examples/connections/plugin/links.lua) chooses which windows follow the selection.

The [live thread example](docs/plugins.md#open-a-thread-from-a-region) binds each row to a thread in your workspace. Press Enter to open the reader and Backspace in navigation mode to return to the same selection.

[Filterable views](docs/plugins.md#filter-a-live-view) use `/` to search in place. Press Enter to apply or Esc to cancel. Trusted plugins can search [optional conversation excerpts](docs/plugins.md#allow-conversation-excerpts) with your permission. Unsent drafts stay private.

Use [placement rules](docs/plugins.md#choose-where-a-plugin-opens) in `~/.config/orbmux/init.lua` to open Scratch in a popup or the board in a split beside a conversation. Run `:help placement` and press `e` for the example.

For a direct jump to the next submitted result, [review.lua](examples/review.orbmux/plugin/review.lua) defines `:NextReview` and `<prefix>R` using [`orb.thread.next`](docs/plugins.md#jump-to-the-next-thread). Opening a result leaves it pending.

To plan a developer and reviewer pair, copy [team.lua](examples/team.orbmux/plugin/team.lua) to `~/.config/orbmux/plugin/team.lua`, run `:Plug reload` and type [`:Team`](docs/plugins.md#preview-a-team). Review the session, hosts, providers and proposed work, then press Esc. The preview creates no threads, pairs or turns.

To see how many agents are working or waiting while you read, copy [statusline.lua](examples/statusline.orbmux/plugin/statusline.lua) to `~/.config/orbmux/plugin/statusline.lua` and run `:Plug reload`. Each pane counts online threads in its own workspace. [Customize the status line](docs/plugins.md#show-counts-while-reading) with a Lua function.

[Test a plugin with sample data](docs/plugins.md#test-a-local-plugin-without-a-daemon) from the checkout, even without a running orb.

```sh
orbmux plug test examples/finder.orbmux --fixture examples/fixtures/pane.json --command Find
```

[Try three plugins in a temporary config](docs/plugins.md#try-three-plugins-in-a-temporary-config) to search threads, inspect live counts and preview a team. For your own plugin, [enable Lua completion in Neovim](docs/plugins.md#completion-in-neovim) and [debug callbacks with `:Plug health`](docs/plugins.md#debug-a-callback).

To share `:Waiting`, publish the same `plugin/waiting.lua` in a Git repository. Users add one line to `~/.config/orbmux/init.lua`, replacing the example repository with yours.

```lua
require("plug").setup({ "alice/waiting.orbmux" })
```

Run `:Plug install` and review the source, commit and plugin access before confirming. `:Plug` manages local client extensions. In a Codex prompt, `/plugins` still browses the execution host’s plugins. Use `orbmux --clean` to open the recovery dashboard without running any Lua. See [Writing and managing plugins](docs/plugins.md) for configuration, Lua APIs and recovery.

## Use Orbmux with the tmux Plugin Manager

Add this line above the TPM `run` line in your tmux configuration.

```tmux
set -g @plugin 'orbmux/orbmux'
```

To install from your working tree, link it into TPM’s plugins directory before installing. For example, run this from the checkout if your tmux config is under `~/.config/tmux`.

```sh
ln -s "$PWD" ~/.config/tmux/plugins/orbmux
```

Reload your tmux config and press your prefix, then `I` (capital i).

The plugin builds the client with Cargo. It requires Rust 1.89+ and tmux with `detach-client -E` support. Set `@orbmux-bin` to use a prebuilt binary or `@orbmux-config` to select another config.

1. In tmux, press **`prefix a`**. The terminal switches to the standalone Orbmux client. Tmux keeps its sessions, windows and panes.
2. In Orbmux, press `Enter` to open a session, then select a thread and press `Enter` to read it. Press `i` to reply, `prefix c` to compose a new thread, `prefix s` to browse sessions, or `prefix w` to choose a workspace.
3. Use **`prefix a`** to return to the tmux pane you left. By default, switching back to Orbmux restores that terminal’s reader, scroll position and unsent text.

To see the dashboard when an agent needs you, use the [two-file attachment example](docs/plugins.md#choose-what-opens-on-attachment) or run `:help attach`. A notification leaves you in tmux until you press `prefix a`. From the dashboard, `:Tab resume` brings back your suspended draft.

Use ↑/↓ or `Page Up`/`Page Down` to scroll a thread. While scrolled up, press `Esc` to jump to the bottom and follow new output. At the bottom, `Esc` interrupts a running turn and keeps its partial reply. An open composer or menu handles `Esc` first.

In the dashboard reader, `Backspace` returns to the list from any scroll position. Once the turn ends, `Esc` at the bottom also returns to the list.

**Esc now closes the composer and keeps the draft.** Press `i` in the same thread to continue. Use [`:Drafts`](#recover-a-private-draft) for a new prompt that has no thread yet. To erase a draft, close the composer and run `:DraftDiscard` from its reader. Confirm with `y` or cancel with `n`.

When the reader shows **Turn finished**, press `i` or `Enter` to reply, type your message, then press `Enter` to send it in the same thread. This also works when the agent asks a question in its final message.

When Codex asks a question, the dashboard shows **Waiting for you** and a preview. Open the thread to see the question and its suggested answers. The arrow marks the question your reply will answer. If several asynchronous questions are open, the reader selects the newest one. Press `Tab` to switch questions before typing.

Use `j`/`k` or `↓`/`↑` to highlight a suggested answer and press `Enter` to confirm. To type a reply, press `i` or choose **Write your own…**, then press `Enter`. While typing, `Esc` keeps your draft and returns to the choices. If there are no suggestions, `Enter` opens the editor. When Codex groups several questions in one request, Orbmux sends the answers together after you confirm the last one.

Your draft stays with the selected question even if another arrives. Codex can keep working while you answer an asynchronous question. If the turn finishes first, the question stays in the transcript and you can reply with a follow-up.

**Type `@` to find a file** in a local prompt, reply or answer. Start a word with `@` and type a few letters in order. For example, `@smrs` can match `src/main.rs`. Use ↑/↓ to choose, then press `Tab` or `Enter` to insert `@src/main.rs` and keep writing. Paths with spaces appear as `@"design notes.md"`. Press `Esc` to keep what you typed and close the picker.

After a space, move the cursor back into the `@` reference to search again. The letters before the cursor filter the list. Choosing a match replaces the whole reference.

Search starts in the thread’s working directory or the directory shown for a new prompt. It skips hidden files, symlinks and ignored paths. Only the path goes into your draft. Search stays local and shows up to 100 matches, with a partial results notice if the index reaches 100,000 files or 16 MiB of paths.

**Press `Ctrl+G` to edit a prompt, reply or answer in `$EDITOR`.** It opens with your current draft. For a reply, the previous agent message and any question you’re answering appear above a divider. Save and close the editor to review your draft in Orbmux, then press `Enter` to send or `F5` to park it.

Orbmux checks `$EDITOR` and then `$VISUAL` in the client environment. If both are unset or blank, the plugin checks the same variables in tmux. With no configured editor, Orbmux tries `vi`, `vim`, `nvim`, and `nano` in order. Editor commands can include arguments such as `code --wait`. [Troubleshoot Ctrl+G](#ctrlg-opens-the-wrong-editor-or-cannot-find-vi).

Orbmux takes the prefix, new-window shortcut, current-window style and active-pane border style from the tmux session where you switch. Set `@orbmux-key` to remap the switch, `@orbmux-new-window-key` for new threads, `@orbmux-workspace-key` for workspaces, and `@orbmux-reply-key` for replies. Set options before TPM loads. For example, prefix `C-a` and switch key `F2` give you `Ctrl+a F2` in both views. Press `?` in Orbmux for the active keys. Set `@orbmux-view` to `shell` for an Orbmux command shell on the terminal.

If detaching would destroy the source session through `destroy-unattached` or stop the server through `exit-unattached`, the switch keeps the client in tmux and reports the setting.

### Optional thread tabs in tmux

Add `set -g @orbmux-thread-key T` to your tmux configuration before TPM loads to enable `prefix T`. Press a session’s displayed digit or select it with the arrows and `Enter`, then confirm the machine that will run its thread. The reader opens in a window in your current tmux session. Use `prefix` and the tmux window number to return to that tab, or `prefix ,` to rename it.

When upgrading from `@orbmux-native-sessions on`, reload the plugin and restart the orb daemon with the updated binary. The upgrade moves empty sessions with a saved tmux registration to **Archived**. It preserves sessions with threads or checkouts and waits for offline descendants before checking their membership. You can restore an archived session with `r`. In catalogs that already discarded the registration, select any unwanted entry in **Sessions** and press `a` to archive it.

### Recover a private draft

Orbmux saves unsent text and the last active caret on this machine. Open the same reply in two windows or tabs of one client to edit one document with separate carets and scroll positions. Use the arrow keys, `Home` and `End` to move, `Alt+Enter` for a new line and `Ctrl+Z` / `Ctrl+Y` to undo or redo edits from either window. Undo history lasts until the client exits.

| What you want to do | How |
| --- | --- |
| Continue after a restart | Reopen the thread and press `i`. For an answer, select the original question with `Tab` first. |
| Recover a new prompt | Run `:Drafts` from the dashboard or reader. Use `j` / `k` to select a draft, `Enter` to review it with its saved session and provider, or `Esc` to go back. Opening it creates no thread. |
| Park instead of sending | `F5` parks a new or first prompt on the daemon. For a follow-up or answer, `F5` keeps a local draft in the reader. Press `i` to edit it again. |
| Discard one version | In `:Drafts`, press `D` and confirm with `y`. This clears the selected revision and its undo history across views. Parked prompts and separate external drafts remain intact. |
| Retry a failed save | Keep the client open, correct the storage problem and press `r` in `:Drafts`. |

If two clients edit the same saved revision, review both copies in `:Drafts`. **Check the thread before resending an uncertain submission.** Orbmux never retries it automatically. Answers to closed questions remain in the private list and cannot be sent to a new question.

The client saves plaintext in `private-drafts/<host>+<id>.json` under the directory containing the local orb configuration. Only the owner can access the directory and file. See [draft recovery and plugin access](docs/plugins.md#recover-and-discard-private-drafts) or `:help drafts`.

**Plugins have no draft access by default.** Try the [selection formatter](docs/plugins.md#grant-a-plugin-access-to-a-draft) with `read` and `edit` permission. Press `Ctrl+O` in the composer to open the command line. Review the plugin, its dependencies and the draft before granting access. The formatter can read the entire draft, even when you select one word. Sending requires a separate `submit` grant.

## Try one thread from draft to accepted result

From the checkout, run this in a terminal. It opens the same dashboard as the tmux shortcut, with a temporary orb, a sample test report, and a scripted Codex App Server. Quitting removes the demo data.

```sh
python3 examples/dashboard_demo.py
```

1. Open the **oauth** session, select **OAuth callback** and press `Enter`. Read the parked prompt, then press `Enter` to send it.
2. At **Permission requested**, press `1` to allow the report read. The thread changes to **Ready for review** and shows the four-test result.
3. Press `Enter` on **[Accept]**. The status changes to **Done**. Press `Esc` to see it on the dashboard.
4. To try your own draft, press `n`, type a prompt, and press `F5`. Reopen the parked row with `Enter`. Press `q` in the reader or dashboard to quit.

Against an existing orb, run `orbmux -c orb.json dashboard` or open a specific reader with `orbmux -c orb.json --thread HOST/ID dashboard`. The reader opens at a pending request, then a result awaiting review, or the latest update. If you scroll away, pressing the decision key brings its request or result back into view before you act.

Run `cargo test --locked` for the automated checks. Each feature also has a focused command.

| Feature | Focused test |
| --- | --- |
| ORB-01a · Thread lifecycle and submitted versions | `cargo test --locked --test thread_lifecycle` |
| ORB-02a · Codex stdio transport | `cargo test --locked --test codex_protocol` |
| ORB-04a · Dashboard and thread layouts | `cargo test --locked --test dashboard_rows` |
| ORB-13a · Worktree creation and revision verification in temporary Git repositories | `cargo test --locked --test git_worktrees` |
| ORB-13b · Shared and private checkouts, provider reopen and cross-host commit handoff | `cargo test --locked --test feature_checkouts` |
| ORB-14 · Accept the exact submitted result | `cargo test --locked --test manual_review` |
| ORB-15 · Independent reviewer reports on submitted versions | `cargo test --locked --test reviewer_plugin` |
| ORB-01b · Migrate and reopen a durable catalog | `cargo test --locked --test catalog_migration` |
| ORB-16a · A2A wire protocol, task streams and durable receipts | `cargo test --locked --test a2a_transport` |
| ORB-16b · Automatic teammate status and reconnect | `cargo test --locked --test teammate_status` |
| ORB-17 · Reproducible teammate test requests and reports | `cargo test --locked --test teammate_tests` |
| ORB-18 · Automatic repair and retest across orbs | `cargo test --locked --test repair_retest` |
| ORB-03 · Concurrent providers, client detach, stop and restart recovery | `cargo test --locked --test provider_lifetime` |
| ORB-04b · Interactive dashboard and thread controls in a private tmux server | `cargo test --locked --test thread_client` |
| ORB-20 · Jump to the next waiting thread across hosts | `cargo test --locked --test thread_client next_waiting` |
| ORB-21 · Navigate by status from a Lua command or mapping | `cargo test --locked --test plug_client next_` |
| ORB-22 · Search and run client commands | `cargo test --locked --test plug_client commands_` |
| ORB-23 · Open and cancel the thread composer from a command or Lua | `cargo test --locked --test plug_client thread_new_` |
| ORB-24 · Preview a developer and reviewer pair | `cargo test --locked --bin orbmux --test plug_client team_preview` |
| ORB-26 · Format live status counts in each pane | `cargo test --locked --bin orbmux --test plug_client statusline` |
| ORB-27 · Inspect callback errors after dismissing a notice | `cargo test --locked --bin orbmux --test plug_client callback_health` |
| ORB-28 · Run a local plugin on sample data without a daemon | `cargo test --locked --test plug_test` |
| ORB-29 · Search offline help and read bundled examples | `cargo test --locked --bin orbmux --test plug_client plugin_help` |
| ORB-30 · Move through multiline Unicode text and reverse edits in memory | `cargo test --locked --bin orbmux editor::` |
| ORB-31 · Exercise Vim modes, counted motions and operators in memory | `cargo test --locked --bin orbmux editor::vim::` |
| ORB-32 · Undo and redo grouped edits and put captured text | `cargo test --locked --bin orbmux -- editor::vim::tests::history editor::vim::put` |
| ORB-33 · Edit drafts with Ctrl+G, park and switch panes in tmux | `cargo test --locked --test plug_client --test thread_client --test terminal_switch -- ctrl_g_ f3_ prompt_` |
| ORB-34 · Edit shared plugin buffers, reload and recover notes in tmux | `cargo test --locked --test plugin_buffers` |
| ORB-35 · Draw around the native editor and test live counts, clipping and recovery | `cargo test --locked --bin orbmux --test plug_test --test plugin_buffers canvas_` |
| ORB-36 · Place plugin buffers in panes, splits and popups in real tmux | `cargo test --locked --test plugin_placement` |
| ORB-37 · Try the read-only board and Scratch at 50 and 120 columns | `cargo test --locked --test plugin_examples --test plug_test --test plug_client` |
| ORB-42 · Navigate, filter and change Kanban in Lua | `cargo test --locked --test plugin_kanban --test plug_test` |
| ORB-43 · Discover public operations and list active threads | `cargo test --locked --test public_protocol` |
| ORB-44 · Grant, scope and revoke integration access | `cargo test --locked --test integration_permissions --test integration_scopes` |
| ORB-45 · Use the scoped CLI, read conversations and prepare or submit prompts | `cargo test --locked --test universal_cli` |
| ORB-46 · Subscribe to public thread events and resume after a disconnect | `cargo test --locked --test event_subscriptions --test event_cli` |
| ORB-47 · Discover and inspect multiple paths, route a request and verify a direct profile | `cargo test --locked --test mesh_config --test mesh_routing --test mesh_cli` |
| ORB-48 · Recover a lost prompt receipt through a second relay and verify one turn | `cargo test --locked --test prompt_operations --test operation_cli --test mesh_routing` |
| ORB-49 · Review, release and cancel offline submissions across mesh reconnects | `cargo test --locked --test mesh_routing --test offline_cli --test queue_permissions` |
| ORB-50 · Share a checkout binding across editors and override one buffer safely | `cargo test --locked --test project_bindings --test binding_cli` |
| ORB-51 · [Run the desktop and editor examples across relay changes](docs/public-protocol.md#repeat-the-external-integration-checks) | `cargo test --locked --test external_examples` and `cargo test --locked --test mesh_routing external_integration_acceptance` |
| ORB-52 · [Start in a Lua dashboard and return from a reader](docs/plugins.md#start-in-a-lua-dashboard) | `cargo test --locked --test plugin_dashboard --test terminal_switch` |
| ORB-53 · [Arrange windows in one client](docs/plugins.md#arrange-windows) | `cargo test --locked --test window_layouts --test plugin_placement --test plugin_buffers --test terminal_switch` |
| ORB-54 · [Switch client tabs and return from tmux](docs/plugins.md#switch-client-tabs) | `cargo test --locked --test client_tabs --test terminal_switch --test plugin_buffers --test plug_client` |
| ORB-55 · [Connect independent plugin views](docs/plugins.md#connect-plugin-views) | `cargo test --locked --test plugin_connections --test connected_navigation --test plugin_live_regions --test plug_client --test plug_test` |
| ORB-56 · [Choose what opens on attachment](docs/plugins.md#choose-what-opens-on-attachment) | `cargo test --locked --test client_attachment --test attachment_layouts --test terminal_switch --test tmux_roundtrip` |
| ORB-57 · [Recover and discard private drafts](#recover-a-private-draft) | `cargo test --locked --test client_drafts --test thread_client --test terminal_switch --test plug_client` |
| ORB-58 · [Grant a plugin access to one draft](docs/plugins.md#grant-a-plugin-access-to-a-draft) | `cargo test --locked --test plugin_draft_access --test plugin_draft_isolation --test plugin_buffers --test plugin_preview_access --test plug_client --test thread_client` |
| ORB-59 · [Manage sessions from a Lua dashboard](docs/plugins.md#manage-sessions-from-a-lua-dashboard) | `cargo test --locked --test plugin_dashboard_actions --test plugin_dashboard_fixture --test plugin_dashboard_safety --test plugin_connections --test workspace_chooser --test archive_session --test delete_session --test pair_threads` |
| ORB-60 · [Customize the bundled dashboard](docs/plugins.md#customize-the-bundled-dashboard) | `cargo test --locked --test bundled_dashboard --test plug_cli --test dashboard_rows --test thread_client --test plug_client --test terminal_switch` |
| ORB-61 · [Customize the conversation reader](docs/plugins.md#customize-the-conversation-reader) | `cargo test --locked --test bundled_reader --test thread_client --test manual_review --test plugin_excerpts --test plugin_live_regions` |
| ORB-62 · [Customize the prompt composer](docs/plugins.md#customize-the-prompt-composer) | `cargo test --locked --test bundled_composer --test composer_modes --test plug_client --test thread_client --test terminal_switch --test plugin_buffers` |
| ORB-63 · [Customize a view](docs/plugins.md#customize-a-view) | `cargo test --locked --test interface_style --test plug_client --test plugin_placement --test plugin_examples` |
| ORB-64 · [Repeat the author workflow](docs/decisions/interface-replacement.md) | `cargo test --locked --test interface_replacement --test plugin_examples --test plugin_kanban --test plug_test --test terminal_switch` |
| ORB-80 · [Test a pinned board in two local profiles](docs/decisions/plugin-author-trial.md) | `cargo test --locked --test plug_sharing trial:: -- --nocapture` |
| Standalone daemon and terminal handoff with per-client drafts | `cargo test --locked --test terminal_switch` |
| ORB-05 · Native keybindings, host confirmation, thread tabs and per-client pane return | `cargo test --locked --test tmux_roundtrip` |
| ORB-06 · Remote placement, dashboard summaries and offline recovery | `cargo test --locked --test host_tree` |
| ORB-10 · Dashboard pairing and attributed peer questions and findings | `cargo test --locked --test pair_threads` |
| ORB-07 · First thread from a buildbox editor to an accepted devbox result | `cargo test --locked --test first_thread_e2e` |
| ORB-08 · Archive and restore a session with live local and remote threads | `cargo test --locked --test archive_session` |
| ORB-09 · Confirm session deletion and resume outstanding host cleanup | `cargo test --locked --test delete_session` |
| ORB-11 · Autopilot cadence, turn limits, takeover and late peer replies | `cargo test --locked --test autopilot_controls` |
| ORB-12 · Per-client workspaces and Orbmux session membership | `cargo test --locked --test workspace_chooser` |

## Try the two-host prototype

On Linux or macOS with Rust 1.89+ and Python 3, run this from the checkout.

```sh
python3 examples/two_hosts.py
```

The demo builds Orbmux and starts two independent orb processes on loopback with separate workspaces and state directories. The devbox agent asks which test failed while buildbox is offline. Its question survives a devbox restart. Buildbox then reads its own test report and replies. On the next scheduled turn, devbox presents the finding for review. The demo uses scripted workers and temporary directories.

## Run on two machines

Build the binary in the Orbmux checkout on both machines with `cargo build --locked`. The example below uses SSH from devbox to a host named `buildbox`. Run these commands on devbox to prepare a pair with real Codex workers and copy the buildbox half to its host.

```sh
python3 examples/two_hosts.py --prepare ~/orb-pair --codex
scp -r ~/orb-pair/buildbox buildbox:~/orb-buildbox
ssh -NT -o ExitOnForwardFailure=yes \
    -L 127.0.0.1:7442:127.0.0.1:7442 \
    -R 127.0.0.1:7441:127.0.0.1:7441 buildbox
```

The SSH process carries messages in both directions. Each orb listens on loopback. The pair shares a link token, and each host has its own operator token. Keep the generated config directories private. For a run with scripted agents, omit `--codex` when preparing the pair.

Start each orb in the background from its own checkout.

```sh
# On buildbox
target/debug/orbmux -c ~/orb-buildbox/orb.json start

# On devbox
target/debug/orbmux -c ~/orb-pair/devbox/orb.json start
```

From another shell on devbox, give its agent a goal.

```sh
target/debug/orbmux -c ~/orb-pair/devbox/orb.json autopilot \
    'Ask the buildbox agent to read test-report.txt and explain the failing test.' \
    --every 15 --turns 6 --directive 'Use the existing test report.'
target/debug/orbmux -c ~/orb-pair/devbox/orb.json status
```

In a thread reader, press `a` to inspect Autopilot and `g` to set a goal, standing instructions, cadence and turn limit. The panel shows the remaining allowance, the next check or the reason work stopped. Press `p` to take control during a turn and `r` to resume. The CLI equivalents are `pause` and `resume`.

During takeover the current turn can finish, peer messages queue, and you can still reply or decide an approval. Scheduled turns, peer-started turns and continuations of a teammate test after a worker question consume the active goal’s allowance. Two consecutive scheduled turns reporting the same progress pause the goal. Once the allowance runs out, start a new goal to grant more automatic turns. Submission stops the goal immediately at `Ready for review`. **Accept** marks that result `Done`.

Paired orbs carry goal IDs on A2A messages. A delayed reply for a replaced goal stays in its conversation history. Older peers that omit goal IDs deliver ordinary peer input.

## Place a thread on a descendant

Each dashboard shows its local orb and the descendants reachable through its configured children. For a buildbox root with a devbox child, add this field to the buildbox config. The address is the loopback endpoint for devbox, typically the local end of an SSH forward.

```json
{
  "children": [{"host": "devbox", "address": "127.0.0.1:7442", "token": "shared-buildbox-devbox-link-token"}]
}
```

Add the matching field to the devbox config. Use a fresh secret for each host link, separate from the local control and A2A peer tokens. The host name is the part before the slash in the configured thread address.

```json
{
  "parent": {"path": ["buildbox"], "token": "shared-buildbox-devbox-link-token"}
}
```

For a laptop → buildbox → devbox chain, give buildbox a parent path of `["laptop"]` and devbox a parent path of `["laptop", "buildbox"]`. Configure each parent's direct child and restart the orbs. From buildbox, list the available machines and park a draft on devbox.

```sh
orbmux -c buildbox.json hosts
orbmux -c buildbox.json park 'Check callback retries' --host devbox \
    --session buildbox/s1 --session-name OAuth --name Callback
```

Use the returned execution host and thread ID with `--thread devbox/ID` to open, send, approve or accept from buildbox. For a retryable creation, pass the same UUID with `--request-id` on each attempt. From **Active sessions**, press `Esc` to see all active threads. There, `Tab` switches between session and host panels. Both show the same thread. An offline host retains its last contact and reported status, also available through `hosts --all`. Reconnecting refreshes the existing row.

## Archive and restore a thread

In Orbmux, press `prefix d` to archive the open thread or the selected thread in a list. The default `prefix a` switches back to tmux. In a thread list, plain `a` also archives the selection.

Press `A` (Shift+a) to switch between active and archived threads in the list. In the archive, press `Enter` to read a thread or `r` to restore it. To find a thread inside an archived session, open that session first, then press `A`.

In a reader, press `F6` outside the composer to archive or restore the current thread. Archiving from a dedicated tmux tab closes that reader. Archiving preserves the thread’s history and saved prompt, leaves the session and other threads alone, and lets running work continue.

The CLI keeps archived threads in `list` with `archived` set to `true`. Use the execution host and thread ID to address a thread.

```sh
orbmux -c orb.json --thread buildbox/t1 archive-thread
orbmux -c orb.json --thread buildbox/t1 restore-thread
```

## Archive and restore a session

Orbmux starts on **Active sessions**. Press `s` from the all-threads list to return there. Select a session by name and owning orb, then press `prefix d` or plain `a` to archive it. Plain `d` opens the deletion prompt. Press `Tab` to switch between **Active** and **Archived**. In either list, `Enter` opens the member threads and their current statuses. Press `r` in Archived to restore the session. The Active list opens with that session selected.

The session owner saves the change. Parent dashboards pick it up on refresh, and execution-host panels keep showing their running threads. The same tmux windows and providers stay open throughout. From the CLI, use the stable session address for either action.

```sh
orbmux -c orb.json archive-session buildbox/s1
orbmux -c orb.json restore-session buildbox/s1
```

Both commands return the owning orb’s session record. API clients can send `{"session":"buildbox/s1","archived":true}` to the authenticated `POST /sessions/archive` endpoint. Use `false` to restore. Repeating either request leaves the session in the requested list.

## Delete a session

In **Sessions**, press `d` on an active or archived session. Review the owning host, stable session address, thread count and execution hosts. **Cancel** is selected. Press the right arrow and then Enter to stop its agents and delete their threads, history and Orbmux session. Git checkouts, local edits and tmux panes survive.

The owner removes the session from its catalog after each execution host acknowledges deletion. Each descendant checks its local membership, including an empty set, because it can accept direct placements. If a host disconnects, the session list shows which hosts still have work pending. Open the prompt again to review and confirm the retry. Previously acknowledged steps survive an owner restart.

From the CLI, preview with `orbmux -c orb.json delete-session buildbox/s1`. Pass the returned UUID to `--confirm UUID` or `--cancel UUID` on the same command. Replaying a consumed confirmation returns the saved progress. A new preview supplies the confirmation required to resume.

The CLI uses `POST /sessions/delete/v2` for catalog-only deletion. For a remote session, upgrade the owner and any intermediate orbs on the route so they recognize this endpoint.

## Park and reopen a thread

On the execution orb, `park` saves an unsent prompt, its directory and its originating session. For example, run this on devbox for a session owned by buildbox.

```sh
orbmux -c orb.json park 'Investigate the callback retry' \
    --session buildbox/s1 --session-name OAuth --name Callback
orbmux -c orb.json list
```

To create a session before it has any threads, give it a stable host/ID and a display name. `list-sessions` shows active sessions, including empty ones. Use `list-sessions --all` to include archived entries or `session` to look one up by its address.

```sh
orbmux -c orb.json create-session buildbox/s2 'Checkout tests'
orbmux -c orb.json session buildbox/s2
orbmux -c orb.json list-sessions
```

Use the execution host and thread ID printed by `park` or `list`. With `thread` set to that address, the following commands reopen the draft, rename it, and send it. Parking and reopening launch zero workers.

```sh
orbmux -c orb.json --thread "$thread" status
orbmux -c orb.json --thread "$thread" rename-thread 'Callback retry'
orbmux -c orb.json rename-session buildbox/s1 'OAuth callbacks'
orbmux -c orb.json --thread "$thread" send
```

`status` includes the thread summary, display label, turn transcript, outstanding requests, and latest provider readings. Older commands still target the configured thread by default. On first open, the orb migrates a prototype `state.json` under its existing lock. If the file predates saved session context, the configured thread address becomes its initial session address and the configured workspace becomes its thread directory. Existing catalogs acquire session records from their threads. Renaming a session updates its member threads on that orb.

## Share a feature checkout

Each execution host remembers its own starting directory for a session. New threads use that directory across restarts and renames, including when opened from tmux. Until you choose a directory, the host uses its configured workspace, normally `$HOME`. Set `"workspace": "$HOME/projects"` in `orb.json` and restart the orb to change that fallback. Relative workspace paths resolve from the config directory.

The first shared Git thread saves its worktree root so later threads see uncommitted edits. Choosing a checkout with `dashboard --directory PATH` or `park --directory PATH` establishes that root as the session default. A directory chosen with `/cd` or the session editor keeps the exact subdirectory. A private checkout never becomes the default. Press `?` in a reader for the branch and full path, or use `status`.

To use a separate worktree for one attempt, pass its path to `--private-checkout`. To create that worktree first, select a thread in the source repository and give the new branch a base.

```sh
private_tree=/path/to/retry
orbmux -c orb.json --thread "$thread" create-worktree "$private_tree" --branch retry --base HEAD
orbmux -c orb.json park 'Try a different fix' --session buildbox/s1 --name Retry \
    --private-checkout "$private_tree"
```

For a teammate on another host, commit and push the changes to a ref they can fetch. Run `handoff` on the coding thread. It checks that the published ref contains the thread’s current commit and prints the repository, ref and full commit ID.

```sh
orbmux -c dev.json --thread "$coding_thread" handoff origin refs/heads/review
orbmux -c build.json --thread "$testing_thread" verify-revision "$repository" "$ref" "$commit" ../review
```

The receiver creates a detached worktree at that commit and prints its path. It can verify the same commit after the ref advances. A deleted ref or a force-push that removes the commit’s history produces an error. Both hosts keep their staged, unstaged and untracked files.

## Choose the agent for a thread

The execution orb saves each new draft with its configured provider unless you choose another. From the CLI, use `park --provider` when creating a draft or `configure-provider` on an existing draft. Both accept `--model`.

```sh
orbmux -c orb.json park 'Inspect the failing tests' --session local/main --name Tests --provider pi
orbmux -c orb.json --thread "$thread" configure-provider --provider codex --model "$model"
orbmux -c orb.json --thread "$thread" send
```

Set `thread` to the execution address returned by `park` and `model` to an ID available to the selected agent. Install the agent on the execution host, put its executable on the orb’s `PATH`, and configure its credentials there. Use the same provider ID in the CLI and in `orb.json`. For example, `"provider": "claude-code"` makes Claude Code the default. Omit `worker` to use the built-in launcher. An explicit `worker` array overrides the launcher for the orb’s configured provider.

| Provider ID | Launcher | Provider documentation |
| --- | --- | --- |
| `codex` | `codex app-server` | [Codex App Server](https://developers.openai.com/codex/app-server/) |
| `claude-code` | `claude` in streaming JSON mode | [Claude Code CLI](https://code.claude.com/docs/en/cli-reference) |
| `pi` | `pi` in JSON mode, or RPC for slash commands | [Pi CLI](https://docs.pi.dev/latest/cli) |
| `opencode` | `opencode acp` | [OpenCode ACP](https://opencode.ai/docs/cli/acp/) |
| `grok` | `grok agent stdio` | [Grok CLI](https://docs.grok.com/build/cli/reference) |
| `muse` | `muse acp` with `MUSE_EXPERIMENTAL_ACP=on` | [Muse Code ACP](https://meta-models.github.io/muse-code-sdk/next/guides/editors-acp/) |
| `deepseek-harness` | `dsh --profile acp` | [DeepSeek Harness ACP](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/acp/acp/README.md) |
| `qwen-code` | `qwen --acp` | [Qwen Code ACP](https://qwenlm.github.io/qwen-code-docs/en/developers/daemon/03-acp-bridge/) |
| `zcode` | `zcode` in streaming JSON mode | [ZCode CLI](https://github.com/zai-org/ZCode/blob/main/apps/zcode-cli/docs/usage/02-cli-reference.md) |
| `antigravity` | `agy acp` | [Antigravity CLI](https://antigravity.google/docs/cli/acp/) |
| `hermes-agent` | `hermes acp` with the `hermes-agent[acp]` extra installed | [Hermes Agent ACP](https://hermesagent.com/docs/user-guide/features/acp) |
| `mimo-code` | `mimo acp` | [MiMo Code ACP](https://github.com/XiaomiMiMo/MiMo-Code/blob/main/packages/cli/src/acp/README.md) |

Each agent starts in its thread’s directory. Orbmux saves the session ID for follow-ups, including after an orb restart. For Agent Client Protocol (ACP) servers that offer neither resume nor load, Orbmux starts a fresh session with recent conversation history. The reader shows the agent’s replies, tool activity and supported approval requests. For Pi, a `provider/model` ID selects a specific backend.

Orbmux runs standalone ZCode in `build` mode with its configured login and model. To select a ZCode model per thread and answer tool approvals in the reader, configure an API-key provider in ZCode and set `"provider": "zcode", "worker": ["zcode", "app-server", "--stdio"]` on its execution orb. [ZCode agent server](https://github.com/zai-org/ZCode/blob/main/apps/zcode-cli/docs/design/v2/zcode-protocol-agent-server.md)

### Use slash commands in a thread

Type `/` or `/commands` in the new-thread composer or a reply. If you have several execution hosts, press `Enter` and choose one to load its commands. Before the first turn, use `F2` to change provider or model. The menu updates to match your selection.

Type to filter the menu and use the arrow keys to select a row. `Tab` completes a name so you can add arguments. `Enter` chooses a setting or runs a command. `Esc` closes the menu. Browsing leaves the thread list unchanged. Running a command opens the new thread. For example, choose `/effort medium` before your first Codex prompt, then type the prompt and press `Enter` to send or `F5` to park it.

With any provider, type `/cd ~/projects/my app` in an idle thread and press `Enter`. Use `/pwd` or `/cwd` to check the saved directory. The execution host resolves relative paths such as `../api` from the thread’s current directory and expands `~` or `$HOME`. Spaces are fine without quotes. The directory must exist.

You can also enter `/cd <path>` in the new-thread composer to open an empty thread there before writing your first prompt. The first successful `/cd` sets the session default if you haven’t chosen one. Later uses leave that default alone.

In a reader, use `/session-dir` to see where new threads will start on that execution host. Use `/session-dir .` to save the current thread’s directory, `/session-dir <path>` to choose another, or `/session-dir --reset` to clear the choice. Existing threads keep their directories. The Sessions list edits the default on the session’s owning host, where relative paths in the form start from the configured workspace.

Codex shows its built-in commands as soon as you press `/`. A newly opened reader gets any cached model and effort choices with the thread. On the first lookup those choices fill in as Codex responds. During a refresh the last choices stay visible.

Each execution orb shares command catalogs across threads in the same working directory and treats them as fresh for five minutes. Pi catalogs also follow the selected model. Press `Ctrl+R` in the menu to refresh immediately, for example after installing a Pi extension.

- **Codex** supports these actions in the reader. Its native terminal also has commands for its own interface, including `/keymap` and `/theme`. After the first turn, `/native` shows how to reopen this same Codex session on the execution host. [Codex CLI commands](https://developers.openai.com/codex/cli/slash-commands/) · [Codex App Server](https://developers.openai.com/codex/app-server/)
  - Set `/model`, `/effort high`, or `/fast on` for subsequent turns. Available effort levels and Fast support come from the selected model. Use `/plan` to enable plan mode, `/plan <task>` to start planning, and `/plan off` to return to the default mode. These settings survive an orb restart.
  - Run `/review` on uncommitted changes, `/review base main`, `/review commit <sha>`, or `/review <instructions>`. Use `/compact` to free context in the current conversation and `/init` to have Codex prepare project instructions in `AGENTS.md`.
  - Inspect the thread with `/status` and the checkout with `/diff`. Use `/rename <name>` to change the title shown in Orbmux.
  - Browse `/skills`, `/mcp`, `/plugins`, and `/apps` from the execution host. Use `/skills <name> <task>` to invoke a skill and `/mcp verbose` to see tool names. Scroll long output with the arrow or page keys and press `Esc` to return.
- **Pi** offers `/compact` and the extensions, prompt templates and skills that Pi discovers in the thread’s workspace on its execution host. Commands run in order with the thread’s other turns. When an extension asks a question or requests confirmation, answer it in the reader. Interactive-only screens such as `/settings` require Pi’s own terminal. [Pi RPC commands](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/rpc-commands.md#discoverable-commands)

## Run a thread with Codex

The native provider runs the signed-in `codex app-server` in the thread’s saved directory. Set `"provider": "codex"` in the execution orb’s config and omit `worker` to use the installed executable. Save this example as `orb.json` in a private state directory, point `workspace` at your checkout, and supply your own control token.

```json
{
  "thread": "local/main",
  "listen": "127.0.0.1:7441",
  "control_token": "replace-with-a-private-random-token",
  "workspace": "/path/to/your/checkout",
  "provider": "codex"
}
```

Start the orb with `orbmux -c orb.json serve`. From another shell, use `orbmux -c orb.json say 'your prompt'` and `orbmux -c orb.json status`. Each follow-up resumes the saved Codex thread and starts a new turn. The transcript, effective model and effort, and latest occupied context are available in `status`. A completed reply shows `Turn finished`. Codex can call `orbmux_submit_result` to put an explicit result into `Ready for review`.

For an open question or approval, use the `turn_id` and `id` in `summary.pending_request` with one of these commands.

```sh
orbmux -c orb.json answer TURN_ID REQUEST_ID 'your answer'
orbmux -c orb.json approve TURN_ID REQUEST_ID
orbmux -c orb.json decline TURN_ID REQUEST_ID
```

Pass a numeric request ID as `7` and a string containing that number as `'"7"'`. If a request groups multiple questions with bracketed IDs, pass a JSON object such as `'{"branch":"main","suite":"unit"}'` as the answer. For asynchronous Codex questions, answer in plain text. To repeat the two-turn check with your own Codex account, run `cargo test --locked --test provider_events live_installed_codex -- --ignored --nocapture`.

## Detach or stop a turn

Closing a reader leaves its provider running on the execution orb. Reopen the same thread to see its partial reply and answer any outstanding request. The transcript keeps your answers and permission decisions in the order you sent them. Each turn runs in a private process group so a stop or an orb exit can also terminate child commands that stay in the group.

To interrupt a turn, copy `active.id` from its status and run `orbmux -c orb.json --thread HOST/ID stop TURN_ID`. A stale ID cannot stop a subsequent turn. The transcript retains the partial reply and records who stopped it. If the provider exits unexpectedly, the transcript records the failure. If the orb restarts mid-turn, it records the interruption and holds queued work for review. Check any external effects, then use `say` to start a follow-up.

## Accept a submitted result

When `status` shows `Ready for review`, read the submitted result and copy its `result_id`. Run `orbmux -c orb.json accept RESULT_ID` with that UUID to mark it `Done`. For another thread, use the same `--thread ORB/ID` on both commands. The orb records the accepted UUID in `accepted_result_id` and in turn history. Retrying the same acceptance is safe. A revised result gets its own UUID and needs a new acceptance.

### Reviewer plugin API

To register an independent reviewer, add a `reviewers` field to the execution orb’s config and restart the orb. Each entry maps a display name to a dedicated token of at least 16 printable, non-space ASCII characters. Give the plugin its token and the orb’s base URL. Manual review also works with this field omitted.

```json
{"reviewers": {"Callback QA": "replace-with-a-unique-reviewer-secret"}}
```

Send `Authorization: Bearer <reviewer token>` with each request. The paths below are relative to `/plugins/review/v1`.

| Request | Response |
| --- | --- |
| `GET /results` | All submitted versions on this execution host. Each row gives the session, execution host, thread, turn and result IDs, a `current` flag and the thread’s current `thread_status`. Add `?thread=HOST/ID` to filter the list. |
| `GET /results/RESULT_ID?thread=HOST/ID` | The selected version’s text and findings, its thread’s absolute `directory` and the live Git `checkout` with its root and branch. A plain directory has a null checkout. An unavailable checkout includes `checkout_error`. |
| `POST /results/RESULT_ID/findings?thread=HOST/ID` | The saved finding, including the reviewer name from its token and the orb’s Unix timestamp in `attached_at`. An unknown thread and result combination returns HTTP 404. |

Keep the result ID when starting a test. Run the check in the returned directory on the execution host, then post the report to that ID even if a revision arrives. The checkout can include uncommitted edits. For example, send this JSON with `Content-Type: application/json`.

```json
{"id":"77babd2b-4824-45e4-8c9a-5accd740e312","name":"Callback tests","outcome":"failed","text":"Three passed. The expired link still returned 200."}
```

Generate a UUID per finding and use `passed` or `failed` for the outcome. Report names are single-line and the text accepts up to 16,384 bytes. The first write returns HTTP 201. Replaying the same report with the same reviewer and result returns HTTP 200. Reusing that finding ID with different content returns HTTP 409. The thread reader displays each report under its submitted version. Only the user’s **Accept** action closes the task. [Standalone reviewer fixture](tests/fixtures/reviewer_plugin.py)

## Worker and delivery behavior

Threads in the same feature session automatically share their latest activity, including while their views are closed. Explicit pairs also share status across sessions. Run `orbmux -c orb.json --thread HOST/ID status` to see the latest report and its reporting time under `teammate_status`. The last report stays visible while its sender is offline. On reconnect, the orb checks membership and uses A2A `GetTask` to recover a missed completion before following the replacement task.

Select a thread in the dashboard and press **p**. Choose the other thread by its execution host and stable ID. **Enter** pairs the two threads and **u** unpairs them. Threads can have several peers across feature sessions. The nearest common host relays their A2A messages through the configured dashboard links while the readers are closed.

Command workers receive the current `peers` and can address a question with `"peer_message":{"to":"devbox/main","kind":"question","text":"Which test failed?"}`. Use `"finding"` to return evidence to the sender in `input.from`. New Codex conversations have an `orbmux_send_peer` tool with the same three arguments. Older Codex conversations receive a turn-specific message format when they resume, so they can send from the same conversation. The reader shows the sending address on each incoming question and finding. Messages wait through a human approval and survive a disconnected link. Unpairing revokes delivery and retains outstanding messages for inspection. Pairing the threads again starts a new exchange.

The operator can read the current peer addresses with `GET /pairs/members?thread=HOST/ID` or in the `peers` field of `status`. The dashboard saves membership through `POST /pairs` with `first`, `second`, and a `paired` boolean. Both addresses are stable execution thread keys.

### Ask a feature teammate to run a test

Address the tester by its execution host and thread ID. Threads in the same feature can exchange test requests without pairing. Codex uses `orbmux_teammate_test`. A command worker can return the same arguments in its report’s `peer_message` field.

```json
{
  "to": "devbox/callback",
  "test": {
    "action": "request",
    "request_id": "50b56d62-f870-4ff4-a3fa-7d50118c355c",
    "attempt_id": "31203c60-e456-42fd-be85-ce6ad3aecf8e",
    "revision": {"kind": "git", "repository": "ssh://git@example.org/oauth.git", "ref": "refs/heads/review", "commit": "d8f88961decc44ef387f1c0577a1e17e30a2a80a"},
    "check": "cargo test expired_callback",
    "setup": "Use the expired-link fixture",
    "expected": "An expired link offers a replacement",
    "artifacts": {"expired": {"path": "fixtures/expired.json"}}
  }
}
```

Use `handoff` on the requesting thread to obtain the published Git fields. The tester fetches the exact commit into a temporary detached checkout. Teammates using the same local worktree can specify `{"kind":"shared"}` to test its current edits. To test a build, use `{"kind":"build","version":"build-42","artifact":"release"}` and supply the named artifact.

Each artifact can be a path in the tested checkout, a base64 attachment such as `{"base64":"NDI="}`, or a path with its own `revision` containing `repository`, `ref` and `commit`. Use a pinned reference for larger files. A test message can carry up to 96 KiB of encoded test data.

| Action | What happens on the same request and attempt IDs |
| --- | --- |
| `needs_input` | The tester identifies a missing fixture or instruction in `missing`. The requester receives the current `test_spec`. |
| `supply` | The requester sends the missing fields or named artifacts. The tester checks access before starting the provider. |
| `report` | The tester returns `tested`, a list of `checks`, an `outcome` of `passed` or `failed`, and relevant failure `output`. |

Command workers receive the requester, prepared target, check, setup, expectation and local artifact paths in `test_run`. Send the report to `test_run.requester` and copy its `tested` value. The test uses the tester’s ordinary peer-turn and approval controls. An operator answer to a worker’s `needs_human` question continues the same attempt. The reader shows who sent each message, and `orbmux -c FILE --thread HOST/ID status` exposes the evidence under `test_attempts[attempt_id]`. Reconnecting retries the same delivery ID.

A failure on the current attempt queues a repair on the requesting thread. Its worker receives the failed `teammate_test`, the saved `test_spec` and a reserved `repair_attempt_id`. After publishing the fix, send the original tester a `request` with the same `request_id`, the reserved ID as `attempt_id`, the revised Git or build identity and any updated artifacts. The orb carries forward the check, setup, expectation and remaining artifacts. Each participating peer turn consumes that thread’s active Autopilot allowance. On a passing retest, the requester can submit the completed task for review. **Accept** marks that result **Done**.

### Worker turns

Each execution orb runs one provider turn per thread. Other threads can run while a provider is busy or waiting for approval. The orb’s configured default thread can have a `peer`. Newly parked threads are unpaired. The `worker` array names the executable and arguments, and the worker starts in the thread's saved directory. Give worker scripts an absolute path when using multiple directories. The sample Codex worker requires an authenticated Codex CLI on each host. It runs a fresh read-only `codex exec` for each turn with the goal, standing instructions, current input and up to 24 recent conversation events. The adapter also accepts `--sandbox workspace-write` for a workspace where you want it to edit files. [Codex worker](examples/codex_worker.py)

A worker reads one JSON request on stdin and writes one JSON report on stdout. The report’s `outcome` is `continue`, `wait_for_peer`, `needs_human`, or `done`. Its `text` explains the result. A plain string `peer_message` replies to the incoming sender or starts an exchange with the thread’s sole peer. Peer replies and scheduled turns both consume the active goal's allowance. After four consecutive peer messages, a further reply asks the user to take over. [Scripted worker example](examples/report_worker.py)

The request’s `teammate_status` array contains the latest report from each reporting teammate. To receive changes during the same turn, command workers can read one JSON report per line from the inherited file descriptor named by `ORBMUX_TEAMMATE_STATUS_FD`. Each report carries the sender’s `host/thread` address in `sender`, its stable feature key in `sender_session`, the `task_id`, A2A `state`, `activity`, Unix time in seconds in `reported_at`, `turn_number` and `revision`. Codex receives these reports as untrusted `additionalContext` at turn start and as tool output through `thread/inject_items` during the turn. They stay out of operator messages. Status updates leave the turn allowance and pending operator decisions intact.

Workers can also stream one JSON event per line before their final report, or finish the stream with a `completed`, `failed`, or `interrupted` event. A worker that emits a `started` event with a `provider_thread_id` receives that ID on its next turn. The orb associates stdout with the worker's claimed turn. For example, `{"event":"text_delta","text":"Checking the fixture"}` appends to its reply. A `request` carries its original string or numeric ID until a matching `request_resolved` or terminal event. A `readings` event can report any of `model`, `effort`, `context_used`, `context_limit` and `context_percent`. Omitted fields retain valid readings and an explicit null clears a field. Provider failures retain their structured error and partial reply. [Event types](https://github.com/orbmux/orbmux-core/blob/main/src/lifecycle.rs) · [Streaming worker example](tests/fixtures/lifecycle_worker.py)

Each orb persists its inbox, outbox, goal and history beside its config. A sender retries undelivered messages. The recipient records the message ID before returning a receipt, so a retry produces one peer turn. If an orb restarts during a worker turn, it marks the interruption for human review before running more work. The `status` command shows these records, the current turn, the next scheduled check and outstanding human stops.

### A2A peer interface

The public agent card at `GET /.well-known/agent-card.json` advertises the A2A 1.0 JSON-RPC endpoint, `POST /a2a`, and streaming support. Send requests with `Content-Type: application/json`, `A2A-Version: 1.0`, and the configured peer bearer token. The operator token is for local controls. Orbmux uses the advertised RPC path through the configured SSH tunnel. A 404 on card discovery selects the prototype `POST /peer/messages` endpoint. [A2A 1.0 specification](https://a2a-protocol.org/v1.0.0/specification/)

- `SendMessage` delivers text to the thread named in `message.metadata.to`. Set `metadata.from` to the sender and `metadata.hops` to the reply depth. The message carries a stable `messageId`, the role `ROLE_USER`, and one or more text parts. The receiving thread address is its `contextId`. The orb returns a direct agent message whose `metadata.receiptFor` identifies the committed delivery. `SendStreamingMessage` returns that receipt in one server-sent event and closes.
- `ListTasks` lists turns visible to the authenticated peer. `GetTask` takes `params.id`, the owning orb’s persisted turn ID. `SubscribeToTask` takes the same ID and streams the current task followed by `statusUpdate` events through its terminal state. An open human decision appears as `TASK_STATE_INPUT_REQUIRED`. Each turn keeps its own task ID and remains available for lookup after restart.

The multi-host dashboard and tmux integration are tracked in the [product design](docs/superpowers/specs/2026-11-27-orbmux-design.md) and [milestone backlog](docs/tasks/first-agent-thread.md).

Open the [session and workspace wireframes](docs/wireframes/sessions-and-workspaces.html) or the [agent conversation wireframes](docs/wireframes/agent-harness.html) in a browser to review the terminal UX offline.

## Troubleshooting

### Ctrl+G opens the wrong editor or cannot find vi

Orbmux launches executables directly, so a Zsh alias like `alias vi=nvim` only works in your shell. If you see `could not open editor vi`, check whether the client or tmux has an explicit editor setting. A tmux server started before you exported `EDITOR` can have a different environment from your shell.

```sh
printenv EDITOR VISUAL
tmux show-environment -g EDITOR
tmux show-environment -g VISUAL
```

To use Neovim on the running tmux server, run `tmux set-environment -g EDITOR nvim` and press `Ctrl+G` again. To keep the setting across restarts, add this line to your tmux configuration before TPM loads.

```tmux
set-environment -g EDITOR nvim
```

If the client already inherited an editor setting, it takes precedence. Set `export EDITOR=nvim` in your shell and relaunch the client from that shell. Replace `nvim` with your preferred executable.
