# Daily home

Open an Orbmux dashboard with questions and approvals first, followed by
results for review, other work and offline threads. The host draws private
titles and owns the composer. This plugin needs no preview or draft grants.

## Try a local checkout

Run `python3 tests/check.py` from this directory with `orbmux` on your PATH.
The checks use synthetic data at 50 and 120 columns, without a daemon.

In a new profile, use this `init.lua` with the actual path to your checkout.
In an existing profile, add the entry to your current setup list and select
the dashboard once.

```lua
local plug = require("plug")
plug.setup({ { dir = "~/src/home.orbmux", name = "home", api = 1 } })
plug.dashboard({ plugin = "home", view = "home" })
```

Run `orbmux plug install`, review the local directory and launch `orbmux`.
Press `W` to create a workspace, then `s` to name a session. Press `J` to
highlight that session and `n` to compose. Use F2 to select the provider.
Esc leaves the composer without sending.

## Default keys

| Key | Action |
| --- | --- |
| `j`, `k` | Move the highlight. When a selection disappears, either key selects the first visible row. |
| `J` | Jump to the first session on this page. |
| `o` | Open an online thread or select a session. The current session has a star. |
| Enter | Open the highlighted thread. Backspace in reader navigation mode returns here. |
| `n` | Compose in the highlighted session or the highlighted thread's session. |
| `s`, `W`, `w` | Create a session, create a workspace or choose a workspace. |
| `g` | Toggle between the current project and all visible work. In a scoped pane or without a current project, open the host chooser. |
| `e`, `m` | Rename a row or assign an unassigned session to a workspace. |
| `[`, `]` | Change page when either list exceeds 50 rows. |

In All sessions, the initial project comes from the current session.
The waiting count elsewhere covers other visible projects. A scoped pane
only sees its own workspace. Use `:help bindings` to inspect personal remaps.
