# Daily v0.0.1 · public API review and release check

**2026-12-28 · Local release candidate verified.** [ORB-92 through ORB-98](../tasks/daily-workspace.md) cover one operator. Install the [workspace kit](../../examples/daily/README.md) to get the Lua home, `:Find`, `:Kanban` and the attachment policy. Orbmux keeps its own package version. An ordinary Orbmux installation retains the existing dashboard.

## Tested revisions

| Component | Git commit |
| --- | --- |
| Orbmux 0.1.0 and tmux integration | `ca4b385dbb4a45f1cbbdf364f688387f6cdcef61` |
| Release sources in Orbmux | `e15980c159a8aa3741a8a7547a826aa4ff641d30` |
| Exported daily.orbmux | `5e987975e431fa2f98ab96d57eea49faf481626e` |
| home.orbmux | `d96e4512470d5ae3ee056beb2939a877ed2bbfdf` |
| find.orbmux | `2155a68fe91dcbe8c5ef356e1aad7e4c27708395` |
| kanban.orbmux | `ec5fe1f5ad70d239221ec60af019ed2e9b32034c` |

The [exporter](../../examples/daily/release.py) builds independent local Git repositories from an explicit list of files. It checks the three dependency commits against the [portable lock](../../examples/daily/plug-lock.json) before exporting Daily. The distribution includes the component sources so a new recipient can reproduce the same origins offline. The archive contained 29 files, including the reviewed [watcher](../../examples/daily/notify_waiting.py), identical to the [host example](../../examples/notify_waiting.py). No personal profile, grant, private draft, development path or Git metadata was included.

## What the public interfaces cover

| Workflow | Interface and observed result |
| --- | --- |
| Install and recover | [Plug](../distribution-sharing.md) reviewed the distribution and its sources. Declining left a fresh profile empty. The approved setup launched offline. A copied board declaration worked with only the board origin available. |
| Select a project and compose | [Dashboard snapshots and requests](../plugins.md#manage-sessions-from-a-lua-dashboard) supplied current sessions and authorized threads. From an empty workspace, `s`, `J`, `n` and F2 reached the session, composer and provider forms. Cancelling a typed prompt left the turn count unchanged. |
| Search | The [thread picker](../plugins.md#interactive-thread-pickers) ranked public names, workspace, session, provider and address. Full addresses broke ties. A [preview grant](../plugins.md#allow-conversation-excerpts) enabled bounded message matches. Revoking and reloading removed them. Neither a private reply nor a parked prompt's host-rendered title matched with or without the grant. |
| Inspect cards | [Live regions](../plugins.md#open-a-thread-from-a-region) and buffer-local keys supported movement, filtering and reader return. The board limits results to the first 60 matches and signals overflow. The pending request and turn history stayed unchanged during navigation. |
| Receive an alert | A thread-scoped [event subscription](../public-protocol.md#get-wayland-notifications) sent only an address and fixed wording to a fake `notify-send`. A replay exercised disconnect, cursor expiry, offline state, duplicate suppression and a second waiting episode. Revoking a real grant stopped the subscriber. |
| Leave and return | The editor pane kept focus until the operator used Ctrl+A then `a`. [OrbAttached](../plugins.md#choose-what-opens-on-attachment) chose Home for waiting work and resumed otherwise. Searching the notified address left the request pending. `:Tab resume` restored the suspended reply. Switching back reached the original pane even from a different directory. |
| Retain a draft | Ctrl+G accepted a successful editor change and rejected one from a failing editor. Relaunch restored the edited reply and its interior caret. Confirming [`:DraftDiscard`](../plugins.md#recover-and-discard-private-drafts) removed it on a third launch. No changes were made to the editor path. |
| Customize and update | [Personal styles](../plugins.md#customize-a-view), placement, a replacement home, an explicit reader choice and disabling the board all worked. A reserved key produced a diagnostic and the last working setup stayed usable. The status-line update preserved the compose remap. Decline and rollback preserved personal Lua and the original lock. |

### Blocker found and resolved in ORB-97

On host `0a7683db96f8b0a459c663823ef98756c0c3217e`, create two visible threads named Twin, run `:Find`, type `Twin`, then archive the highlighted address from a second client. After refresh, Enter opened the other thread at the same row index. Reproduced at 50 and 120 columns. A plugin only supplies results and cannot guard the host's Enter action.

The [picker requirement](../../openspec/specs/plugin-thread-summaries/spec.md#requirement-preserve-identity-during-live-picker-refreshes) now preserves a surviving address and clears a vanished selection. The host hides its marker and preview until movement or a query edit. The [Rust regression](../../tests/plug_client.rs) and [installed two-thread check](../../examples/daily/tests/navigation.py) passed on the pinned build. This required no new Lua permissions.

### Two limits with working paths

- In **All sessions**, select a session in Studio. Home filters to Studio and counts visible waiting work elsewhere. Press `g` to remove that local filter. In a pane scoped by the host to Studio, `g` opens the host chooser. Select **All sessions** there before looking for another project. Hidden work never contributes to the count.
- Finish a turn with no waiting request. An attachment has a waiting count and can choose a dashboard, layout or resume. It cannot identify a specific completed thread. Open the result manually from Home or `:Find`. Direct landing is a possible follow-up. A cold client needs no saved client layout.

## Reproduce the release check

Build the pinned host with `cargo build --locked --release`. Set `HOST` to that checkout and run these commands from the kit. Use a fresh destination each time.

```sh
export PATH="$HOST/target/release:$PATH"
work=$(mktemp -d)
python3 release.py build "$work/origins"
git -C "$work/origins/daily.orbmux" archive --prefix=daily.orbmux/ --format=tar.gz --output="$work/daily.tar.gz" HEAD
tar -xzf "$work/daily.tar.gz" -C "$work"
cd "$work/daily.orbmux"
python3 tests/verify.py --tmux-plugin "$HOST/orbmux.tmux"
```

On Linux with rustc 1.98.0, Git 2.56.1, Python 3.14.10 and tmux 3.8a, both clean runs selected the commits above and the same synthetic update `106bb233a8eb86771506f924b37f3ac69a205aee`. The [driver](../../examples/daily/tests/verify.py) ran the three component suites and tested fresh, editor and existing profiles at 50 and 120 columns. It used standalone pseudo-terminals, disposable tmux servers and temporary loopback daemons. Narrow standalone checks used `NO_COLOR`. The extracted demo also passed an automated keyboard sequence through search, reader, board and quit. A separate live check moved across lanes and cards, resized 120 → 50 → 120 columns and followed Canary from Waiting to Other after an explicit stop.

The clean host build passed `cargo test --offline --locked --no-fail-fast` with 1,544 passed and two authenticated Codex tests ignored. The release build and formatting checks for the changed Rust files passed.

**Limits of the evidence.** The workers and external editor were scripted. No live provider account, graphical Wayland notification service or remote deployment was exercised. The [distribution workflow](../../examples/daily/.github/workflows/check.yml) uses the same local command. Hosted Actions requires the pinned host commit to be available upstream. No upload, tag or publication occurred. The independent ORB-80 author trial, named client sessions and remote collaboration remain outside this release.
