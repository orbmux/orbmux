# plugin-thread-summaries Specification

## Purpose

Let Lua plugins identify and open threads by their full addresses while keeping draft-derived titles private.

## Requirements

### Requirement: Private titles stay out of Lua

The client SHALL use a single safe thread name in all live Lua summaries. It SHALL replace draft-derived and unverified names with a stable neutral label derived from the thread ID. No plugin callback SHALL receive the original private name or an alternative field carrying it. Operator views SHALL retain their original titles.

#### Scenario: Park a new prompt

- **WHEN** a user parks a new prompt whose first line becomes the title
- **THEN** the built-in dashboard and reader retain the title and the saved prompt remains unsent
- **AND** a Lua panel filter, picker and thread event see only the neutral label, including after reload

#### Scenario: Replace the original prompt

- **WHEN** a thread with an automatically generated title starts work or changes status after its draft changes
- **THEN** Lua still receives the neutral label for that title

#### Scenario: Another client renamed the thread

- **WHEN** the user accepts an unchanged prefilled rename form after another client has renamed the thread
- **THEN** the client refreshes without restoring or publishing the old title

### Requirement: Explicit names and thread identity

The execution host SHALL distinguish known public titles from titles of uncertain origin. New explicit CLI names and deliberate renames SHALL remain available to plugins across restart. A retried placement SHALL NOT change a title's visibility. The client SHALL preserve the full execution host and thread ID for navigation.

#### Scenario: Explicit name

- **WHEN** a user parks a draft with an explicit CLI name or renames a thread to a new title
- **THEN** plugins see that public title after refresh and restart
- **AND** the body of the unsent prompt remains unavailable

#### Scenario: Legacy or cached thread

- **WHEN** a catalog, remote host or cached panel lacks evidence for the current name
- **THEN** the client supplies the neutral label even if another host publishes a public name for the same thread ID
- **AND** opening an eligible selection still targets its original host and thread ID

#### Scenario: Ordinary host listing

- **WHEN** the user runs `orbmux hosts` or `orbmux hosts --all`
- **THEN** the JSON output keeps its existing fields without the plugin name map

### Requirement: Preserve identity during live picker refreshes

The client SHALL follow the selected execution host and thread ID when an active picker refreshes. If the selection disappears from the results, Enter SHALL leave the other threads unopened until the operator selects a result or edits the query.

#### Scenario: Another client archives a matching thread

- **WHEN** a refresh removes the selected address and leaves a matching neighbor at that index
- **THEN** the picker clears its highlight and preview and Enter leaves the picker open
- **AND** moving to a visible row restores ordinary opening behavior

#### Scenario: The operator edits the query

- **WHEN** an operator deliberately changes the search text
- **THEN** the picker may select the first result for the new query
