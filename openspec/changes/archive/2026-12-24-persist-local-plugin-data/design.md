# ORB-75 · Persist local plugin data

## Context

Restart two clients and recover isolated preferences without sharing drafts. Lifecycle snapshots disappear when the client exits. A board needs a private, durable home for plugin preferences shared by the same profile’s clients.

## Decisions

- Bind `orb.storage` to the operator profile and approved source identity. Preserve continuity for approved upgrades. Separate unrelated checkouts, profiles and playground sessions even when the displayed plugin name matches.
- Provide bounded `get`, `set`, `delete` and cancellable `watch` operations. Return freshness, revision and status. Default to the observed revision or create-only for unseen keys. Retain revisioned deletions and distinguish them from false, missing and unavailable.
- Serialize single-key commits across clients and acknowledge after durable storage. Keep disk work off the render path. Reject corrupt or oversized data visibly. Retire watchers and deny exports and writes after a protected read.

## Local implementation

The [Lua API](../../../../src/plugins/runtime/storage.rs) derives the storage directory from the configuration and consent roots plus the reviewed local directory, personal script path or canonical Git repository. The active Git commit still needs approval. Updating a pin keeps the preferences. A fixture run or playground session gets an isolated memory store. Named reload keeps that store and Ctrl+R resets it.

The [backend](../../../../src/plugins/runtime/storage/backend.rs) writes `$XDG_DATA_HOME/orbmux/plugin-data/<identity>/records.json`. A directory lock serializes the revision check and publication. The worker syncs the staged file, renames it and syncs the directory before returning `committed`. A failed final sync reports uncertain durability and asks the caller to reread. The reader checks the version, checksum, shape and limits before accepting a snapshot.

Keys use 1–128 UTF-8 bytes. Each source gets 256 keys including deletions, 16 KiB per JSON value and 1 MiB for the file. Values have at most 256 nodes and eight levels of nesting. A command, mapping or event handler may attempt eight writes. Expected revisions default to the last observed version per key. A conflict leaves that base unchanged.

The worker checks up to 32 subscriptions per instance about every 200 ms, including when a client is idle. Callbacks receive an initial snapshot and coalesced changes. They may update display state or unsubscribe. View closure retires its subscriptions. Replacement, revocation and protected reads retire the affected instance’s storage access. Loading, staging and rendering cannot commit data. See the [author guide](../../../../docs/plugins.md#save-local-preferences) for the API and [Preferences example](../../../../examples/preferences.orbmux/plugin/preferences.lua).

## Verification

The [two-client tests](../../../../tests/plugin_storage.rs) exercise abrupt exit, competing update and delete operations, ordered delivery, cancellation, view closure, reload, approval, profile isolation, Git upgrades and corruption. The [example tests](../../../../tests/plugin_preferences.rs) cover two restarts, live redraw, stale edits, fixture isolation and playground reset. A [private draft test](../../../../tests/plugin_draft_access.rs) verifies that storage bytes stay unchanged and the marker stays out of messages and diagnostics. Unit tests inject storage limits, sync failures and callback failures.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
