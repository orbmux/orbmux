# daily-workspace Specification

## Purpose

Give one operator a reviewed Lua workspace with project navigation, thread search, live agent cards, optional alerts and personal overrides. Verify the setup from a reproducible installation through update and recovery.

## Requirements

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

### Requirement: Find a visible thread from a project

The distributed dashboard and picker SHALL allow an operator to locate a thread by public metadata and explicitly permitted bounded excerpts while preserving host scope and the selected identity.

#### Scenario: A different project needs attention

- **WHEN** All sessions includes a selected project and another project with a waiting request
- **THEN** the dashboard starts in the selected project, signals waiting work elsewhere and exposes all visible work in one key
- **AND** in a host-scoped pane that key cannot reveal hidden work or counts

#### Scenario: Two rows share a name

- **WHEN** the operator types a partial provider, project, public name or address and the results reorder
- **THEN** Enter opens the selected execution host and thread ID and Backspace restores the query
- **AND** if the destination loses visibility, the client leaves the other row unopened

#### Scenario: The operator changes preview access

- **WHEN** a unique word occurs only in a host-supplied message tail and a second marker occurs only in a private draft
- **THEN** the first word can match with the explicit grant and stops matching after revocation and reload
- **AND** the draft marker never matches and search by metadata still works without excerpts

### Requirement: Inspect live agent cards

The distribution SHALL offer an independently installable, read-only Kanban view with keyboard navigation and a stable route back from a thread.

#### Scenario: A card changes lanes

- **WHEN** the selected thread changes from working to waiting and remains visible
- **THEN** the board follows its full address into the new lane and shows the updated status
- **AND** opening the reader and returning retains the active filter and selection without answering the request

#### Scenario: The terminal shrinks

- **WHEN** the operator resizes from 120 to 50 columns
- **THEN** the lanes stack with readable text, visible selection and usable local navigation
- **AND** overflow is indicated and movement leaves agent state untouched

#### Scenario: Only the board is wanted

- **WHEN** a fresh profile installs the copied declaration with access only to its declared plugin sources
- **THEN** the approved board opens with `:Kanban` and accepts the operator's placement without the parent distribution

### Requirement: Notify without moving focus

The workspace SHALL remain usable standalone and allow an operator to opt into scoped notifications and a replaceable foreground attachment policy.

#### Scenario: An agent asks a question

- **WHEN** a running watcher sees an online thread enter waiting and sees it again on reconnect
- **THEN** the notification sink receives one address and fixed wording without titles or content
- **AND** focus stays in the editor and no request is answered

#### Scenario: The operator deliberately returns

- **WHEN** the operator switches back from tmux with a waiting request in the focused workspace and a reply suspended
- **THEN** the default policy opens the dashboard and the user can resume the same reply and caret
- **AND** the reverse switch returns to the exact editor pane without changing projects

#### Scenario: The optional integrations are absent

- **WHEN** the operator launches in a plain terminal with no watcher, desktop service or tmux
- **THEN** the configured home, picker, board and native controls work without a notification grant
- **AND** an explicit reader target bypasses the distribution policy

### Requirement: Adapt daily defaults with personal Lua

The distribution SHALL provide readable, discoverable terminal defaults and preserve an operator's compatible personal overrides across reload, reviewed updates and rollback.

#### Scenario: Color is disabled

- **WHEN** the operator navigates at 50 columns with NO_COLOR
- **THEN** status, focus and movement remain understandable from text and the active commands are discoverable

#### Scenario: The operator changes only one key

- **WHEN** a personal dashboard key overrides a default and a reviewed update changes an unrelated setting
- **THEN** the personal key remains active, the unrelated change applies and the personal file remains untouched
- **AND** rollback preserves the same personal choice and native controls

#### Scenario: The user replaces a component

- **WHEN** the user selects a compatible personal home and disables the board
- **THEN** the chosen home and remaining commands work without loading the disabled board

### Requirement: Verify public API sufficiency

The release review SHALL identify the public interface used for each required workflow and distinguish unresolved blockers from optional improvements.

#### Scenario: An operator wants a completed result

- **WHEN** the installed attachment API cannot select a specific completed thread
- **THEN** the report shows the manual dashboard or picker path and records direct landing as a follow-up
- **AND** the release does not rely on a private callback or a named client session

#### Scenario: A required workflow depends on private state

- **WHEN** a required workflow cannot be reproduced without undocumented host access
- **THEN** the report identifies the failing step, revision and smallest reproducer
- **AND** release readiness remains blocked until the workflow passes through a supported interface

### Requirement: Verify the single-operator release candidate

The v0.0.1 candidate SHALL demonstrate the everyday workflow from isolated profiles using the tested public interfaces without requiring persistent client layouts, shared navigation or remote collaboration.

#### Scenario: Install outside a checkout

- **WHEN** a clean profile installs the candidate through reviewed sources and restarts offline
- **THEN** the declared revisions and working home match the report
- **AND** the operator can reach a first prompt, search and inspect cards without tmux or a desktop service

#### Scenario: Return to an unsent reply

- **WHEN** the operator closes a view, restarts the client and reopens the original thread
- **THEN** the private text and caret are recoverable until explicit discard
- **AND** successful and failed Ctrl+G checks preserve their existing behavior and unprivileged outputs contain no private markers

#### Scenario: Repeat the release exercise

- **WHEN** two isolated runs complete at both terminal widths
- **THEN** the report compares revisions and workflow outcomes, distinguishes simulated integrations and names failures or skipped checks
- **AND** the checks do not publish artifacts or claim completion of the independent ORB-80 trial
