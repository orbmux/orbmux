# Orbmux public protocol v1

With the daemon running, use v1 to [find waiting threads](#find-waiting-threads), [follow changes](#follow-thread-events), [share a checkout's thread across editors](#bind-a-checkout-to-a-thread) or [prepare a private draft](#compose-from-stdin). The dashboard can stay closed. The CLI and HTTP examples use the same loopback listener and permissions.

Try [Wayland notifications](#get-wayland-notifications) or [pipe a selection from your editor](#pipe-an-editor-selection-into-a-draft) with separate scoped grants.

For a quick check as the local operator, run `orbmux threads list --status waiting_for_you --format json`. To inspect your configured thread, run `orbmux conversation`. To reach another execution host, [connect two orbs](#connect-two-orbs) or [connect directly with a profile](#connect-directly-with-a-profile).

Give each integration its own token. Its token works only on the granting orb's v1 API. Keep `orb.json` private because its `control_token` can read all active thread summaries and authorize changes through other routes. Reviewer, peer and host-link tokens cannot access v1.

To share a Lua board across clients, [authorize shared plugin storage](#authorize-shared-plugin-storage). A plugin storage grant has its own source, namespace, destination and lifetime. It grants no thread access.

## Grant access to one workspace

Replace `Release` with an existing workspace. To create one in the dashboard, press `prefix w` and choose **New workspace**. To add an unassigned session, open that session, press `prefix w`, highlight the workspace and press `m`.

Run these commands as the local operator. You can manage grants even while the daemon is stopped. The example uses the [default config](../README.md#attach-to-orbmux). For another orb, set `config` to its file and pass `-c "$config"` before each operator command. Scoped commands use the address and grant file independently of this config.

```sh
config="${XDG_CONFIG_HOME:-$HOME/.config}/orbmux/orb.json"
listen=$(jq -er .listen "$config") &&
  grant=$(mktemp "$HOME/.orbmux-notify.XXXXXXXX") &&
  orbmux integration grant notify --scope 'workspace:Release' > "$grant" &&
  printf 'Saved the grant in %s\n' "$grant"
```

`orbmux integration grant` prints a JSON object with `name`, `scope`, `preset`, `operations` and a **token shown only once**. This example saves that response in a new private file. Protect the file like the token itself. Give the client the loopback address and the private grant file. Keep secrets out of command arguments, logs and shell history.

### Choose the scope

| `--scope` example | Visible threads |
| --- | --- |
| `thread:devbox/review` | One exact execution address. |
| `session:buildbox/feature` | Members of this session on any execution host. |
| `workspace:Release` | Members of sessions assigned to Release on the granting orb. |
| `host:devbox` | Threads running on devbox, regardless of session owner. |
| `orb` | All active threads visible to this orb, including its configured descendants and authorized mesh destinations. |

Thread grants match stable addresses or the exact workspace name. Reusing an address or workspace name makes matching threads visible again. Revoke the grant first if access should end permanently.

The daemon checks the granting orb's saved `workspaces.json` on each workspace request. Switching panes or selecting another workspace has no effect. Membership changes apply on the next read. A deleted workspace returns an empty list. Malformed or ambiguous membership returns HTTP 500 without any rows.

### Choose the operations

The four presets below include `capabilities.read` and `threads.list`. An upgrade preserves the exact operations issued with each existing token. Use `orbmux integration list` to check older grants and reissue them if needed. Plugin data always requires a separate custom grant.

| New grant | Additional operations |
| --- | --- |
| `observer` (default) | `events.subscribe` |
| `reader` | `conversations.read` and `events.subscribe` |
| `editor` | `prompts.compose` and `prompts.submit` |
| `orchestrator` | None yet |

An editor can start work, so use a custom grant for an editor that only needs to prepare drafts. No grant can approve requests or send an existing draft.

For discovery alone, add `--preset custom --allow capabilities.read` to the grant command. A custom grant requires at least one `--allow`. You can repeat it for individual operations. Allowing `threads.list` includes discovery automatically.

To let a client inspect [mesh routes](#get-apiv1routes), use `--preset custom --allow routes.read`. No named preset includes this permission. A client can request a thread operation through the local orb without permission to inspect routes. The [grants between orbs](#connect-two-orbs) must also support discovery of reachable threads.

To [queue work while offline](#queue-work-while-offline), use a custom grant with `queue.manage`. Adding or releasing work also requires `prompts.submit`. No named preset includes `queue.manage`.

To [resolve checkout and buffer bindings](#bind-a-checkout-to-a-thread), include `--allow bindings.resolve` in a custom grant. No named preset includes it. Only the operator can change shared bindings.

## Find waiting threads

Start the daemon with `orbmux start` if needed. In the same shell, use `listen` and `grant` from the example above.

```sh
orbmux capabilities --address "$listen" --grant-file "$grant"
orbmux threads list --status waiting_for_you --format json \
  --address "$listen" --grant-file "$grant" |
  jq -r '.data.threads[] | select(.online) | .thread'
```

Pass both options on each scoped command or use a [direct profile](#connect-directly-with-a-profile). The CLI reads only the grant file for credentials and requires a loopback IP and port. It checks capabilities before the requested operation. A missing, invalid or revoked grant stops the command. With no connection options, the CLI uses the local operator configuration and still calls v1. The status filter runs locally and preserves row order.

For an HTTP client, the equivalent example passes the bearer header to `curl` on stdin.

```sh
orbmux_api_get() {
  jq -er '"Authorization: Bearer " + .token' "$grant" |
    curl --disable --noproxy '*' --silent --show-error --fail-with-body \
      --header @- "http://$listen/api/v1/$1"
}

capabilities=$(orbmux_api_get capabilities) &&
  printf '%s\n' "$capabilities" |
    jq -e '.version == 1 and (.data.operations | index("threads.list") != null)' >/dev/null &&
  threads=$(orbmux_api_get threads) &&
  printf '%s\n' "$threads" |
    jq -r 'if .version != 1 then error("Unsupported API version") else .data.threads[] end
           | select(.online and .status == "waiting_for_you")
           | [.thread, .pending_request, .thread_name] | @tsv'
```

Each matching line gives the full thread address, request kind and public title. An empty list prints nothing. Use the full address to distinguish threads with the same local ID on different hosts.

## Follow thread events

To see what already needs attention and keep watching while the dashboard is closed, start a snapshot subscription. Use `listen` and `grant` from [the workspace grant](#grant-access-to-one-workspace).

```sh
orbmux events subscribe --snapshot --format jsonl \
  --address "$listen" --grant-file "$grant"
```

The first line contains `data.threads` and a matching `data.cursor`. Each subsequent line describes a change. For example, a notification service can initially check every online row for `waiting_for_you`, then watch for `request.pending`. Stop the command with Ctrl+C.

Choose exactly one starting point. The CLI flushes a complete JSON object per line. The default format is `jsonl`.

| CLI option | First record | What follows |
| --- | --- | --- |
| `--snapshot` | `snapshot` with active threads and their continuation cursor | Changes after that snapshot |
| `--live` | `ready` with the current cursor | New changes only |
| `--after "$cursor"` | `ready` with the supplied cursor | Missed changes strictly after that cursor, then new ones |

Save each `data.cursor` **after** applying the record, including the initial snapshot. To resume, set `cursor` to the last saved value and reconnect to the same daemon.

```sh
orbmux events subscribe --after "$cursor" \
  --address "$listen" --grant-file "$grant"
```

The same change keeps its `data.id` and cursor on replay. Use the ID to ignore duplicates if processing finished before the cursor was saved. A connection loss exits with 7. The CLI leaves reconnection to the script. On **exit 9**, start again with `--snapshot` and replace the saved view. The daemon keeps the latest **1,024 changes** across all scopes in memory. Restarting it, losing an unambiguous host view or falling behind that window invalidates old cursors.

New observers and readers can subscribe. For a stream-only grant use `--preset custom --allow events.subscribe`. This includes the snapshot of public rows. Calling `threads list` separately requires `threads.list`. If an older grant lacks subscription permission, issue a new one. The daemon checks the grant and current scope for each delivery, including replay. Workspace edits alone generate no events. Take a fresh snapshot after changing membership to refresh unchanged rows. Revoking the grant ends even an idle subscription with exit 3.

## Compose from stdin

Select an idle thread running on this orb. Replace `devbox/default` with its full address. As the operator, issue a grant that can only discover its rights and prepare drafts. Use the loopback address in `listen` from the [workspace example](#grant-access-to-one-workspace).

```sh
thread=devbox/default
draft_grant=$(mktemp "$HOME/.orbmux-draft.XXXXXXXX") &&
  orbmux integration grant selection --scope "thread:$thread" \
    --preset custom --allow prompts.compose > "$draft_grant"
```

The editor or script needs only the target, address and grant file. A selection piped into this command becomes a saved draft in the thread.

```sh
printf '%s\n' 'Review the change.' 'Check the error path first.' |
  orbmux compose --stdin --thread "$thread" \
    --address "$listen" --grant-file "$draft_grant"
```

The receipt identifies the thread in `data.thread` and sets `data.state` to `draft`. Review the text on the dashboard or with the private operator command `orbmux --thread "$thread" status`. Only after review, use the existing operator command `orbmux --thread "$thread" send` to send that saved draft. Ctrl+G keeps its external editor workflow.

As an operator you can also run `git diff | orbmux compose --stdin` to prepare a draft in the configured thread. Composition and submission preserve whitespace, Unicode and trailing line endings. Input must contain non-whitespace text and fit in 16,384 UTF-8 bytes.

### Read replies and submit new work

Use `orbmux conversation --thread "$thread"` to read submitted messages. A scoped reader adds `--address "$listen" --grant-file "$reader_grant"` with a reader grant issued on this orb. Give an integration both read and write access only when needed, using repeated `--allow` options on a custom grant.

To queue a **new turn** on an idle thread, a client with `prompts.submit` can pipe new text into `orbmux submit --stdin --thread "$thread"`. Include the address and grant file for scoped access. Every submission and every scoped conversation or prompt command needs a target. Supply `--thread HOST/ID` or [select a buffer or project binding](#bind-a-checkout-to-a-thread). Only operator conversation and composition can default to the configured thread.

A new compose or submit request stops if there is a saved draft, active turn, queued input, human stop, outstanding request or result awaiting review. Existing operator actions handle those decisions. For a remote thread, use an [authorized mesh route](#connect-two-orbs) or connect to its execution orb with a grant issued there. Dashboard links alone do not authorize v1 conversation or prompt actions.

### Retry a prompt safely

**Give each new action a fresh UUID before the first attempt.** Use `--operation-id` with `compose` or `submit` when a lost reply would leave you unsure whether Orbmux accepted the prompt. Save the ID, thread address and exact input together. For a [bound target](#bind-a-checkout-to-a-thread), also keep the original pin and check that the project still resolves to it before retrying. This operator example starts a turn on an idle thread.

Run this setup once per new submission. Protect the directory because it contains your prompt.

```sh
request=$(mktemp -d) &&
  uuidgen > "$request/id" &&
  printf '%s\n' devbox/default > "$request/thread" &&
  printf '%s' 'Run both suites' > "$request/prompt"
```

Run the following command to submit. If you lose the reply, repeat **only this command** with the same files on the same orb.

```sh
orbmux submit --thread "$(cat "$request/thread")" \
  --operation-id "$(cat "$request/id")" --stdin < "$request/prompt"
```

A successful receipt echoes the ID in `data.operation_id`. Repeating the request returns the original `queued` receipt even if the worker has finished. The thread gets one turn. For `compose`, the original `draft` receipt remains valid after an operator edits, sends or clears that draft. Repeating the operation leaves the current draft alone. Use a new ID to request a new action.

The ID binds the action, exact text including final newlines, thread address, owning session and execution orb identity. Reuse with changed input or destination produces `operation_conflict` on an orb that has recorded the ID. Each attempt still needs current permission and an active target. Independent orbs have separate catalogs. Keep the same destination when retrying, even if a different path serves it.

[Mesh failover](#get-apiv1routes) can try one alternative path for a request with an ID. The CLI itself sends a single request. Without an ID, check the thread before repeating a write after a lost reply.

### Script exit codes

Single-response commands print one JSON response on success. A subscription prints a sequence of JSON lines. If it fails, records already written remain valid. All v1 commands report failures on stderr and leave stdout empty if they fail before delivering any data. Existing operator commands keep their own behavior.

| Exit | Meaning |
| --- | --- |
| 0 | Success, including an empty list |
| 2 | Invalid usage, configuration, target syntax or input |
| 3 | Unreadable, invalid or revoked credentials |
| 4 | Operation absent from discovery, denied or rejected by queue policy |
| 5 | Thread, binding or queue item unavailable on this orb or outside the grant |
| 6 | Conflicting operation ID, changed binding, thread or queue state conflict, ambiguous host or profile identity mismatch |
| 7 | Unavailable route, transport error or timeout |
| 8 | Incompatible or malformed protocol response, or server error |
| 9 | Cursor expired or unknown. Refresh with `--snapshot` |

A timeout can occur after the daemon saves or queues input. [Retry with the original operation ID](#retry-a-prompt-safely) if you supplied one.

## Bind a checkout to a thread

Open the same Git checkout in two editors and point both at the same running orb. As the operator, choose an active thread from `orbmux threads list`. It can run locally or on an [authorized mesh destination](#connect-two-orbs). Replace `devbox/default` with its address and run this once from the checkout.

```sh
project=$PWD
thread=devbox/default
orbmux bindings set --project "$project" --thread "$thread"
```

In either editor, run `orbmux bindings resolve --project .` from the root or any subdirectory. Check `data.thread` and `data.session`. Run `orbmux conversation --project .` to read that thread. The orb remembers the choice across restarts. Choosing a thread leaves the worker's working directory unchanged.

The CLI identifies the checkout locally. Symlink aliases and branch changes keep the same binding. Separate clones and linked worktrees have independent bindings. Moving or replacing a checkout or changing its filesystem identity can require a new binding. Use an existing directory inside a Git working tree. A bare repository or plain directory cannot supply a project key.

### Override one buffer

Choose another active thread for the current buffer. Save the returned `data.binding` string in that buffer's local state. Here a shell variable stands in for the editor's storage.

```sh
other=devbox/review
pin=$(orbmux bindings resolve --thread "$other" | jq -er .data.binding) &&
  orbmux conversation --buffer "$pin" --project .
```

Pass `--buffer "$pin"` with each action on that buffer. For example, `printf '%s' 'Review this file' | orbmux compose --stdin --buffer "$pin"` prepares an unsent draft. Discard the pin to use the project's thread again. Only the operator can replace the shared choice with `bindings set` or remove it with `orbmux bindings clear --project .`. Clearing a project leaves independent buffer pins intact.

`bindings resolve`, `conversation`, `compose --stdin` and `submit --stdin` use the first supplied selector in this order.

| Priority | Selector | Target |
| --- | --- | --- |
| 1 | `--thread HOST/ID` | Explicit thread |
| 2 | `--buffer PIN` | Thread pinned by this buffer |
| 3 | `--project DIR` | Shared binding for this checkout |

Lower-priority selectors are ignored. The CLI resolves a binding before reading stdin. If the chosen target is missing, stale or ambiguous, **keep the input in the editor** and ask the user to choose again. Never drop a failed selector and retry on the next target. Without a selector, only operator conversation and composition can use the configured default thread. The CLI never searches the current directory for a binding unless you pass `--project`.

### Give an editor scoped access

An editor can resolve the project and prepare drafts on one thread with this custom grant. Use `listen` from the [workspace example](#grant-access-to-one-workspace) and `project` and `thread` from the setup above.

```sh
editor_grant=$(mktemp "$HOME/.orbmux-editor.XXXXXXXX") &&
  orbmux integration grant project-editor --scope "thread:$thread" \
    --preset custom --allow bindings.resolve --allow prompts.compose > "$editor_grant" &&
  orbmux bindings resolve --project "$project" \
    --address "$listen" --grant-file "$editor_grant"
```

Pass the same address and grant file to `compose`. Issue a separate grant per editor. Resolution checks the current scope and needs no `threads.list`. Bound actions also need their usual operation. A direct `--thread` action requires only that operation. The `bindings resolve` command always requires `bindings.resolve`.

### Bindings API

Send JSON to the origin. The CLI derives `project` locally as 64 lowercase hexadecimal characters. Obtain it from `bindings set` for direct API use. Lookup sends no checkout path, filename, buffer contents or draft text. A pin has the form `HOST/ID@<64 lowercase hex characters>`. Treat it as opaque. It identifies the original catalog, orb, execution host, thread and owning session and grants no access.

| Endpoint | JSON fields | Access |
| --- | --- | --- |
| `POST /api/v1/bindings/set` | `project`, `thread` | Operator |
| `POST /api/v1/bindings/clear` | `project` | Operator |
| `POST /api/v1/bindings/resolve` | Exactly one of `project`, `binding` or `thread` | `bindings.resolve` |

Set and resolve return HTTP 200 with `data.thread`, `data.session`, `data.binding` and `data.source` (`project`, `buffer` or `explicit`). Set and project resolution also return `data.project`. Clear returns `data.project` and `data.cleared` set to true.

Keep the returned `thread`, `binding` and, for project selection, `project` together. Pass them as top-level JSON fields on `compose` and `submit` or individual query parameters on `conversation`. The origin checks the selection again at the action and removes the pin and project key before forwarding over the mesh. A route change to the same destination preserves the binding.

Missing or inaccessible bindings produce `binding_unavailable` (HTTP 404, exit 5). A changed pin or project mapping can produce `binding_conflict` (HTTP 409, exit 6).

## Get Wayland notifications

Run [notify_waiting.py](../examples/notify_waiting.py) in a terminal in your Wayland session. It uses Python 3, the `orbmux` CLI and `notify-send` from libnotify. Start your desktop's notification service first. The terminal preview only needs Python and Orbmux.

From the Orbmux source directory, choose a thread you want to watch. These setup commands use `jq` and the default operator config. Keep the grant file private.

```sh
export ORBMUX_EXAMPLES="$PWD/examples"
config="${XDG_CONFIG_HOME:-$HOME/.config}/orbmux/orb.json"
thread=devbox/default
listen=$(jq -er .listen "$config") &&
  watch_grant=$(mktemp "$HOME/.orbmux-attention.XXXXXXXX") &&
  orbmux integration grant attention --scope "thread:$thread" \
    --preset custom --allow events.subscribe > "$watch_grant"
```

Start the watcher. Add `--dry-run` to print the same alerts in the terminal. Stop it with Ctrl+C.

```sh
python3 "$ORBMUX_EXAMPLES/notify_waiting.py" \
  --address "$listen" --grant-file "$watch_grant"
```

An alert such as **devbox/default needs approval** tells you which address to find when you switch back from tmux. The watcher leaves focus alone. It never opens a thread, sends a decision or displays titles, prompt text or request details. The address itself may appear on the lock screen.

The [subscription](#follow-thread-events) starts with currently waiting online threads. Each thread alerts once until it leaves the waiting state or disappears. A route change or rename alone produces no new alert. The watcher keeps its cursor and alert history in memory, retries a lost connection with a delay of up to 30 seconds and refreshes the snapshot after cursor expiry. Starting a new watcher alerts for current requests again. Run `orbmux integration revoke attention` to stop access.

## Pipe an editor selection into a draft

Use [compose-selection.sh](../examples/compose-selection.sh) with any editor that can pipe selected text to an external command. It expects a POSIX shell and `orbmux` on PATH. It writes the CLI's JSON receipt to stdout. **Keep the selection in your editor.** The receipt contains no copy of the input.

Use the same `ORBMUX_EXAMPLES`, `listen` and `thread` as above. Pick an idle thread and run the following from the Git checkout you want to [bind](#bind-a-checkout-to-a-thread). The first command sets the shared project target for all editors. This separate grant permits lookup and draft creation on that thread.

```sh
orbmux bindings set --project . --thread "$thread" &&
  ORBMUX_EDITOR_GRANT=$(mktemp "$HOME/.orbmux-selection.XXXXXXXX") &&
  orbmux integration grant selection --scope "thread:$thread" --preset custom \
    --allow bindings.resolve --allow prompts.compose > "$ORBMUX_EDITOR_GRANT" &&
  export ORBMUX_ADDRESS="$listen" ORBMUX_EDITOR_GRANT
```

Start the editor from this shell so it inherits the settings. Set its working directory to the checkout or pass the absolute checkout directory instead of `.`.

- **Vim or Neovim** — select lines, press `:` and enter `write !sh "$ORBMUX_EXAMPLES/compose-selection.sh" --project .` after the visual range. The command sends whole lines. Use `:%write !sh "$ORBMUX_EXAMPLES/compose-selection.sh" --project .` for the whole buffer.
- **Emacs** — select a region, press `M-|` and enter `sh "$ORBMUX_EXAMPLES/compose-selection.sh" --project .` without a prefix argument.
- **Other editors** — run that same shell command with the selection on stdin and show its output in a separate panel. Keep text out of command arguments.

The command requires one selector. Replace `--project .` with `--buffer "$pin"` for a [saved buffer pin](#override-one-buffer) or `--thread "$thread"` for an explicit address. The target must still be in the grant's scope. A stale selection or an existing draft stops the command. Check the [exit code](#script-exit-codes) and retain your text if it fails.

A successful receipt shows `data.state` as `draft`. Review the draft in Orbmux before sending. Ctrl+G continues to open the external editor as usual. Run `orbmux integration revoke selection` to retire the editor grant.

## Repeat the external integration checks

From the Orbmux source directory, run the examples against private test orbs and scripted workers. These checks require no desktop, personal credentials or running dashboard.

```sh
cargo test --locked --test external_examples
cargo test --locked --test mesh_routing external_integration_acceptance
```

The first command captures the arguments passed to a stand-in for `notify-send` and checks the editor pipe against a real daemon. The [four-orb exercise](../tests/mesh_routing/external.rs) runs the watcher in terminal mode, switches relays, checks access restrictions and queues work with a separate sender. It restarts the origin, confirms the review hold, drops an accepted reply and verifies that the alternate route produces one worker turn. Finally it checks that revoking the observer blocks replay.

## Review and revoke access

`orbmux integration list` prints a JSON array of grants without tokens or their digests. Orbmux stores only grant metadata and token digests in `integrations.json` beside the orb config.

Run `orbmux integration revoke notify` to stop access on the next request, including after a daemon restart. An authorized thread read can finish. Prompt writes recheck the grant after receiving the body. Plugin data operations also check the grant before returning a result. If you lose the token or need a different scope, revoke the grant and issue a new one. Reusing the name generates a fresh token.

## GET /api/v1/capabilities

Send `Authorization: Bearer <token>` with each request. Check `data.operations` for operations available to this token. Discovery and listing reject query parameters. Successful requests return HTTP 200. Single responses use `application/json` and event subscriptions use `application/x-ndjson`. This is the operator response on an orb without mesh configuration.

```json
{"version":1,"data":{"operations":["capabilities.read","threads.list","conversations.read","prompts.compose","prompts.submit","events.subscribe","bindings.resolve"],"prompt_operation_ids":true,"binding_management":true}}
```

Callers with `prompts.compose` or `prompts.submit` receive `data.prompt_operation_ids` set to true. The CLI checks this flag before sending a prompt with an ID. If an older daemon lacks support, the CLI exits with 8 and sends no text.

Look for `bindings.resolve` in `data.operations` before using a checkout or buffer binding. Only the operator receives `data.binding_management` set to true for `bindings set` and `bindings clear`.

For thread grants, an orb with `mesh` configured also returns `data.orb` with its `host` and stable UUID `id`. Look for `routes.read` in `data.operations` before requesting routes and `queue.manage` before using the offline queue. Both operations require mesh configuration. The operations describe this connection. A remote action must also pass each relay's checks.

A [plugin storage grant](#plugin-data-api) returns the storage authority's UUID in `data.orb.id` even when mesh is disabled. Compare this with the reviewed `plugin_data.daemon_id` from the grant file.

## GET /api/v1/threads

The daemon lists active threads within the caller's scope, sorted by full thread address. In this example, `devbox` runs the thread and `buildbox` owns the session.

```json
{
  "version": 1,
  "data": {
    "threads": [
      {
        "thread": "devbox/review",
        "session": "buildbox/feature",
        "thread_name": "OAuth callback",
        "status": "waiting_for_you",
        "provider": "codex",
        "pending_request": "approval",
        "online": true
      }
    ]
  }
}
```

Every row has all seven fields. When no threads qualify, `data.threads` is an empty array.

| Field | Type | Meaning |
| --- | --- | --- |
| `thread` | string | Execution address in `host/id` form. |
| `session` | string | Owning session in `host/id` form. |
| `thread_name` | string | Verified public title or `Thread ` followed by up to the first eight characters of the thread ID. |
| `status` | string | Current or last observed thread state. |
| `provider` | string or null | Agent provider, when known. |
| `pending_request` | string or null | `question`, `approval` or null when no request is pending. |
| `online` | boolean | Last observed connectivity of the execution host. |

The initial statuses are `parked`, `working`, `waiting_for_you`, `turn_finished`, `failed`, `interrupted`, `ready_for_review` and `done`. Treat unknown statuses as informational.

The execution host must confirm a public title matching this exact thread and its current name. Otherwise the daemon uses the neutral label, even if an automatic title came from a draft that was later sent. Discovery and listing omit draft bodies, conversation content, request text, checkout paths, credentials and routing details.

### Freshness and visibility

The list excludes archived threads and threads in known archived sessions. An active thread can appear before its owner publishes its session. Reading the list never changes sessions, updates the host cache or triggers a remote poll.

The daemon combines its local catalog with the last validated observations from background polling. After startup, a remote branch may be absent until its first successful poll. Connectivity can lag a disconnect. The operator host tree keeps last-known rows from an unreachable branch with `online` set to false. [Mesh observations expire](#get-apiv1routes). Treat offline rows as historical.

## GET /api/v1/events

Requires `events.subscribe`. Supply exactly one query parameter, either `mode=live`, `mode=snapshot` or `after=CURSOR`. URL-encode the opaque cursor. The [CLI modes](#follow-thread-events) correspond to the same starting points. Each nonblank line is a v1 envelope. Ignore blank heartbeat lines, which the daemon sends about once per idle second. The CLI skips them and limits each line to 64 MiB with a 30-second idle timeout.

Each change has `data.kind`, `data.id`, `data.cursor` and the full `data.thread` address. Except for removals, `data.row` is the updated seven-field thread summary. Replace the row for that address or remove it on `thread.removed`.

```jsonl
{"version":1,"data":{"kind":"ready","cursor":"44ad7223-b49a-42dc-b409-d70683b78aa8"}}
{"version":1,"data":{"kind":"request.pending","id":"4fc2cf4d-5987-40ea-912b-89ab62a12d83","cursor":"935161d4-8a4d-48e1-a141-4faf1574b2cb","thread":"devbox/review","row":{"thread":"devbox/review","session":"buildbox/feature","thread_name":"OAuth callback","status":"waiting_for_you","provider":"codex","pending_request":"approval","online":true}}}
```

| Change kind | Meaning |
| --- | --- |
| `thread.created` | A thread entered the active list, including on restore or first discovery. |
| `thread.removed` | A thread left the list, including when its session was archived. |
| `thread.updated` | Public metadata or status changed, such as a rename. |
| `thread.connectivity` | The execution host's observed connectivity changed for this thread. |
| `turn.started`, `turn.finished` | The daemon observed a turn begin or end. |
| `request.pending` | A new approval or question needs attention. Only the kind is included. |
| `result.submitted` | A new result was submitted, including a revision while already awaiting review. |

The daemon orders changes by local commit or host observation. A single save can produce multiple changes with the same final row, such as `result.submitted` followed by `turn.finished`. The host tree and mesh supply periodic observations. Remote transitions between polls can be missed. The stream omits message text, draft bodies, unverified titles, tool activity and individual text deltas. A reader with `conversations.read` can [fetch completed replies](#get-apiv1conversation) from the execution orb.

An error before the stream starts uses the HTTP status and JSON envelope below. After streaming starts, the daemon sends one terminal error envelope and closes the stream. Treat an unexpected end as a disconnect. A cursor only identifies a position. Every connection needs its own valid credentials.

## GET /api/v1/conversation

Supply one `thread` query parameter, for example `?thread=devbox/default`. For a [bound target](#bindings-api), also pass `binding` and, for a checkout, `project`. Requires `conversations.read`. The response has `data.thread` and a `data.messages` array in turn order. Each message has a string `turn_id`, a `role` of `user`, `assistant` or `result`, and string `text`. An empty conversation returns an empty array.

The daemon includes verified user prompts once a turn starts, completed assistant messages and submitted results. It omits unverified history, provider commands, tool events, request records, drafts and queued input. Messages and results may themselves contain sensitive text.

## POST /api/v1/compose and POST /api/v1/submit

Use `Content-Type: application/json` and a body such as `{"thread":"devbox/default","text":"Review the change."}`. Both fields are required. For a [bound target](#bindings-api), include `binding` and, for a checkout, `project` in the same object. To [retry safely](#retry-a-prompt-safely), add `operation_id` as a nonzero UUID string. On success the matching UUID appears in `data.operation_id`. A null or malformed ID, unknown field or query parameter produces `invalid_request`. The [stdin rules](#compose-from-stdin) apply to the decoded text.

| Endpoint | Required operation | Receipt |
| --- | --- | --- |
| `/api/v1/compose` | `prompts.compose` | `{"version":1,"data":{"thread":"devbox/default","state":"draft"}}` |
| `/api/v1/submit` | `prompts.submit` | `{"version":1,"data":{"thread":"devbox/default","state":"queued"}}` |

A `queued` receipt from `submit` confirms the execution orb accepted the input. The worker can still fail. This receipt is separate from the [offline queue](#queue-work-while-offline) on the origin.

The execution orb saves the operation fingerprint in the same checkpoint as the draft or queued input. Relays save a fingerprint before forwarding and always ask the execution orb for confirmation. These records contain no prompt body. They remain in the catalog across restarts and grow with each new operation ID. Restoring an older backup can remove records for later submissions.

## Errors and compatibility

Each v1 JSON object contains integer `version` 1 and exactly one of `data` or `error`. Use the HTTP status and `error.code` in programs. The message is for people.

```json
{"version":1,"error":{"code":"unauthorized","message":"Authentication required"}}
```

| HTTP status | Stable code | Meaning |
| --- | --- | --- |
| 400 | `invalid_request` | Check query parameters, target syntax, JSON fields and text limits. |
| 401 | `unauthorized` | The token is missing, invalid or revoked. |
| 403 | `forbidden` | The token lacks permission or the plugin binding has changed, expired or lost its authority. |
| 403 | `queue_rejected` | The origin's policy rejects new work or release for this host. |
| 404 | `thread_unavailable` | The target is unknown, archived or outside scope. |
| 404 | `binding_unavailable` | The binding or its target is missing or outside the caller's scope. |
| 404 | `queue_unavailable` | The remote target is unknown or ineligible, or the item is absent or outside this caller's access. |
| 409 | `binding_conflict` | The pin or project mapping no longer matches. Keep the input and ask the user to select a target. |
| 409 | `operation_conflict` | An operation ID is reserved by the queue or already bound to different input, lifetime, action or destination. |
| 409 | `queue_conflict` | The item's current state or expiry prevents this action. List the queue again. |
| 409 | `thread_conflict` | The thread has existing work or needs an operator decision. |
| 409 | `ambiguous_host` | Host identities conflict or the endpoint does not match the pinned UUID. |
| 410 | `cursor_expired` | Resume is unavailable. Request a new snapshot. |
| 500 | `internal_error` | The serving orb could not read permissions or workspace membership, assemble the snapshot or save a change. |
| 503 | `route_unavailable` | Delivery could not be confirmed. Preserve the original operation ID when retrying. |

Errors never return partial lists. Unknown paths or unsupported major versions can return HTTP 404. Unsupported methods such as `POST /api/v1/threads` return HTTP 405. These responses can be outside the JSON format. Never fall back to a privileged legacy route.

Check the major version before reading data. Ignore extra fields and unknown operations within v1. Changes to required types or meanings need a new major version.

## Connect two orbs

The CLI starts with your local orb. Give it a mesh link to reach a thread on another orb through the public API. The execution orb still owns the thread, its drafts and its worker. The [dashboard host tree](../README.md#place-a-thread-on-a-descendant) and its private operator commands work independently.

This example runs `laptop` and `devbox` on one machine. The configs use Codex, but the read-only example starts no agent. Create two private directories named `laptop` and `devbox` under a fresh directory. Run the commands from that directory.

Use a different private random control token in each file. For your own deployment, generate a unique nonzero UUID for each `mesh.id` with `uuidgen`. Keep it across restarts and use the same UUID wherever a link names that host.

Save the execution orb as `devbox/orb.json`. Its host name is the part of `thread` before the slash. It needs no outgoing links.

```json
{
  "thread": "devbox/main",
  "listen": "127.0.0.1:7442",
  "provider": "codex",
  "control_token": "replace-with-private-devbox-token",
  "mesh": { "id": "a1b838f3-8215-43bd-8f33-ea86b5fbe94a" }
}
```

Issue a grant **on the receiving orb**. Give the file only to its immediate neighbor. This link can discover one thread and read its conversation.

```sh
umask 077
orbmux -c devbox/orb.json integration grant from-laptop \
  --scope thread:devbox/main --preset custom \
  --allow routes.read --allow threads.list --allow conversations.read \
  > laptop/devbox.grant
```

Save the following as `laptop/orb.json`. Each link pins a host name and UUID to a fixed loopback endpoint. A relative `grant_file` resolves beside this config. For separate machines use the local end of an authenticated connection such as an existing SSH forward.

```json
{
  "thread": "laptop/main",
  "listen": "127.0.0.1:7441",
  "provider": "codex",
  "control_token": "replace-with-private-laptop-token",
  "mesh": {
    "id": "b6ebeecd-a340-4de4-82dc-aa63a98fea24",
    "links": [{
      "host": "devbox",
      "id": "a1b838f3-8215-43bd-8f33-ea86b5fbe94a",
      "address": "127.0.0.1:7442",
      "grant_file": "devbox.grant"
    }]
  }
}
```

Run `orbmux -c devbox/orb.json serve` and `orbmux -c laptop/orb.json serve` in separate terminals. Once both are running, inspect the route on `laptop`. If the first poll hasn't finished, the filtered list can be empty. Wait for `online` to become true before reading the conversation.

```sh
orbmux -c laptop/orb.json routes --host devbox
orbmux -c laptop/orb.json threads list
orbmux -c laptop/orb.json conversation --thread devbox/main
```

For a path through `buildbox`, configure `laptop` to link to `buildbox` and `buildbox` to link to `devbox`. Issue separate grants on `buildbox` and `devbox`, both scoped to `devbox/main` in this example. Each link needs `routes.read` and `threads.list` for discovery, plus the operation being requested. For example, to prepare drafts through the relay, grant `prompts.compose` on both links and to the calling integration. Starting a new turn requires `prompts.submit`.

The same public conversation, compose and submit endpoints handle local and routed requests. Each relay checks the selected path, thread, session, scope and operation, then uses its own grant for the next hop. A denial stops the request even if a different path has broader permissions.

Choose relays you trust with prompt and conversation text. The caller's token stays on the first connection. Links give no access to private operator endpoints.

## GET /api/v1/routes

Requires `routes.read`. Use `orbmux routes` to see all visible destinations, or `orbmux routes --host devbox` to filter the response locally. Send no query parameters. Here is the matching row from the two-orb example.

```json
{
  "version": 1,
  "data": {
    "routes": [{
      "host": "devbox",
      "id": "a1b838f3-8215-43bd-8f33-ea86b5fbe94a",
      "online": true,
      "selected": ["laptop", "devbox"],
      "paths": [{ "path": ["laptop", "devbox"], "online": true }]
    }]
  }
}
```

Each destination appears once. `paths` lists observed host sequences and their connectivity. `selected` is the shortest authorized online path, with ties broken by host names in lexicographic order. With no online path, `selected` is null. A second path to the same host and UUID adds no duplicate thread to `threads list`. Conflicting identities produce `ambiguous_host`. Routes expose no socket addresses, filesystem paths or credentials.

Orbs poll their configured neighbors with the internal `GET /api/v1/mesh` discovery request. They exchange validated host identities, paths and scoped thread summaries. Each neighbor advertises its best online path per destination. A path can include up to eight hops and cannot repeat a host. If a link loses connectivity, the receiving orb marks its last observations offline and removes them five seconds after the last successful poll. Invalid responses and revoked grants withdraw the affected paths when detected.

An orb accepts up to 32 outgoing links and tracks up to 512 destinations including itself. Discovery responses are limited to 4 MiB. A relayed conversation over 16 MiB requires a direct read from the execution orb.

**Failover uses the original operation ID.** For a [prompt with an ID](#retry-a-prompt-safely), the first orb can try one other online neighbor after a lost connection, timeout or retryable `route_unavailable` response. Each attempt has a two-second network budget at that orb. The alternate must expose the same thread, session and execution UUID. Each hop checks support and permissions again. Denial, conflict, changed routing conditions, unsupported peers and malformed replies stop the request. A terminal route error carries `error.retryable` set to false.

Intermediate relays stick to the selected path. A failed `compose` or `submit` never creates an [offline queue item](#queue-work-while-offline). To [resume events](#follow-thread-events) after a relay changes, use the saved cursor on the same serving daemon. A path change alone creates no thread event.

## Connect directly with a profile

To reach `devbox` without going through `laptop`, issue a separate grant on `devbox`. A direct client only needs the operations it uses. This example lets the client read one conversation.

```sh
umask 077
orbmux -c devbox/orb.json integration grant direct-reader \
  --scope thread:devbox/main --preset custom --allow conversations.read \
  > direct-reader.grant
```

Save `devbox.json` beside `direct-reader.grant`. The profile uses the same fields as a single mesh link. The grant path is relative to the profile file.

```json
{
  "host": "devbox",
  "id": "a1b838f3-8215-43bd-8f33-ea86b5fbe94a",
  "address": "127.0.0.1:7442",
  "grant_file": "direct-reader.grant"
}
```

```sh
orbmux capabilities --profile devbox.json
orbmux conversation --profile devbox.json --thread devbox/main
```

Use `--profile FILE` in place of `--address` and `--grant-file` for scoped commands. The operator-only `bindings set`, `bindings clear` and `queue show` require local configuration. Binding resolution, conversation and prompt commands must target a thread on the profile's host. For queue commands the profile pins the origin that holds the queue. The target of `queue add` runs on another orb. The CLI sends `x-orbmux-expected-id` with the pinned UUID on every request, including subscriptions. Before sending prompt text, it verifies that the host and UUID in `data.orb` match the profile. A missing or mismatched identity stops the command. Selecting a profile leaves the local routing table unchanged and never falls back to operator access.

## Authorize shared plugin storage

Use a separate grant for each source and destination. The operator chooses a concrete workspace on one daemon or grants daemon-wide storage. A view stays pinned as focus moves. An all-workspaces view still needs an explicit destination. Ordinary grants, the operator control token and mesh links cannot read or change plugin records.

### Give a board access to Release

This example runs the daemon and client under one local account. Create the **Release** workspace, load the [cards.lua example](plugins.md#open-a-shared-storage-view) as a personal plugin and run the commands below. Use the same client profile that will open the board. The daemon needs to be running for the capabilities check.

```sh
umask 077
config="${XDG_CONFIG_HOME:-$HOME/.config}/orbmux/orb.json"
source_id=$(orbmux plug storage-id cards.lua) &&
  dir=$(mktemp -d "$HOME/.orbmux-board.XXXXXXXX") &&
  orbmux -c "$config" integration grant release-board \
    --scope workspace:Release --preset custom \
    --source "$source_id" --namespace cards --ttl 3600 \
    --allow plugin-data.read --allow plugin-data.write > "$dir/board.grant" &&
  jq -n --slurpfile config "$config" --slurpfile grant "$dir/board.grant" \
    '{host:($config[0].thread | split("/")[0]), id:$grant[0].plugin_data.daemon_id,
      address:$config[0].listen, grant_file:"board.grant"}' > "$dir/board.json" &&
  orbmux capabilities --profile "$dir/board.json" &&
  printf ':Plug storage cards.lua board %s/board.json\n' "$dir"
```

Run the printed command in the client. A relative profile path starts in the Orbmux configuration directory. Review the source and dependencies, daemon, workspace, namespace, rights, grant epoch and expiry. Scroll with `j` and `k`. Press `y` to accept the available rights, `r` for read-only access in this view or Esc to decline. Press `q` to close the view. Each review starts a separate Lua instance. Shared data stays outside logs, the debugger, local preferences and reload snapshots.

For another machine, obtain the source ID on the client and issue the grant on the selected daemon. Keep both files private on the client, with the grant at mode 0600 or 0400. Use a fixed loopback address that reaches this daemon directly. The `grant_file` path resolves relative to the profile. Lua receives no credential. Replacing either file requires a new review.

### Choose the source, scope and permissions

- `orbmux plug storage-id NAME` prints `local:UUID` for an approved directory, `personal:UUID` for a personal script or `git:URL` for an approved Git installation. Git upgrades retain their repository identity. Each new commit still needs local approval.
- Choose a namespace of 1–100 ASCII letters, digits, dots, underscores or hyphens. To share existing records with a different checkout, review its ID and issue a **separate** grant for that ID with the same scope and namespace plus `--share`. Revoking a grant preserves records and namespace ownership.
- Use `--scope workspace:Release` for `orb.storage.workspace` or `--scope daemon` for `orb.storage.daemon`. These stores are separate even when their namespaces match. Each workspace name can use up to 256 UTF-8 bytes.
- Omit `--allow plugin-data.write` for a reader. Writes require read access to that exact binding. Combining these operations with thread or relay operations fails. `--ttl` accepts 1–31,536,000 seconds and defaults to 86,400.

Run `orbmux integration read-only release-board` to stop writes while keeping existing read access. Run `orbmux integration revoke release-board` to end both. The client clears affected output and retires the instance on read loss. Separately authorized views remain open. Reissuing a grant creates a new token and epoch, so old requests cannot use the replacement.

### Identity and migration

The first plugin grant creates `plugin-authority.json` beside `orb.json`. This file retains the storage authority UUID and namespace memberships. Records live under `shared-plugin-data/`. The first grant for a workspace adds a UUID to that entry in `workspaces.json`, preserving its sessions and leaving other entries unchanged. Thread grants continue to use their existing membership rules.

Upgrade all Orbmux binaries that use the same configuration directory before granting workspace access. The grant changes the workspace entry from a session array to an object containing `id` and `sessions`. Older binaries that expect arrays for every entry cannot read the updated file.

The first successful `apply` upgrades that namespace’s `records.json` to version 2. It stores values and receipts together in one checksummed file. Older daemons cannot read an upgraded namespace.

The server checks the recorded name and UUID on each workspace request. A deleted, recreated or ambiguous workspace invalidates the old binding. A missing authority file also blocks access. Requests never create replacement identities. Review the destination again before issuing fresh credentials.

### Plugin data API

Discover `GET /api/v1/capabilities` with the plugin token first. Check `data.plugin_operations` for server support and `data.operations` for current permissions. Verify `data.orb.host`, `data.orb.id` and the complete `data.plugin_data` against the reviewed profile and grant. If support or identity is missing, stop before sending a key or value. Send `x-orbmux-expected-id` with the pinned daemon UUID. The server rejects forwarding headers.

Each request below is an authenticated JSON POST to `/api/v1/plugin-data/` followed by the named action. Include `binding` with an exact copy of the reviewed `plugin_data` object. Its fields are `daemon_id`, `scope`, `workspace_id` (null for daemon scope), `source`, `namespace`, `epoch` and `expires_at` (Unix seconds). Verify the returned `data.binding` before using a result.

| Action | Additional fields | Result |
| --- | --- | --- |
| `authorize` | `operation` of `read`, `watch`, `resume`, `write` or `resolve` | `authorized: true` on success. Write and resolve require both permissions. This only checks permission. |
| `get` | `key` | `status` of `present`, `missing`, `deleted` or `unavailable`. Only present records carry `value`. |
| [`watch`](#watch-shared-keys) | `cursors` with 1–8 distinct keys | `ok` with one update per key, or `unavailable`. Requires read access and `data.plugin_watch` support. |
| `set` | `key`, `value`, `expected_revision` | `committed`, `conflict` or `rejected` with a revision. |
| `delete` | `key`, `expected_revision` | Same result as set. A successful deletion keeps its revision. |
| [`apply`](#recover-a-lost-plugin-receipt) | `key`, `expected_revision`, `operation_id`, `issued_at` and optional `value` | A receipt for an edit that can be retried. Requires both permissions and `data.plugin_receipts` support. |

Use revision 0 for a never-written key. Each successful mutation advances the revision by one. A conflict returns the current revision and leaves the record intact. Read again before retrying. Check `data.status` even after HTTP 200. Unavailable reads and rejections from `set` or `delete` include `data.error`. The [local key and value limits](plugins.md#scope-and-limits) apply per shared namespace. Requests are limited to 64 KiB.

### Watch shared keys

Check for `data.plugin_watch: true` in the authenticated capabilities response before sending any watch keys. Older daemons can support individual reads and writes without supporting watches. A successful `authorize` probe checks the grant only.

Each `POST /api/v1/plugin-data/watch` reads one consistent snapshot of the namespace. Omit `after` or use `null` for the first snapshot of a key. On subsequent polls, send the last revision applied to that key. A change concurrent with the initial snapshot either appears in that snapshot or advances the revision for the next poll.

With the [board grant](#give-a-board-access-to-release), generate a request body to read `reviewed` for the first time and check two keys you already follow.

```sh
jq '{binding: .plugin_data, cursors: [
  {key: "reviewed"},
  {key: "owner", after: 4},
  {key: "notes", after: 2}
]}' "$dir/board.grant"
```

Verify the response version, the full `data.binding` and `data.status == "ok"`. An example `data.updates` array follows.

```json
[
  {"key": "reviewed", "status": "present", "revision": 1, "value": true},
  {"key": "owner", "status": "unchanged", "revision": 4},
  {"key": "notes", "status": "gap", "revision": 6}
]
```

- Match every requested key exactly once before applying any update. `present`, `missing` and `deleted` follow the same rules as `get`. A deletion advances the cursor even though it carries no value.
- `unchanged` confirms the supplied revision. Keep the cached value and skip the callback.
- `gap` means the current revision is neither the supplied revision nor its immediate successor. Keep the prior snapshot marked stale and request that key again without `after`. Apply the newest snapshot, including a deletion. Never advance the cursor from a gap or replace a newer snapshot with an older one.

Poll only while the reviewed view and its grant remain active. Recheck access and identity before delivering the response. Cancel by dropping the cursor and ignoring outstanding replies. The daemon keeps no subscription queue and sends no plugin records through the general thread event stream. The offline prompt queue cannot carry plugin operations.

### Recover a lost plugin receipt

For a queued edit, check `data.plugin_receipts == true` and current read and write permissions before sending `POST /api/v1/plugin-data/apply`. Use a new nonzero UUID for `operation_id` and Unix seconds for `issued_at`. Supply `value` to set the key or omit it to delete. Explicit JSON null is invalid. Save the exact request before sending. If the reply is lost, reauthenticate and repeat the same request, including the original binding, ID and timestamp, before comparing revisions. Never fall back to `set` or `delete` on an uncertain retry.

Verify the echoed `data.binding`, `data.operation_id` and `data.issued_at`. Check `data.status` before using `data.revision`.

| Status | Meaning |
| --- | --- |
| `committed` | The original write succeeded at `expected_revision + 1`. Replaying it returns that revision even after another client has changed the key. |
| `conflict` | This edit did not commit. The returned revision belongs to the current record. Pause this key for review. |
| `rejected` | The value or a quota prevented publication. Preserve the edit. |
| `unavailable` | Publication could be uncertain. Keep the original operation for reconciliation. |
| `expired` or `mismatch` | The timestamp falls outside the accepted window or the ID already belongs to a different request. Stop for review without issuing a new ID. |

Only `committed` and `conflict` report meaningful revisions. Other statuses use zero. Within each namespace the daemon fingerprints the complete binding, ID, timestamp, key, expected revision and payload. It publishes the record and fingerprint together. The limit is 4,096 live receipts per namespace, separate from the record quota. Each receipt lasts seven days from `issued_at`. A full ledger rejects new edits and retains live receipts. The daemon allows up to five minutes of clock skew into the future. Grant expiry or revocation can end access sooner.

To simulate a lost acknowledgement with the [board grant](#give-a-board-access-to-release), use a fresh `demo/receipt` key. This writes one test value. The first call discards the reply. The second uses the same file and should print `true`, confirming revision 1. The token stays out of the saved request and command arguments.

```sh
orbmux_apply_board_edit() {
  orbmux capabilities --profile "$dir/board.json" |
    jq -e --slurpfile edit "$dir/edit.json" '
      .version == 1 and .data.plugin_receipts == true and
      .data.plugin_data == $edit[0].binding and
      (.data.operations | index("plugin-data.write") != null)
    ' >/dev/null || return 1
  jq -er '"Authorization: Bearer " + .token' "$dir/board.grant" |
    curl --disable --noproxy '*' --silent --show-error --fail-with-body \
      --header @- --header "x-orbmux-expected-id: $daemon_id" \
      --header 'Content-Type: application/json' --data-binary "@$dir/edit.json" \
      "http://$listen/api/v1/plugin-data/apply"
}

listen=$(jq -er .address "$dir/board.json") &&
  daemon_id=$(jq -er .id "$dir/board.json") &&
  operation_id=$(uuidgen) &&
  jq --arg id "$operation_id" '{
    binding: .plugin_data, key: "demo/receipt", expected_revision: 0,
    operation_id: $id, issued_at: (now | floor), value: true
  }' "$dir/board.grant" > "$dir/edit.json" &&
  orbmux_apply_board_edit >/dev/null &&
  orbmux_apply_board_edit |
    jq -e --slurpfile edit "$dir/edit.json" '
      .version == 1 and .data.binding == $edit[0].binding and
      .data.operation_id == $edit[0].operation_id and
      .data.issued_at == $edit[0].issued_at and
      .data.status == "committed" and .data.revision == 1
    '
```

## Queue work while offline

Use `orbmux queue add` to save a **new submission** on a running origin while its remote execution orb is unreachable. The default policy holds it for review even when the destination is online. Only explicit submissions enter this queue. Drafts, approvals and ordinary `compose` or `submit` requests stay out of it.

### Save and review a submission

Start with [the two-orb setup](#connect-two-orbs). When issuing the `from-laptop` grant on `devbox`, include `--allow prompts.submit` alongside the existing permissions. Each link needs `routes.read`, `threads.list` and `prompts.submit` for delivery. Verify that `orbmux -c laptop/orb.json threads list` shows `devbox/main` before disconnecting `devbox`. Keep `laptop` running.

The origin needs explicit `mesh` configuration and a previously observed remote thread. Its private `mesh-targets.json` remembers the execution UUID and owning session for up to 4,096 threads across restarts and beyond the five-second route lifetime. If the origin no longer remembers the thread, reconnect before adding work. Delivery requires a live authorized path and the same identities.

Issue a separate grant on `laptop` for the sender. Skip the grant and omit `--address` and `--grant-file` if you run the whole workflow as the local operator with `-c laptop/orb.json`.

```sh
umask 077
queue_grant=$(mktemp) &&
  orbmux -c laptop/orb.json integration grant queue-sender \
    --scope thread:devbox/main --preset custom \
    --allow queue.manage --allow prompts.submit > "$queue_grant"
```

Generate a fresh nonzero UUID once and keep it for this submission. The sender can now save the prompt for one hour.

```sh
id=$(uuidgen)
printf '%s' 'Run both suites' | orbmux queue add --thread devbox/main \
  --operation-id "$id" --stdin --ttl 3600 \
  --address 127.0.0.1:7441 --grant-file "$queue_grant"
```

An integration can list, release or cancel only items it created that still fall within its scope. **The sender can release its own held items.** The operator can manage all items. Only the operator can read retained prompt text through `queue show`. Run it in a private terminal.

```sh
orbmux -c laptop/orb.json queue list
orbmux -c laptop/orb.json queue show --operation-id "$id"
```

To discard the item, use `orbmux -c laptop/orb.json queue cancel --operation-id "$id"`. To **start real work** instead, reconnect `devbox`, wait for its route and release the reviewed item.

```sh
orbmux -c laptop/orb.json queue release --operation-id "$id"
```

Even when the operator releases an integration's item, delivery requires the original grant to remain valid, in scope and authorized for both `queue.manage` and `prompts.submit`. A replacement grant with the same name cannot take over.

### Choose the origin's policy

Set `offline` at the top level of the origin's `orb.json`. The execution host's entry in `offline.hosts` overrides `offline.default`.

```json
{
  "offline": {
    "default": "review",
    "hosts": { "buildbox": "auto", "restricted": "reject" }
  }
}
```

- `review` is the default. New items wait for explicit release.
- `auto` makes new, explicitly queued items eligible for delivery as soon as a route is available. Existing held items stay held.
- `reject` refuses new items and releases for that host. You can still list and cancel unsent items.

Restart the origin to apply changes. Switching from `auto` to `review` or `reject` puts pending items on hold.

### Check delivery

Read `data.state` even after a successful command. If the command loses its reply or release fails, check `queue list` on the same origin. A failed release can leave an item blocked. A missing route before sending leaves a held item on hold.

| State | Meaning and next action |
| --- | --- |
| `held` | Waiting for review. Release or cancel before expiry. |
| `pending` | Eligible for automatic delivery. Cancel before sending begins if needed. |
| `sending` | Delivery has started. Wait for the result. Cancellation is unavailable. |
| `blocked` | Identity or session changed, permission was denied, or the thread has a conflict. Check the target and grants, then explicitly release or cancel. |
| `uncertain` | The reply was lost or the daemon restarted during delivery. The worker may have started. No automatic retry or cancellation is possible. |
| `delivered` | The execution orb accepted the submission. Check the thread for worker progress. |
| `cancelled` | The origin discarded the unsent prompt. |
| `expired` | The submission deadline passed before delivery. |

For `uncertain`, **release the same ID before expiry** to recover the receipt or finish the submission. A new ID risks a second turn. After expiry the item remains visible as `uncertain` without its text. Check the execution thread before deciding whether to submit new work.

The origin stores prompt text in its private catalog until delivery, cancellation or expiry. It keeps metadata and the operation ID across restarts, so the catalog grows with each new item. Protect [backups](../README.md#back-up-or-upgrade-an-orb) that may still contain prompt text.

### Queue API

Send requests to the origin. All endpoints require `queue.manage`. Add and release also require `prompts.submit`. Show requires the operator token.

| CLI | Method and path | Request |
| --- | --- | --- |
| `queue add` | `POST /api/v1/queue` | JSON fields `thread`, `operation_id`, `text` and optional `ttl_seconds` |
| `queue list` | `GET /api/v1/queue` | No body or query parameters |
| `queue show` | `POST /api/v1/queue/show` | JSON field `operation_id` |
| `queue release` | `POST /api/v1/queue/release` | JSON field `operation_id` |
| `queue cancel` | `POST /api/v1/queue/cancel` | JSON field `operation_id` |

Use a remote `HOST/ID`, a nonzero UUID and nonblank UTF-8 text up to 16,384 bytes. The lifetime (`--ttl` or `ttl_seconds`) is 1 to 2,592,000 seconds and defaults to 86,400. Repeating add with the original credentials, ID, thread, exact text and lifetime returns the current item without extending its deadline or reopening it. The origin reserves that ID. An ordinary `submit` cannot reuse it.

The response's `data` contains `operation_id`, `thread`, `session`, `destination_id`, the policy at creation (`policy`), `state` and Unix timestamps `created_at` and `expires_at` in seconds. List returns these rows in `data.items` ordered by creation time then ID. Only show adds `text` while retained and sends `Cache-Control: no-store`. See [errors and compatibility](#errors-and-compatibility) for policy, visibility and state conflicts.
