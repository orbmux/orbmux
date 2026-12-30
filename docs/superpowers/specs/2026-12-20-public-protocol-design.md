# Public protocol and CLI for Orbmux

Design for review · 20 December 2026 · [ORB-43 through ORB-51](../../tasks/programmable-orbmux.md#public-protocol-and-cli)

**A script should be able to tell you that an agent needs attention while the dashboard is closed.** When you return to tmux, your chosen dashboard should find the same thread, even if it runs two hosts away. A second integration should be able to prepare a reply from an editor without gaining access to your other drafts.

## Direction

Start with the daemon protocol and CLI. Editors, notification services, scripts and desktop clients should be able to use them independently of Lua and tmux. Keep the existing CLI working throughout. The terminal client and Lua plugins can use the same operations without having to interpret terminal output.

Orbmux already has [operator routes](../../../src/server.rs), [CLI actions](../../../src/main.rs), a [reviewer API](../../../README.md#reviewer-plugin-api) and [multi-hop routing through a tree](../../../tests/host_tree.rs). The operator can see private data. External clients need their own versioned responses and permissions. The existing tree rejects a second parent. Supporting multiple routes requires a change to how orbs identify and reach each other.

The [ORB-43 proposal](../../../openspec/changes/archive/2026-12-20-define-public-protocol-v1/proposal.md) covers the first increment. See the [v1 guide](../../public-protocol.md) for the available operations. Later CLI commands, wire formats and details marked as proposals are design recommendations for review.

## One contract for clients and scripts

Publish a versioned API with stable resource identities, documented responses, machine-readable errors and a way to ask which operations this client can use. Keep changes within a major version additive. Test older clients against newer responses. An unsupported operation must fail clearly. A client must never silently retry against a more privileged operator endpoint.

**ORB-43.** The existing HTTP server exposes authenticated capability discovery and a read-only list of safe thread summaries as JSON under `/api/v1`. The operator can use both reads. ORB-44 adds dedicated integration credentials. Keep internal state, Lua tables and storage formats independent of the wire schema.

The first list reads the local catalog and the daemon's last observation of each descendant. After startup, a new remote thread appears when background discovery reaches it. The list reports last-known connectivity. Reading it never triggers a session change or tests a network path.

Expose the same operations from the CLI. Keep structured results on stdout, diagnostics on stderr and document exit codes for scripts. Accept multiline input over stdin. Use JSON for single responses and JSON Lines for event streams. These commands are available as of ORB-46.

```sh
orbmux threads list --status waiting_for_you --format json
orbmux events subscribe --snapshot --format jsonl
git diff | orbmux compose --stdin
```

The first command lists visible matches. The second keeps watching after the initial state. The third prepares an unsent draft for review. Sending a prompt and approving a specific request are separate, explicit operations. Neither follows from inserting text.

## Integration permissions

Give each integration its own revocable credentials. Combine a set of actions with a scope covering a thread, session, workspace, execution host or entire orb. Discovering a host grants no permission to operate on it.

| Preset | Intended use |
| --- | --- |
| `observer` | Read safe metadata and status changes for notifications. |
| `reader` | Inspect permitted conversation history and results. |
| `editor` | Create threads and submit prompts to allowed targets. |
| `orchestrator` | Delegate tasks and control agent execution. |
| `custom` | Select individual operations. |

Approval decisions require a separate grant. An editor grant must never turn a normal prompt into an answer to a pending approval. Validate the specific thread, turn and request before a decision. Keep unsubmitted drafts, draft-derived titles and private keystrokes out of integration reads, notifications, replays and diagnostics. Existing operator and reviewer credentials keep their current roles.

**ORB-44.** Operators [manage grants locally](../../public-protocol.md#grant-access-to-one-workspace). The original four named presets granted `capabilities.read` and `threads.list`. See [current presets](../../public-protocol.md#choose-the-operations) for grants issued after ORB-45 and ORB-46. A custom grant can limit access to discovery alone. The table describes the longer-term roles. Saved grants retain their explicit permissions when new operations ship.

The daemon rechecks the credential on each request. A workspace grant uses the granting orb's saved [session membership](../../../src/workspaces.rs), independent of a pane's current selection. Revocation applies to subsequent requests, including on an existing connection. Subscriptions recheck access on delivery and reconnect. A relay can narrow a grant. No hop can broaden it.

## Routing and discovery

Use the local orb by default. Allow direct remote connections only through explicit configuration. Automatically discover destinations advertised through trusted Orbmux connections. Limit forwarding to authorized Orbmux operations. The client names a destination, and Orbmux selects a permitted path.

The [current configuration](../../../src/config.rs) restricts network addresses to loopback. Keep that default. An explicit remote profile can select a remote orb using an existing authenticated connection such as an SSH forward. A relay outage must never cause an unconfigured direct connection.

For example, `host1` connects to `host2`, which connects to `host3`. A request for `host3/review` goes through `host2`. If another authorized route becomes available, the thread still appears once. Its execution host owns its state. Its feature session can belong to a different orb. Route changes never transfer ownership.

Design for a mesh from v1. Keep host identity stable across display name and route changes. Preserve existing `host/id` addresses. Reject ambiguous identities. Bound hops, detect loops and expire stale reachability. Show the selected route and last known connectivity in the CLI. An unavailable route may trigger failover. A denied operation stays denied.

**ORB-47.** [Public mesh links](../../public-protocol.md#connect-two-orbs) use explicit grants between neighbors. Inspect the selected route with [`orbmux routes`](../../public-protocol.md#get-apiv1routes) or select a [direct profile](../../public-protocol.md#connect-directly-with-a-profile). Each relay checks the remaining path and owning session. A later request can use an updated route. For a write without an operation ID, check the execution thread after a lost reply.

**ORB-48.** [Use one operation ID](../../public-protocol.md#retry-a-prompt-safely) across retries, reconnects and route changes. The execution orb saves acceptance with the action and recognizes repeats. Reusing an ID with different input or destination fails. After a lost reply, the first orb can reconcile the operation through one other authorized neighbor. A cached summary can show a host as offline. It cannot confirm delivery.

## Events and reconnection

| CLI option for `orbmux events subscribe` | Behavior |
| --- | --- |
| `--live` | Deliver new authorized events after subscription. |
| `--after "$cursor"` | Resume after a saved cursor, then continue live. |
| `--snapshot` | Return current authorized state, then every subsequent change without a gap. |

A Wayland notification service can start from currently pending requests and watch for new ones. A reviewer can replay missed result submissions. An editor with permission to read a conversation can follow its reply. Status-only access excludes message content. Useful events include thread creation, turn start, approval requests, result submission, host connectivity and queue delivery.

**Proposed delivery contract.** Give events stable IDs and subscribers opaque cursors that survive a relay change. Order events per source and allow duplicates on reconnect. Pair a snapshot with its continuation cursor. If a cursor has expired, report the gap so the consumer can request a new snapshot. Apply current permissions to replayed records. The [ORB-46 design](../../../openspec/changes/archive/2026-12-20-add-event-subscriptions/design.md) defines the first replay window.

**ORB-46.** [Subscriptions](../../public-protocol.md#follow-thread-events) retain 1,024 changes per serving daemon. The stream covers committed local transitions and observed remote summaries, with a fresh snapshot required after daemon restart. Content stays on the separately authorized conversation endpoint. The same cursor survives changes to the selected mesh path.

## Offline work

Persist explicitly queued tasks with their original target and operation ID. Support inspection, cancellation and expiration across restarts. A local draft stays private until its author explicitly submits or queues it. Never queue an approval decision automatically.

| Policy | On loss of connectivity |
| --- | --- |
| `review` (default) | Hold queued tasks for review after reconnection. |
| `auto` | Deliver explicitly queued tasks when the target returns and authorization still holds. |
| `reject` | Fail immediately without creating a queue entry. |

Allow a per-host override. Before delivery, recheck the destination, permissions, expiration and cancellation. A lost acknowledgement and a task known to be unsent require different handling. Keep an uncertain outcome visible while reconciling it.

**ORB-49.** [Queue work while offline](../../public-protocol.md#queue-work-while-offline) against a previously observed remote thread. The origin saves the execution UUID and owning session and rechecks the original sender's grant before delivery. Only an explicit release can reconcile an uncertain submission before expiry.

## Editor workflows and later clients

**ORB-50.** [Bind a Git checkout to a thread](../../public-protocol.md#bind-a-checkout-to-a-thread) on the serving orb so different editors can share a destination. Each editor can keep a separate pin for an individual buffer. The CLI prefers an explicit thread, then a buffer pin, then a project binding. Linked worktrees and separate clones have independent keys. If a binding is stale or ambiguous, keep the input in the editor and ask the user to choose again.

Keep [Ctrl+G](../../../openspec/specs/prompt-editor/spec.md) working with the user's external editor. Save and close returns the edited draft for review. An editor can use stdin for a selected range or buffer, then use the API to read replies and manage threads. Neovim is a candidate reference client. Vim, vi, Emacs, VS Code and Sublime users should be able to use the same protocol and CLI.

The longer-term goal is a headless Rust core with independently replaceable dashboards, readers and composers. A plugin dashboard should work without running a hidden copy of the default dashboard. Keep partial customization possible. Users choose placement and behavior, plugins define interfaces, and Orbmux owns terminal rendering and lifecycle. Preserve a clean recovery path. A bundled Lua dashboard using only public APIs is one possible way to test completeness.

Dedicated editor plugins, UI replacement, desktop clients and persistent daemon automation are separate projects. This milestone ends with external examples exercising the public interface.

## Acceptance exercise

**ORB-51.** [Run the integration checks](../../public-protocol.md#repeat-the-external-integration-checks) with scripted agents on private orbs and the dashboard closed. The [Wayland watcher](../../../examples/notify_waiting.py) can print alerts for headless tests. The [editor command](../../../examples/compose-selection.sh) uses a separate draft grant.

1. Have a scoped observer discover one waiting thread through a relay. Change routes and verify that the notification service shows a single notification. Confirm the observer cannot read conversation text or submit a decision.
2. Disconnect the destination and use a separate authorized sender to queue work. Restart the originating orb and reconnect. Verify the default policy holds the task for review.
3. Release the task, drop the delivery reply and retry through the alternate relay. The execution orb should start one turn.
4. Revoke the observer's grant and verify that replay cannot recover restricted data.
