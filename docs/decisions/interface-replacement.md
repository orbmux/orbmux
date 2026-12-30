# ORB-64 · Can a user replace the whole interface?

**Yes, using the public Lua API and Plug.** The [walkthrough](../plugins.md#replace-all-three-roles) starts with one replacement and ends with all three bundled providers unloaded. The [dashboard](../../examples/dashboard.orbmux/plugin/dashboard.lua) is unchanged. The [reader](../../examples/reading.orbmux/plugin/reading.lua) and [composer](../../examples/reply.orbmux/plugin/reply.lua) have separate checkouts and no dependencies on each other. Only [init.lua](../../examples/interfaces/init.lua) names the providers. The [personal script](../../examples/interfaces/plugin/route.lua) connects the windows and chooses the view on return from tmux.

## Repeat the checks

From the repository root with Rust, Git, Python 3 and tmux installed, run the following.

```sh
cargo test --locked --test plug_test published_interface
cargo test --locked --bin orbmux ui::client::plug::help::tests
cargo test --locked --bin orbmux replacing_or_disabling_all_three_roles_retires_every_bundle
cargo test --locked --test interface_replacement
cargo test --locked --test plugin_examples --test plugin_kanban --test plug_test --test terminal_switch
```

The [fixture](../../examples/interfaces/pane.json) uses invented summaries and an empty reader. The [terminal test](../../tests/interface_replacement.rs) uses two real Orbmux daemons on loopback, a [scripted Codex transport](../../tests/fixtures/codex_stdio.py), a scripted external editor and private tmux servers. Each width gets a new home, config, data, state and socket directory. Both profiles point at the same local source directories. The test needs no account, remote Git repository or personal config.

## Results on 2026-12-23

| Check | Observed result |
| --- | --- |
| Public examples | At 50 and 120 columns, the fixture selected index 2, `devbox/main`, while `laptop/main` shared its ID. The other callbacks produced the reader and composer reports. LuaLS reported no warnings across the six example scripts. All direct API calls resolved to offline help and type declarations. |
| Approval and replacement | Both profiles began with the three bundled roles. Each installation required confirmation for the dashboard and again for the two additional sources. Health showed the bundled reader and composer after the first step. After the second, neither profile listed a bundled role. The [worker test](../../src/plugins/runtime/tests/composer_selection.rs) also verified that no bundled callback owner survived replacement, failed reload or explicit disablement. |
| Selection and pinning | Enter on `laptop/main` opened the book. Pinning it, focusing the list with Ctrl+A then K and opening `devbox/main` left the local reader in place. Both addresses were visible. |
| Waiting thread | Ctrl+A then `a` returned to the original tmux pane. A question arrived on the remote host. Switching back opened the dashboard with a suspended tab. Filtering by `devbox/main` updated the preview. Enter showed the remote question. |
| Permissions | The reader’s accessible entry count went from 0 to 1 after explicit approval and back to 0 on revocation. The host still displayed the question. No plugin received a draft grant. |
| Failure and privacy | Ctrl+G accepted one edit. The editor then wrote a different change and exited unsuccessfully. The last good edit survived. Selecting a missing reader view failed on reload and the previous reader remained usable. The private marker was absent from the failure screen, Plug health, public list and remote status. |
| Recovery | Esc kept the edited answer. After closing the terminal and restarting the local daemon and client, `i` recovered it on the same remote question. A separate CLI answer closed that question. The old draft opened read-only. Confirming discard emptied `:Drafts`, the next approval remained pending and the client returned to the original tmux pane ID. |

Both widths passed five consecutive runs. The four regression suites in the final command passed all 62 tests. The walkthrough also ran against the single-host demo. Select **Scratch thread** there to try the new composer. **OAuth callback** already has a parked prompt.

## Remaining friction and next milestone

The first launch with unapproved directories says **Dashboard unavailable**. The user must know to inspect the named source and run `:Plug install`. The offline reader and composer checks report only their kind. Authors still need a live terminal to inspect layout, focus, permission changes and return behavior. These trials used local checkouts and scripted agents. An independent author installing a published repository remains untested.

**Recommendation** — Make the next milestone a clean-profile onboarding trial with an independent author. Start by showing the exact approval action on the recovery screen and adding a synthetic preview of reader and composer layouts without exposing private text. Repeat this exercise using a published, pinned revision and measure where the author still needs the source tree.

## Follow-up on 2026-12-24

ORB-74 verified the [approval step](../plugins.md#check-plugin-health) for all three roles at 50 and 120 columns. The [author guide](../plugin-authoring.md) now runs from the installed binary with synthetic threads. A second profile installed a pinned commit from an isolated Git fixture. The independent trial with a published repository remains open under [ORB-80](../tasks/plugin-development.md).
