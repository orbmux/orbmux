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
  { action = "host.reconnect", target = "demo/build", expect = { online = true } },
}
```

```sh
orbmux plug playground . --fixture fixture.json --command MyBoard --scenario question.lua --headless
```

Check the three JSON checkpoints. A failed expectation identifies the step.
Use `:help scenarios` in the playground for the available transitions.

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

Make that commit available through your Git remote. In a separate
profile with its own config, state and data directories, run
`orbmux plug health` to confirm the paths. Create `init.lua` in its config
directory. Replace the repository and commit below with your own values.

```lua
local plug = require("plug")
plug.setup({
  { "alice/my-board", commit = "REPLACE_WITH_FULL_40_DIGIT_COMMIT" },
})
```

In that profile, run `orbmux plug install` in an interactive terminal.
Compare the source and full commit with the ones you published before pressing
`y`. Verify the revision in `plug-lock.json`. Use `:Plug reload` in an
already open client, then run `:MyBoard`. Each profile reviews its own
sources. Never copy approval files.
