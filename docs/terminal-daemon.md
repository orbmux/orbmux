# Control execution hosts from one terminal

The terminal connects to one root `orbmuxd`. The root can run on your master machine or on another host. It routes requests by `HOST/ID`, so adding a machine to the tree requires no extra credentials on the terminal.

```text
master                              desk                         build
orbmux ────── SSH forward ──────▶ orbmuxd ─── SSH forward ───▶ orbmuxd
terminal and personal plugins       root and local workers       build workers
```

## Install only the role you need

Run the appropriate build in the checkout on each machine. Put the resulting executable from `target/release/` on that machine's PATH.

```sh
# Master
cargo build --locked --release --no-default-features --features terminal --bin orbmux

# Execution host
cargo build --locked --release --no-default-features --features daemon --bin orbmuxd
```

To install both roles together, use `cargo build --locked --release`. Keep both binaries side by side for legacy local auto-start. The standalone daemon build skips terminal rendering, artwork generation, themes, keymaps and the client plugin manager.

## Connect a terminal-only master

On the machine named `desk`, initialize a daemon, review its workspace and provider in `~/.config/orbmuxd/init.lua`, then run it in the foreground. Install and authenticate the chosen provider on this machine. Paths here use the default XDG directories.

```sh
orbmuxd init --host desk --listen 127.0.0.1:7441
orbmuxd check
orbmuxd profile --address 127.0.0.1:17441 "$HOME/desk-operator.json"
orbmuxd serve
```

The exported address is the **master's end** of the tunnel. It can differ from the daemon's listener. The generated file contains the address, default thread and full operator token. Anyone with this file and access to the listener can control work. Protect it like a private key. Keep the daemon configuration, child credentials and worker settings on the host.

On the master, copy the private profile once, then leave the tunnel running. Use a fresh destination filename to preserve any existing profiles.

```sh
mkdir -p -m 700 ~/.config/orbmux
scp -p desk:desk-operator.json ~/.config/orbmux/desk.json
chmod 600 ~/.config/orbmux/desk.json
ssh -NT -o ExitOnForwardFailure=yes -L 127.0.0.1:17441:127.0.0.1:7441 desk
```

In a second terminal on the master, list the hosts and open the dashboard.

```sh
orbmux --connect ~/.config/orbmux/desk.json hosts
orbmux --connect ~/.config/orbmux/desk.json
```

Use `~/.config/orbmux/connection.json` as the profile filename to make `orbmux` attach by default. You can also use `-c FILE` for a profile. With a profile selected, a failed connection, wrong default thread or incompatible protocol stops attachment. The terminal never starts a replacement daemon. Reopen the tunnel to reconnect. Running work survives closing the terminal.

**Root on the master.** Run the same daemon setup on the master, exporting the local address with `orbmuxd profile ~/.config/orbmux/connection.json`. Skip the copy and the first SSH tunnel. The root can run local work and forward requests to the other machines.

## Add a build machine

On `build`, run `orbmuxd init --host build`. Keep its generated operator token private. Generate one **separate** link secret, for example with `openssl rand -hex 32`. Put the same value in the two link fields below. Each link needs a unique secret.

Add this field inside the existing `daemon.setup({ ... })` on `build` and start it with `orbmuxd check && orbmuxd serve`.

```lua
parent = { path = { "desk" }, token = "<link secret>" },
```

On `desk`, forward a free loopback port to the listener on `build`.

```sh
ssh -NT -o ExitOnForwardFailure=yes -L 127.0.0.1:17442:127.0.0.1:7441 build
```

Add the matching field inside `daemon.setup` on `desk`. Run `orbmuxd check` and restart the root daemon to load the change.

```lua
children = {
    { host = "build", address = "127.0.0.1:17442", token = "<link secret>" },
},
```

With the default profile on the master, try the following commands. `park` saves the prompt on the selected host without launching a turn.

```sh
orbmux hosts --all
orbmux create-session desk/tests "Test suite"
orbmux park "Run the suite" --host build --session desk/tests --name "Build tests"
orbmux list
```

Use the returned thread ID in `orbmux --thread build/ID send` or open the thread in `orbmux` and press Enter to send. To start from the terminal dashboard, open the session, press `n`, type your prompt and press Enter to choose the execution host. F5 parks a draft.

## Schedule work on each host

The single entrypoint is `$XDG_CONFIG_HOME/orbmuxd/init.lua` (normally `~/.config/orbmuxd/init.lua`). Use `orbmuxd -c /path/to/init.lua check` for another directory. Set variables and compose modules here. For example, keep the generated token and add the two optional fields in the generated file.

```lua
local daemon = require("orbmuxd")
local host = "desk"
local workspace = "$HOME"

daemon.setup({
    thread = host .. "/main",
    listen = "127.0.0.1:7441",
    control_token = "<keep the generated private token here>",
    workspace = workspace,
    provider = "codex",
    limits = require("policies.limits"),
    plugins = { "interactive" },
})
```

Create `lua/policies/limits.lua` under the daemon configuration directory. Omit a limit to keep the default behavior. Each configured limit must be a positive integer.

```lua
return {
    concurrent_agents = 2,
    max_turns = 8,
    min_interval_seconds = 30,
}
```

The first limit caps simultaneous agent turns on this machine. Excess work waits for a slot. The others reject new Autopilot goals above the turn limit or below the scheduling interval. They do not measure billed tokens.

Save the following as `lua/plugins/interactive.lua` under the same configuration root. When more turns are ready than there are free slots, this plugin favors threads with pending user input.

```lua
return {
    priority = function(candidate)
        return candidate.manual and 10 or 0
    end,
}
```

A plugin receives only `thread`, `provider` and `manual`. Each plugin runs in a fresh restricted Lua environment per batch, with no module loading, filesystem, network or terminal API. Scores must be signed 32-bit integers. Higher totals run first, and ties keep their original order. A failing callback loses its scores for that batch. `orbmuxd check` validates the setup and loads each plugin. Restart the daemon to apply changes.

## Files and compatibility

| Location | Owner and contents |
| --- | --- |
| `~/.config/orbmux/init.lua` | Master terminal themes, mappings and [client plugins](plugins.md) |
| `~/.config/orbmux/connection.json` | Private default connection data, readable with `orbmux --clean` |
| `~/.local/state/orbmux/clients/` | Master navigation, workspace groups and unsent editor drafts, separated by canonical profile path and default thread |
| `~/.config/orbmuxd/` | Daemon setup, Lua modules, scheduling plugins and durable execution state |

The terminal treats the profile's filesystem as remote even over local loopback. Paths such as `/cd` and `dashboard --directory` refer to the execution host. The local `@` file picker and automatic changes to the terminal's working directory are disabled for these connections. Explicitly parked drafts live on the execution host.

The [tmux plugin](../README.md) picks up the default profile and builds only the terminal when using that profile. Set `@orbmux-bin` to the installed terminal executable to skip the plugin's automatic build. Set `@orbmux-config` to the absolute profile path to select another root.

For an existing orb, run `orbmuxd -c /path/to/orb.json serve` and use the same `-c` with `profile`. To switch to Lua and keep existing threads, stop the old daemon and place the new daemon entrypoint in the **same directory** as the existing `state.json` and `state.wal`. Preserve the identity, workspace, credentials and links. Pass that file explicitly with `orbmuxd -c`. Keep the terminal and daemon entrypoints distinct if the old directory already contains a client `init.lua`. A new connection profile starts with its own local navigation and drafts.

Operator connections use `/operator/v1`. Existing local clients retain the original routes. Use `orbmuxd integration` on the execution host to manage [scoped public API grants](public-protocol.md). These grants cannot open an operator session.
