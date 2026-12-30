# plugin-placement Specification

## Purpose

Let users place an unchanged Lua buffer view in an Orbmux pane, a split or a popup while keeping the underlying conversation and local edits safe.

## Requirements

### Requirement: User preferences

The client SHALL use a user-only placement table keyed by plugin name. It SHALL accept current, split, vsplit and popup, defaulting to current. Changes apply on subsequent opens. Invalid configuration SHALL report an error and retain the previous working preferences. Plugin code SHALL NOT choose the placement.

#### Scenario: Reload with new preferences

- **WHEN** a user configures a different placement for a personal or installed plugin and reloads
- **THEN** the next open uses the new placement and the same plugin document, with its text and undo history intact

#### Scenario: Reject invalid rules

- **WHEN** an existing rule is replaced with an unsupported value
- **THEN** reload reports the invalid configuration and the previous rules remain active

### Requirement: Native splits

The client SHALL open split below and vsplit to the right of the invoking pane, focus the new pane and keep the original pane and its callbacks usable. The new pane SHALL inherit the active workspace. A Normal mode close of the automatic split's buffer SHALL remove the temporary pane and return focus to the origin if available.

#### Scenario: Switch between views

- **WHEN** the user opens a split beside an existing editor and navigates with the configured prefix
- **THEN** both views keep independent input, rendering and local mappings
- **AND** closing the split preserves all original panes and leaves tmux's layout unchanged

### Requirement: Pane-local popup

A popup SHALL occupy a centered, bounded rectangle over the invoking pane. Orbmux SHALL constrain drawing, input and the cursor to that view and resize it with its pane. Closing SHALL reveal the prior conversation or list and preserve any parked draft.

#### Scenario: Edit in a popup beside another pane

- **WHEN** the user edits, pastes and invokes a mapping in the right pane's popup
- **THEN** its cursor stays within the popup and the neighboring pane is undisturbed
- **AND** closing returns to the underlying view without sending a prompt

### Requirement: Safe lifecycle

Placement SHALL use existing client-owned documents and reject stale callbacks. At insufficient space or where splits are unavailable the client SHALL fall back to a usable current-pane view. Placement SHALL NOT change ordinary composer keys or invoke external tmux placement commands.

#### Scenario: A small terminal

- **WHEN** a requested split or popup cannot fit
- **THEN** the editor remains usable with its text, mapping and a visible cursor in the invoking pane

#### Scenario: Reload or close with pending work

- **WHEN** a placed view is closed, detached on reload or replaced
- **THEN** a late reply cannot mutate or draw into another view and the document remains recoverable through the normal buffer list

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

### Requirement: User-defined layouts

The client SHALL let users compose named views in nested columns and rows, size them in cells or share available space, and control window focus and geometry at runtime. Geometry changes SHALL preserve live buffer and view state.

#### Scenario: Resize a nested layout

- **WHEN** a user places an explorer beside two stacked views, moves a divider, zooms and restores the lower view
- **THEN** the intended dimensions and focus return with the same cursor and selection
- **AND** the enclosing tmux geometry is unchanged

#### Scenario: Terminal becomes too narrow

- **WHEN** a split tree cannot fit after a resize and is later given enough space
- **THEN** the focused leaf stays usable while narrow and the complete split tree returns on expansion

### Requirement: Safe layout edits

The client SHALL keep the previous working layout on invalid configuration and reject callbacks targeting removed or replaced windows.

#### Scenario: Reload and close

- **WHEN** a reload repeats a window name and the user then closes a sibling with a render pending
- **THEN** the invalid tree is rejected and the old reply cannot draw over the surviving window
