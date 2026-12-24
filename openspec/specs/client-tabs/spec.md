# client-tabs Specification

## Purpose

Let an operator switch among independent window layouts in one Orbmux client while preserving focus, local views and running agents across tmux handoffs.

## Requirements

### Requirement: Independent client tabs

A client SHALL support multiple named tabs with independent layouts, view instances, focus, selected threads and local bindings. Switching tabs SHALL preserve the previous views without changing tmux or project membership.

#### Scenario: Compare two workspaces

- **WHEN** a user opens the same plugin in two tabs, chooses different workspaces and filters, visits tmux and returns
- **THEN** each tab retains its own focus, selection, filter, layout and mapping behavior
- **AND** a second client retains its own active tab

#### Scenario: Return after a change

- **WHEN** a hidden tab's selected thread disappears before the user returns
- **THEN** the tab refreshes without activating a replacement or dispatching a key to another tab

### Requirement: Tab closure

Closing a tab SHALL release its views and pending callbacks while preserving shared documents, agents, sessions and a usable client.

#### Scenario: Close a busy tab

- **WHEN** a tab is closed during a pending load while its agent is working
- **THEN** the surviving tab ignores the late reply and the agent continues working
- **AND** closing the final tab leaves a usable view
