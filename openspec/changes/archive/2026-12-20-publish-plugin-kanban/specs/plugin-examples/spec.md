## ADDED Requirements

### Requirement: Interactive Kanban example

The checkout SHALL include a read-only Kanban plugin using only public Lua APIs. The plugin SHALL group visible threads into selectable two-line cards, preserve host and thread identity and let the user filter by metadata and optionally granted excerpts. It SHALL leave placement, activation, rendering and lifecycle to the client.

#### Scenario: Move between groups

- **WHEN** the user presses j or k
- **THEN** selection stays within the group
- **WHEN** the user presses h or l at 50 or 120 columns
- **THEN** selection moves to the same ordinal in the next nonempty group in that direction or its last card if shorter, stopping at an outer edge
- **AND** movement never changes thread state

#### Scenario: Search and return

- **WHEN** the user applies a filter and opens a waiting thread from the board
- **THEN** Backspace in reader navigation mode restores the filtered selection when still present
- **AND** closing the board leaves the original draft and pending request intact

### Requirement: Kanban author trial

The guide, fixture and offline help SHALL describe the shipped Lua source and enable an author to change horizontal movement in Lua alone.

#### Scenario: Reproduce a layout and change movement

- **WHEN** an author tests the example offline at 50 and 120 columns
- **THEN** the report shows stacked groups and side-by-side groups respectively with the same bound targets
- **AND** the guide describes how to change the destination, reload and verify the edit using the existing client
