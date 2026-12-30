## Purpose

Navigate live cards at two widths and return from the reader to the same thread.

## ADDED Requirements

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
