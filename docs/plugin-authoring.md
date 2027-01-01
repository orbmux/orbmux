# Build a thread board

Start in an empty directory with Orbmux on your PATH and a text editor.
The first three steps use synthetic threads. You can work offline without
a running daemon, Git, tmux, a provider account or a copy of the Orbmux source.
Run `orbmux plug guide` to read this guide again.

## 1. Create your plugin

```sh
orbmux plug new my-board
cd my-board
orbmux plug test . --fixture fixture.json --command MyBoard
orbmux plug playground . --fixture fixture.json --command MyBoard
```

Look for **Review changes** in the JSON report and on the board. Press
`j` to select **Run tests**. Use `:Inspect` to find the **Next thread**
mapping and its line in `lua/my_board/init.lua`. Press Esc to return.

In `plugin/my_board.lua`, `orb.command` registers `:MyBoard`.
`orb.view.define` names the factory and `orb.view.show` opens the board.
The module calls `orb.buf.get_or_create` and `orb.keymap.set`, then draws
selectable rows with `canvas:thread` and `canvas:text`. Run
`:help orb.view.define` or `:help canvas:thread` in the playground.
Press `e` for a working example and Esc to return.

## 2. Edit and reload

Change the heading in `lua/my_board/init.lua` to "Review queue" and save.
Check that the heading updates and **Run tests** stays selected. Try
`:Plug reload` to repeat the reload manually. A syntax error leaves the
working board in place. Correct it and save again. Use `:checkhealth`
to see the command owner and available tools. Press `q` to close the
report and Ctrl+C to exit the playground.

## 3. Replay an agent question

Save this as `question.lua` beside `fixture.json`. The fixture starts the
build thread in the working state.

```lua
return {
  { action = "agent.question", target = "demo/build",
    expect = { status = "waiting_for_you", pending = "question" } },
  { action = "host.disconnect", target = "demo/build", expect = { online = false } },
  { action = "host.reconnect", target = "demo/build", after_ms = 1500,
    expect = { online = true, pending = "question" } },
}
```

```sh
orbmux plug playground . --fixture fixture.json --command MyBoard --scenario question.lua --headless
```

Check the three JSON checkpoints. The question stays pending after the
1.5 second disconnect. Headless replay advances a virtual clock. Omit
`--headless` to watch the delay. A failed expectation identifies the step.
Use `:help scenarios` in the playground for the available transitions.

## Inspect the live heading

With the heading set to "Review queue", open the playground from step 1.
Add this line just below `local heading` in `lua/my_board/init.lua` and save.

```lua
orb.dev.expose({ title = function() return heading end })
```

Run `:Lua my-board`, check the live target name, then run `:lua =title()`.
The result should be "Review queue". Press `q` to return to the board.
Remove the temporary export and save before sharing. Only expose values
you intend to inspect. See `:help orb.dev.expose` for the limits.

## Optional editor completion

In a new directory outside the project, save the two files from the same
binary you use to run your plugin.

```sh
orbmux plug types orb > orb.lua
orbmux plug types plug > plug.lua
```

For LuaLS, set `runtime.version` to "Lua 5.1" and add that directory to
`workspace.library` in the project's `.luarc.json`. Refresh both files
after upgrading Orbmux. See `:help neovim` for an example.

## Start a clean profile

For the live exercises, open a fresh shell for each person outside tmux.
Run this once in each shell to give the author and installer separate
Orbmux configuration, downloads and approvals.

```sh
profile=$(mktemp -d) &&
  export XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data" XDG_STATE_HOME="$profile/state" &&
  mkdir -p "$XDG_CONFIG_HOME/orbmux" &&
  orbmux plug health
```

Check that **Config**, **Data** and **State** all point inside the new
directory before editing `$XDG_CONFIG_HOME/orbmux/init.lua`. Keep that
shell open and reuse the same paths across restarts.

## Give the profile a test thread

Plug works without an orb. For this live exercise, install `orbmuxd` beside
`orbmux` and give each profile a disposable local `orb.json`.
This optional Python 3 example creates one
loopback orb with a private token and a worker that exits immediately.
It refuses to overwrite an existing config.

```sh
python3 - <<'PY'
import json, os, secrets, socket
from pathlib import Path

os.umask(0o077)
config = Path(os.environ["XDG_CONFIG_HOME"]) / "orbmux" / "orb.json"
with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    with config.open("x") as out:
        json.dump({
            "thread": "trial/default",
            "listen": "127.0.0.1:%d" % sock.getsockname()[1],
            "control_token": secrets.token_hex(32),
            "workspace": ".",
            "worker": ["/bin/false"],
        }, out)
PY
```

In the same shell, start a private tmux server with
`tmux -S "$profile/tmux.sock" -f /dev/null new-session`. Run `orbmux serve` in
one pane and use another pane for the client and commands. Check that
`orbmux list` shows `default`. Run `orbmux` to open the dashboard.
Stop the foreground test orb with Ctrl+C
and restart it with `orbmux serve` when testing recovery. Keep the
generated config private.

## Optional live preview

A normal client connected to an orb can display real threads. Find its
config directory with `orbmux plug health`. Review the generated `setup.lua`
and copy the directory entry into `plug.setup` in your `init.lua`. For an
empty profile, copy the whole snippet. It includes your absolute path and
enables automatic reload on save with `dev = true`.

In the client, run `:Plug install`, check the directory and press `y` only
if you trust its code. Run `:MyBoard`. Use `:checkhealth` or `:Plug health`
to check ownership and resolve conflicts. For a dashboard, reader or composer
awaiting local approval, use the same review command. In the composer press
Ctrl+O and type `Plug install`. If the source is missing, restore the directory
or correct `dir`. If the factory is invalid, check the selected view name
and registration. Run `:Plug reload` after repairs.

## Add a shared label

For an optional two-client exercise, save this as `plugin/label.lua` before
pinning the board. The command view stays separate from the storage view.
Only the latter can read the workspace label.

```lua
orb.view.define("label", function()
  local db = orb.storage.workspace
  local buf = orb.buf.get_or_create("label", { editable = false })
  local value, meta = db.get("label")
  local error_text
  assert(db.watch("label", function(v, m) value, meta = v, m end))
  local function bind(key, label)
    orb.keymap.set(key, function()
      if meta.blocked then return end
      local result = db.set("label", label, meta.revision)
      error_text = result.error
      if result.status == "conflict" then error_text = "Changed elsewhere" end
      value, meta = db.get("label")
    end, { buffer = buf, desc = label })
  end
  bind("w", "Working")
  bind("r", "Ready")
  return buf, { regions = function(canvas)
    canvas:region("label", 1, 1, canvas.width, 1)
    canvas:text(1, 1, (value or meta.status) .. " r" .. meta.revision)
    canvas:text(2, 1, error_text or meta.blocked or "w Working   r Ready")
  end }
end)
```

## Share a pinned version

This step needs Git, a reachable Git repository and a second profile.
In the plugin directory, commit the two source directories and the fixture.
Keep the machine-specific `setup.lua` private.

```sh
git init
git add plugin lua fixture.json question.lua
git commit -m "Add the thread board"
git rev-parse HEAD
```

Share the repository URL and the full commit ID once the revision is
available on an authorized remote. In the installer's clean profile,
create `init.lua` in the config directory shown by `orbmux plug health`.
Replace the repository and commit below with the reviewed values.

```lua
local plug = require("plug")
plug.setup({
  { "alice/my-board", commit = "REPLACE_WITH_FULL_40_DIGIT_COMMIT" },
})
```

In that profile, run `orbmux plug install` in an interactive terminal.
Compare the source and full commit with the author's pin before pressing
`y`. Verify the revision in `plug-lock.json` beside `init.lua`. Use
`:Plug reload` in an already open client, then run `:MyBoard`. Each profile reviews its own
sources. Never copy approval files.

## Grant access to the test workspace

For the shared label exercise, run the two clients and a separate storage
orb on the same machine. Each client runs `orbmux plug storage-id my-board`
after approval. Give these two source IDs to the storage owner.

The owner repeats **Start a clean profile** and **Give the profile a test
thread** in a third shell. In that orb's dashboard, press Ctrl+B then
`w`, choose **New workspace** with End and Enter, type `Board` and press
Enter. Leave the storage orb running.

In the storage profile's shell, set `AUTHOR_ID` to the reviewed `local:`
ID and `INSTALLER_ID` to the reviewed `git:` ID. For example, use
`AUTHOR_ID='local:…'` and `INSTALLER_ID='git:…'` with the full values.
Run this once. Each grant allows one source to read and write the same
`cards` namespace in **Board** for one hour.

```sh
python3 - "$AUTHOR_ID" "$INSTALLER_ID" <<'PY'
import json, os, subprocess, sys
from pathlib import Path

author, installer = sys.argv[1:]
if not author.startswith("local:") or not installer.startswith("git:"):
    raise SystemExit("Check both source IDs before granting access")
os.umask(0o077)
root = Path(os.environ["XDG_CONFIG_HOME"]) / "orbmux"
config = json.loads((root / "orb.json").read_text())
access = root / "board-access"
access.mkdir()
for role, source in [("author", author), ("installer", installer)]:
    command = [
        "orbmux", "integration", "grant", role, "--scope", "workspace:Board",
        "--preset", "custom", "--source", source, "--namespace", "cards",
        "--allow", "plugin-data.read", "--allow", "plugin-data.write", "--ttl", "3600",
    ]
    if role == "installer":
        command.append("--share")
    grant = json.loads(subprocess.check_output(command))
    profile = {
        "host": config["thread"].split("/")[0], "address": config["listen"],
        "id": grant["plugin_data"]["daemon_id"], "grant_file": role + ".grant",
    }
    (access / profile["grant_file"]).write_text(json.dumps(grant))
    (access / (role + ".json")).write_text(json.dumps(profile))
PY
```

From `$XDG_CONFIG_HOME/orbmux/board-access`, give only `author.json` and
`author.grant` to the author, and only `installer.json` and `installer.grant`
to the installer. Keep `orb.json` private. Each person places their pair in
their own `$XDG_CONFIG_HOME/orbmux` with file mode 0600. Keep credentials
out of the plugin repository. The example refuses to replace an existing
`board-access` directory.

## Review a conflict together

Use `author.json` for `PROFILE` in the first client and `installer.json`
in the second. In each shell, check the connection with
`orbmux capabilities --profile "$XDG_CONFIG_HOME/orbmux/PROFILE"`.

1. Run `:Plug storage my-board label PROFILE` in the first client.
   Check the source, destination and rights before pressing `y`.
   Wait for `missing r0`.
2. Disconnect the test storage daemon. Leave the client’s own orb running.
   Wait for **offline**, press `r`, check `Ready r0` and `pending 1`,
   then close with `q`.
3. Reconnect storage. Open the same view in the second client with its
   own profile. Press `w` and wait for `Working r1`.
4. Reopen the first view read/write. It should show `Ready r0` and
   `conflict`. In that client's shell, run `orbmux plug storage-queue list`
   and then `orbmux plug storage-queue review ID PROFILE` in private.
   Check the missing base, pending Ready and remote Working. Leave
   the choice open until both operators have reviewed the versions.
   See `:help storage-queue` for the choices.

When finished, the owner can end access immediately with
`orbmux integration revoke author` and `orbmux integration revoke installer`
in the disposable storage profile.

## Check a private draft in tmux

In the private tmux server, set the prefix and binary before loading the
installed Orbmux tmux plugin. Replace the last path with its location.

```sh
tmux set -g prefix C-a
tmux set -g @orbmux-bin "$(command -v orbmux)"
tmux run-shell /path/to/orbmux/orbmux.tmux
```

Note the result of `tmux display-message -p '#{pane_id}'` in the pane
you want to return to. Press Ctrl+A then `a` with the default switch key. Run
`:MyBoard`, select a test thread, press Enter, then press `i`. Type a
unique test phrase and keep it unsent.

Use Ctrl+G, save an edit and close your editor. Try Ctrl+G again and
exit with an error. For example, in Vim or Neovim use `:cq` on the second
attempt. Check that the first saved edit survives. Press Esc to close
the composer. Check the board, `:Inspect`, `:Messages` and `:Plug health`
for the test phrase. It should stay private.

Switch back and compare the pane ID. After restarting the client and the
test orb, reopen the same thread and press `i` to recover the draft.
Press Esc, run `:DraftDiscard` and confirm only for this test draft.
Check `:Drafts`, press Esc to leave the list, then switch back to tmux.
Restart the client and test orb once more. Check that `:Drafts` is still
empty and that the switch returns to the original pane ID.
