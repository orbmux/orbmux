# Community plugins and distributions

Phase 9 gives a tmux user two ways to start. Copy one Lua file to get a Kanban board, or install someone’s complete Orbmux setup and return to it with the tmux prefix and `a`. Both paths use [Plug](../../plugins.md#manage-versions-and-recover). A board installed independently must still work after its original distribution disappears.

**Status** · ORB-81 supports [installing from a single declaration](../../plugins.md#install-from-one-copied-lua-file). ORB-82 adds [settings composition](../../plugins.md#how-plug-combines-settings) in the resolver. ORB-83 adds [explicit source and version choices](../../plugins.md#resolve-plugin-source-and-version-conflicts), API checks and clean recovery. ORB-84 adds [reviewed Git configuration installs](../../plugins.md#install-a-git-configuration) and offline startup. ORB-85 adds [interface composition and isolated scripts](../../plugins.md#combine-interfaces-from-distributions). ORB-86 adds [read-only inspection](../../plugins.md#explain-plugin-settings). ORB-87 [reviews effective distribution updates](../../plugins.md#review-distribution-updates). ORB-88 [adds independent tracking and follow](../../plugins.md#update-one-plugin-independently). ORB-89 [restores complete selections](../../plugins.md#recover-a-complete-selection). ORB-90 [ships the sharing walkthrough](../../distribution-sharing.md). ORB-91 [verifies the cross-profile workflow](../../decisions/distribution-workflow.md). All [Phase 9 tasks](../../tasks/community-plugins.md) are complete. The [plugin development milestone](../../tasks/plugin-development.md) still has a separate acceptance exercise open under ORB-80.

## What users control

- Each plugin has its own source, dependencies and release history. A distribution is ordinary Orbmux configuration in a Git repository. Publishing it requires no manifest, registry, build or special author identity.
- Copying a declaration gives the user a local file they can edit. Plug never subscribes that file to its author's configuration updates. A full distribution can receive reviewed upstream updates. Users can combine several in declaration order.
- Personal Lua always has the last word on settings. Override a few options, take complete ownership with `inherit = false`, or disable an entry with `enabled = false`. Resolve conflicting sources and versions explicitly.
- Updating a plugin independently follows its upstream until the user chooses the distribution again. When Alice publishes a setup based on Bob's distribution, installing Alice alone proposes her tested revisions and shows differences from Bob's recommendations.
- The local lock records the versions actually chosen. Credentials, host connections, permissions, approvals, persistent plugin data and private drafts remain local to their existing scopes.

**Scope.** The [Plug guide](../../plugins.md) documents the commands and Lua fields available today.

## 1. Copy a single file · ORB-81

Save this fictional example as `~/.config/orbmux/lua/plugins/kanban.lua` under the profile selected by XDG. An actual author supplies reachable sources and documents the board's options.

```lua
return {
  {
    "team/kanban.orbmux",
    name = "kanban",
    dependencies = { "team/cards.orbmux" },
    cmd = "Kanban",
    keys = { { "<prefix>K", "<cmd>Kanban<cr>", desc = "Open board" } },
    opts = { columns = { "Todo", "Doing", "Done" }, show_preview = true },
  },
}
```

When the profile has no root `init.lua`, discover the directory if present using the [existing import rules](../../../src/plugins/config.rs). Load its optional `init.lua` first, then the remaining Lua files by filename. Each returns a list. A profile with a root `init.lua` retains explicit control through `require("plug").setup("plugins")` or `{ import = "plugins" }`. Avoid double reads and surprise activation in existing setups. Keep executable personal scripts under `plugin/` separate. Preserve `--clean`.

Run `:Plug install`, inspect the board and library, approve and open `:Kanban`. Copying needs no distribution checkout, helper, hidden global, author-specific directory or additional code pasted into a fresh profile. Only the declaration needs to fit in one file. Implementation modules stay in their own repositories. A copied declaration can follow plugin releases through Plug. No manager operation edits the copy.

## 2. Compose settings and choose sources · ORB-82 and ORB-83

An ordinary personal `init.lua` can select two complete distributions. Here the local directory exists and contains the user's overrides.

```lua
require("plug").setup({
  { distribution = "alice/orbmux" },
  { distribution = "bob/orbmux" },
  { import = "plugins" },
})
```

Collect declarations in isolated configuration environments. Expand a distribution's own distributions first, in order, then its own declarations. Apply the user's declarations last regardless of the position of local imports. Visit a repeated identical distribution once at its first occurrence. Reject cycles with the import chain, conflicting revisions of one distribution and unbounded expansion before activation. Resolve imports only inside the declaring root. Keep existing same-root duplicate checks, bare dependency handling and aliases in the [dependency graph](../../../src/plugins/graph.rs).

For example, Alice declares three columns and enables previews. Bob adds sorting. A personal `lua/plugins/kanban.lua` can keep their columns and sorting while changing previews.

```lua
return {
  { "team/kanban.orbmux", name = "kanban", opts = { show_preview = false } },
}
```

| Input across roots | Effective behavior |
| --- | --- |
| Missing field or explicit scalar | Missing keeps the previous value. An explicit value wins, including `false`. Apply defaults after merging. |
| Nested `opts` | Merge string keys recursively. Replace ordered lists and changes of value type as a whole. An explicitly empty table clears the inherited table at that path. |
| `cmd`, `event`, `keys` | Replace each supplied list as a unit, including an empty list. Preserve existing host shortcut priority. |
| `dependencies` | Combine declared edges in first-seen order and resolve shared nodes once. Keep dependency validation and cycle reports. |
| `inherit = false` | Start the named plugin afresh from this declaration, including triggers, dependencies and options. Earlier settings and version advice for this entry no longer apply. Other plugins can still need the old dependencies. |
| `enabled = false` | Skip installation and activation, retain the locked copy and diagnose dependents. A later distribution cannot reverse the user's choice. |

Keep the origin of each effective field and each displaced declaration. Track source and version decisions separately from settings. Match Plug names, including explicit aliases, and compare normalized sources. A repository owner locates the Git source. It creates no dependency on a distribution author.

**Conflicts need a decision.** Different repositories under one name, incompatible explicit refs, or competing recommendations from separately selected distributions block that selection. An omitted ref supplies no competing request. Show both origins, sources, refs and known commits. Never choose by import order. Keep the active authorized setup and lock. On a cold start with conflicting personal edits, keep the lock, explain the conflict and offer host recovery with `--clean`. Do not cache or silently replay old personal Lua.

Here the user explicitly selects a source and version in personal Lua.

```lua
return {
  { "team/kanban.orbmux", name = "kanban", resolve = true, tag = "v2" },
}
```

Only a personal declaration may arbitrate conflicts between the user's chosen distributions. A published resolution applies within its author's composition. Name the selected source and choose a ref for a version dispute. Exclude competing sources' settings, dependencies and permissions. Never redirect a consumer that requires a different source or fixed revision. Explain how to alias, replace or disable the incompatible declaration. Taking ownership selects a complete declaration for that source. A conflicting source still requires explicit resolution. Reject incompatible API requirements before activation. An optional `api = 1` on a declaration refers to the client's `orb.api_version`. Missing metadata keeps existing plugins eligible for normal validation.

## 3. Install a configuration repository · ORB-84 and ORB-85

For a new profile, run `orbmux plug install-distribution alice/orbmux` with your chosen repository. After confirmation, Plug creates a minimal root `init.lua` declaring that distribution and importing personal plugins from `lua/plugins/`. It refuses to overwrite an existing setup or follow a symlink. In an existing profile, add `{ distribution = "alice/orbmux" }` to your setup list and run `:Plug install`. Both paths use the same [manager](../../../src/plugins/manager.rs) and [review rules](../../../openspec/changes/archive/2026-12-27-install-plug-distributions/design.md).

1. Stage the explicitly selected Git revision with Plug's bounded [Git export](../../../src/plugins/git.rs). Show the canonical source, exact revision and diff. Collect configuration in a fresh restricted interpreter with only the configuration API, no runtime callbacks, host actions or access to other roots. Read interface declarations during discovery and keep executable scripts unloaded through review. Block machine-specific `dir`, development watches and paths escaping a downloaded root. Suggest a portable Git declaration or personal override.
2. Before contacting any repository introduced by downloaded configuration, show the newly requested sources for consent. Repeat for nested distributions with depth, total file, byte and work limits. A noninteractive invocation reports pending review and stops. A lockfile alone cannot authorize network requests or execution.
3. Show exact revisions, dependency edges, access, scripts, selected views, routing permissions and diffs. Review each new identity, allowing one explicit batch confirmation. Bind confirmation to these bytes. Separate trust in a distribution from trust in each plugin, user directory and private grant. Publish the reviewed configuration and lock together. A failed or cancelled first install leaves the prior profile usable.
4. On startup and reload, read only verified, approved local snapshots. Missing or revoked sources get a recovery action. Do not fetch, prompt for private access, copy upstream Lua into personal folders or launch an agent on behalf of installation.

**Interface composition · ORB-85.** A complete distribution may include a dashboard or layout, reader, composer, keymaps, styles, placement rules, tabs, attachment policy and view connections. The latest explicit dashboard or layout wins as one home choice. Replace reader, composer, tabs, attachment and connection declarations independently as whole units. Merge placements by target and style maps by field. Validate references against the finished layout. Reject dangling references with both origins. Use `"bundled"` for an explicit built-in provider and `false` to disable a role. See the [implementation and acceptance results](../../../openspec/changes/archive/2026-12-27-compose-distribution-interfaces/design.md).

Treat a repository's `plugin/*.lua` as reviewed Git code. Key each script by canonical distribution source and relative entry path within the profile. Give each its own instance, storage identity and grant checks. Bind imports, callbacks and sensitive access to the verified revision and module set. Moving a script cannot transfer grants. A matching filename cannot acquire personal-script trust. Require explicit resolution for colliding executable owners. Bind routing callbacks only to the intended approved owner and retain host checks. Keep tmux pane return, bundled recovery, literal input, Ctrl+G, close-and-keep, explicit discard and all private grant checks intact.

## 4. Explain and review changes · ORB-86 and ORB-87

Run `:Plug explain kanban` or press `e` on a plugin in `:Plug`. The client compares its active or deferred selection with the profile on disk. A failed reload identifies a retained selection. The matching `orbmux plug explain kanban` command reports disk state only. Both show safe sources, requested and locked revisions, dependencies and the files behind settings such as `opts.show_preview`, including earlier declarations. Inspection keeps deferred plugins unloaded and omits option values, runtime diagnostics and private paths. See the [implementation and acceptance results](../../../openspec/changes/archive/2026-12-27-explain-plug-configuration/design.md).

Keep the existing keyboard review in `:Plug`. The client and shell share decisions. Show what changes after applying personal overrides, including added or removed plugins, role changes, conflicts and compatibility failures.

| Action | Distribution behavior |
| --- | --- |
| `check` | Preview only. Stop for consent before fetching newly introduced sources. |
| `update` | Review new distribution revisions and eligible tracking plugins. If the change needs new installations or removals, show the combined plan and direct the user to `sync` before applying it. |
| `sync` | Review the combined install, update and removal plan. Preserve entries still selected by personal Lua, another distribution or a dependency. |
| `clean` | Review stale entries and unused managed snapshots. Respect live clients and rollback history. Never delete personal files. |

Recheck the reviewed inputs, lock, grants and source identities under the manager's write guard. Validate the candidate graph and interface before switching. Persist one coherent selection. On cancellation, failure, stale review or interruption, retain or recover the prior authorized set. Apply in the invoking client at a safe boundary. Other clients keep their leased versions until reload. A shell operation cannot attest that a live view drew successfully. On runtime failure keep eligible old views, report the disk/runtime difference and offer rollback. Revocation always takes effect. [ORB-87 verification](../../../openspec/changes/archive/2026-12-27-review-distribution-updates/design.md).

## 5. Update one plugin and recover · ORB-88 and ORB-89

Use the distribution's matching lock as the recommended starting point. Without a recommendation, resolve the declared Git ref through ordinary review. The user's `plug-lock.json` records actual choices. A versioned extension stores distribution sources, requested refs and exact commits separately from plugin entries, plus durable independent selections. Continue reading version 1 and avoid upgrading an untouched profile. Never serialize local paths, approvals, credentials, drafts or runtime state. [ORB-88 verification](../../../openspec/changes/archive/2026-12-27-update-distributed-plugins/design.md).

**Nested distributions.** Alice's published lock selects the exact revision of Bob's distribution she tested. If Bob recommends Kanban A and Alice tested B from the same source, installing Alice alone proposes B and shows both revisions and origins. Use Bob's recommendation for an entry Alice leaves unlocked. Alice's independent tracking preference supplies a tested commit, never a tracking decision for the recipient. Validate every selected source and hard requirement. If the recipient separately selects both Alice and Bob, competing recommendations require their own explicit decision. Retain both paths in the review even when the graph loads Bob's code only once.

| Selection for Kanban | General update when the distribution recommends B and upstream offers C |
| --- | --- |
| Following the distribution | Propose B. Show the difference from the installed commit. |
| Independently tracking the plugin | Propose C. Show B as the distribution recommendation. |
| Explicit personal pin | Keep the pinned revision and explain the pin. |

- `:Plug update kanban` reviews that plugin's own upstream and any necessary dependency changes. Show shared consumers and unrelated versions that will stay put. Honor fixed refs and pins. Explain which Lua choice must change to leave an explicit pin. Confirmation switches to tracking the plugin's upstream even when the current commits coincide. Record this choice in the lock and preserve it across distribution updates, restart and restore.
- Use `:Plug follow kanban` to review returning to the current recommendation, including a downgrade. With no recommendation, return to ordinary ref tracking. A new incompatible requirement calls for review. No silent downgrade or loss of the user's selection.
- An independent revision is a version choice for a declared plugin. When the last declaration disappears, show the removal in `sync` and how to keep it with a personal entry. A copied standalone declaration already provides that entry.
- `restore` reconstructs the exact distribution and plugin commits in a second profile with the user's configuration and lock. Rebuild and compare the graph, request fresh local approvals and fail on missing commits or incompatible personal choices. Never substitute a newer branch tip. [ORB-89 verification](../../../openspec/changes/archive/2026-12-27-restore-plug-distributions/design.md).
- `rollback` reviews the previous complete lock, including independent selections, against today's personal files and current permissions. Keep personal edits, private data and approvals outside rollback. Block an incompatible rollback and identify the conflicting file.

## 6. Prove it from an installed binary · ORB-90 and ORB-91

Ship a guide, working examples, offline help and LuaLS definitions together with the relevant commands. Exercise an author and two fresh profiles using isolated Git fixtures, temporary XDG roots, private tmux sockets and synthetic agents. Never publish or contact a third party in these tests. [ORB-90 verification](../../../openspec/changes/archive/2026-12-27-document-plug-distributions/design.md).

1. Copy one board file, approve its dependencies and open the board while the distribution repository is unavailable.
2. Combine two ordinary repositories. Change one option, replace a declaration and disable another. Verify the origin of every change and resolve a real conflict explicitly.
3. Update the board alone, review a distribution change, cancel once and then sync. Inject an incompatible change and a stale review. Verify unchanged personal files and recovery after restart.
4. Restore the exact lock in a fresh profile and roll back a subsequent update. Verify fresh approvals, a deferred plugin, private markers, a preserved draft, Ctrl+G success and failure and exact pane return at 50 and 120 columns.

Record versions, commands, observed outcomes and remaining limitations. The exercise proves reproducibility with fixtures. Independent author evidence belongs to ORB-80. This phase excludes a hosted marketplace, automatic publishing, live links to individual files in other people's configurations, a new package manager and changes to daemon execution or editor protocols. [ORB-91 verification](../../../openspec/changes/archive/2026-12-27-verify-plug-distributions/design.md).
