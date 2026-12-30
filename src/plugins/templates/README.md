# {{name}}

Run both commands from this directory with Orbmux installed. They use synthetic
threads from `fixture.json` and skip your personal configuration.

```sh
orbmux plug test . --fixture fixture.json --command {{command}}
orbmux plug playground . --fixture fixture.json --command {{command}}
```

Look for **Review changes** in the JSON report and on the board. In the
playground, press `j` to select **Run tests** and `k` to move back.

`plugin/{{module}}.lua` registers the `:{{command}}` command and the named
`board` view. While the playground is open, edit `heading` in
`lua/{{module}}/init.lua` and save. The board updates in place. Press Ctrl+C
to exit.

Try `:Inspect` to find the source of a mapping and `:help authoring` for
the full walkthrough. Run `orbmux plug guide` in your shell to read it offline.

## Use live threads

Copy the contents of `setup.lua` into your Orbmux `init.lua`. If you already
call `require("plug").setup`, add just the directory entry to its list.
Update `dir` if you moved this project.

Run `:Plug reload` in Orbmux and approve the resolved directory if you trust it.
With `dev = true`, saving local Lua edits runs them automatically after approval.
Run `:{{command}}` to open the board.
