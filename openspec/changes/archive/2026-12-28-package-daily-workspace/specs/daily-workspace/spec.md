## Purpose

Install a usable home in a fresh profile and reach the first prompt without tmux.

## ADDED Requirements

### Requirement: Install a workspace for one operator

The distribution SHALL provide a reviewed, usable first launch through ordinary Plug configuration with the existing Orbmux host controls and no required optional integrations.

#### Scenario: An operator starts with no threads

- **WHEN** a fresh profile approves installation and launches Orbmux without tmux or a desktop service
- **THEN** the home offers the host's workspace, session and composer actions
- **AND** cancelling provider selection or composition sends nothing and starts no agent

#### Scenario: A profile already contains Lua

- **WHEN** an operator declines the review and later adds the distribution through their existing setup
- **THEN** declining leaves the active selection intact and the approved install honors personal settings
- **AND** neither path replaces existing personal files or supplies private grants

#### Scenario: The Git sources go offline

- **WHEN** an approved installation starts with its verified snapshots and no network
- **THEN** the home opens with its tested plugins and the user can still choose clean startup
