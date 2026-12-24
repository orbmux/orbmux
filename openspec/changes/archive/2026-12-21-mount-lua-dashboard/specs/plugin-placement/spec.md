## ADDED Requirements

### Requirement: Configured dashboard root

The client SHALL let users select an approved Lua dashboard for a normal launch. It SHALL provide scoped thread summaries and navigation with no running default dashboard. An explicit reader target and clean startup SHALL bypass this selection.

#### Scenario: Switch from tmux

- **WHEN** a configured user enters Orbmux from tmux with a waiting thread in the active workspace
- **THEN** the first application frame belongs to the selected Lua dashboard
- **AND** the native list receives no initialization, refresh, render or input calls

#### Scenario: Bypass the dashboard

- **WHEN** the user opens a specific thread or starts with `--clean`
- **THEN** the requested reader or clean client opens without mounting the configured dashboard

### Requirement: Return to the chosen view

Opening a bound thread SHALL validate its execution address against the current window and preserve the source view. Failure SHALL leave a usable client and SHALL NOT answer or send anything.

#### Scenario: Read and return

- **WHEN** the user filters two same-ID threads on different hosts, opens the remote match and presses Backspace in reader navigation mode
- **THEN** the filtered root returns at that match if still visible
- **AND** the waiting request remains pending and switching back restores the original tmux pane

#### Scenario: Broken registration

- **WHEN** the root cannot load on startup or a reload returns an invalid view
- **THEN** startup offers recovery and a failed reload retains the prior working view
- **AND** the client reports the error without revealing unsent text
