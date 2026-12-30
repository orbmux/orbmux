# ORB-80 · Can another operator install the board an author built?

**The scripted trial passed at 50 and 120 columns. ORB-80 stays open.** Both installations used the same local Git revision. We still need a consenting independent author to follow the [public guide](../plugin-authoring.md) with released tools and a second operator to install the author's authorized published revision.

## Repeat the automated trial

Run these commands from the Orbmux checkout with Rust, Git, Python 3, tmux and OpenSpec installed.

```sh
cargo test --locked --test plug_sharing trial:: -- --nocapture
cargo test --locked --release --test plug_sharing --test plugin_playground -- --nocapture
cargo test --locked --test plug_sharing --test plugin_kanban --test interface_replacement --test terminal_switch
cargo test --locked
openspec validate verify-plugin-authoring --strict --no-interactive
openspec validate --all --strict --no-interactive
```

The [trial](../../tests/plug_sharing/trial.rs) copies the built binary into fresh profiles and reads the guide with `orbmux plug guide`. Each width has separate author, installer and storage profiles. The test runs the guide's disposable orb and grant examples, creates the workspace in the dashboard and loads a [staged copy of the tmux plugin](../../tests/common/trial_terminal.rs). A [local Git transport](../../tests/common/git.rs) serves the example repository. The test publishes nothing and contacts no participants.

## Prepare a local rehearsal

These commands package the development build for the current machine, its tmux plugin, the installed guide and a [blank worksheet](../plugin-trial.md). Run them at the repository root. The archive excludes profiles, approvals, credentials, the generated board and previous answers. Use an actual release for independent acceptance.

```sh
set -eu
cargo build --locked --release
stage=$(mktemp -d)
kit="$stage/orbmux-trial"
mkdir -p "$kit/bin" "$kit/tmux"
cp target/release/orbmux "$kit/bin/"
cp LICENSE orbmux.tmux "$kit/"
cp tmux/orbmux.tmux tmux/console.bash "$kit/tmux/"
cp docs/plugin-trial.md "$kit/TRIAL.md"
"$kit/bin/orbmux" plug guide > "$kit/GUIDE.md"
"$kit/bin/orbmux" --version > "$kit/BUILD.txt"
printf 'Local rehearsal build for %s %s\n' "$(uname -s)" "$(uname -m)" >> "$kit/BUILD.txt"
tar -czf target/orbmux-trial.tar.gz -C "$stage" orbmux-trial
```

## Observations on 2026-12-24

We tested Orbmux 0.1.0 on Linux x86_64. The initial development tree was based on `c91d221`. The rehearsal build identifies itself as `7d3ceafc` and includes uncommitted changes. The environment used Rust and Cargo 1.98.0, Git 2.56.1, Python 3.14.10, tmux 3.8a and OpenSpec 2.4.1.

Both widths reported fixture commit `4620c9b5b98a6911ce972f44a969586d48e00160`. This hash identifies the generated board in the temporary repository. It can change when the template or guide changes.

We extracted the local rehearsal archive outside the checkout into a path containing spaces. Its eight files matched the packaging list. We verified the embedded guide, generated a new board and replayed the delayed question. At both widths the bundled tmux plugin loaded the packaged binary and `:MyBoard` opened after local approval. These checks used private profiles and started no agent turns.

| Check | Result at both widths |
| --- | --- |
| Create and repair | `plug new my-board` produced a runnable board. `:Inspect` located the mapping for `j`. A syntax error raised **Reload failed** and kept **Run tests** selected. Repairing the file updated the heading to **Review queue** without moving the selection. The live console returned that heading from `title()`. |
| Replay a question | The headless scenario recorded a pending question, a disconnect and a reconnect at 1,500 ms on the virtual clock. The question remained pending. |
| Review and install | The fixture advanced the branch after creating the pin. Declining the install left no lock or approval. Accepting it wrote the reviewed commit to `plug-lock.json`. The two profiles held distinct approvals and the author's approval stayed unchanged. |
| Issue and revoke grants | Each profile received discovery and plugin data read/write rights only for its own source in the **Board** workspace and **cards** namespace. The files had mode 0600. A repeated setup refused to overwrite them. Both credentials stopped working after revocation. |
| Review conflicting edits | The author queued **Ready** offline at revision 0. The installer wrote **Working** at revision 1. Reopening the author's view showed a conflict. Private review showed the missing base and both values. The queue listing omitted the key and values. Review left both versions intact. |
| Switch and recover | With Ctrl+A as the prefix, Ctrl+A then `a` returned to the original tmux pane ID. Ctrl+G accepted the first edit and retained it after the editor's second invocation failed. The unsent edit survived closing the client and restarting the daemon. Confirming `:DraftDiscard` emptied `:Drafts` through another restart. No turn ran. |
| Check privacy | The test found no private draft marker on the board, in `:Inspect`, `:Messages` or Plug health, or in the sampled list, status and queue outputs. |

## Issues found and retested

- **Missing orb configuration.** In an empty profile, `orbmux plug health` showed the expected paths but `orbmux serve` failed to locate `orb.json`. The automated fixture already supplied that file. We added a [disposable orb setup](../plugin-authoring.md#give-the-profile-a-test-thread) to the installed guide and ran its commands separately in `sh` and `zsh` at both widths. Each profile had its own paths and refused to overwrite its config. After a restart and local approval, `:MyBoard` showed the default thread. No turn ran.
- **Pane return after discard.** The first check timed out at both widths. The test had left `:Drafts` open. Pressing Esc to close the list before switching fixed the test. The [guide](../plugin-authoring.md#check-a-private-draft-in-tmux) includes that step.
- **Hidden setup steps.** The first script wrote a workspace file and supplied ready-made profiles. Both widths stopped at the missing grant example when we switched to the installed guide. The [storage owner steps](../plugin-authoring.md#grant-access-to-the-test-workspace) now work without a checkout. The tmux check also caught a dependency on the repository entry point and now loads the staged scripts.
- **Concurrent tests.** A parallel run hit `Text file busy` while launching a newly copied binary. We reproduced the failure with an inherited write handle and moved the copy into its own process. All 23 sharing tests passed four consecutive runs. Separately, `pinning_one_follower_leaves_the_other_connected` encountered a busy port at startup. All 12 connection tests passed on rerun.
- **Initial width.** The optimized build sometimes drew a corrupted first frame during a resize. Both test sessions still opened at 100 columns because a session setting overrode the global tmux default. The trial now sets the session size before opening each window and checks the initial pane width. Both widths passed five consecutive optimized runs.
- **Live resize.** Shrinking a running playground could duplicate rows or erase the footer. The playground ignored resize events, so the renderer reused rows from the old dimensions. It now invalidates that cache on resize. The [Kanban regression](../../tests/plugin_playground.rs) reproduced the missing footer before the fix. After rebuilding the archive, the generated board kept its selection and navigation across eight width changes and its footer across seven more size changes from each starting width.

The four regression suites passed all 50 tests. The optimized sharing and playground suites passed all 36 tests. The full run passed 1,407 tests and skipped the two authenticated Codex tests. Strict validation passed for this change and all 34 OpenSpec items.

## Evidence needed for acceptance

Run the [independent trial](../../openspec/changes/verify-plugin-authoring/specs/plugin-examples/spec.md) before closing the milestone. Automation still supplies a local Git transport and a scripted editor. It cannot show where someone following the public instructions needs help.

Use the [participant worksheet](../plugin-trial.md) to record consented observations from two people. Compare the author's published commit with the installer’s approved revision and lock file. Check both widths for setup friction, requests for private help, failures and skipped steps.

Keep draft text, the marker itself, grant files and credentials out of the report. Leave the [acceptance checklist](../../openspec/changes/verify-plugin-authoring/tasks.md) open until both accounts are available and the results have been reviewed.
