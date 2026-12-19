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
