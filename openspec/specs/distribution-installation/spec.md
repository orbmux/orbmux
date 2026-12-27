# distribution-installation Specification

## Purpose

Review and install a Git configuration without overwriting personal files.

## Requirements

### Requirement: Install ordinary configuration repositories

Plug SHALL install a reviewed configuration repository as a separate versioned source without requiring a distribution manifest, overwriting personal Lua or granting authority to new sources.

#### Scenario: Install in a new profile

- **WHEN** the user accepts the proposed first-install command for a plain Git configuration
- **THEN** the generated root declares the reviewed distribution and a usable personal directory and the lock records exact revisions
- **AND** offline restart uses the verified copies without fetching or writing to personal files

#### Scenario: An existing file appears

- **WHEN** a root file or symlink already exists or appears during review
- **THEN** the shortcut refuses to replace it and shows the manual setup entry
- **AND** cancelling or failing installation leaves the existing files, selection and approvals intact

#### Scenario: A repository introduces other sources

- **WHEN** a downloaded declaration introduces nested distributions and Git plugins
- **THEN** Plug shows the new repositories before contacting them and requires separate review of the resulting code identities
- **AND** an unattended invocation stops for unresolved decisions without approving, activating or fetching unconsented sources

#### Scenario: An author builds on another distribution

- **WHEN** Alice alone is selected, Alice's lock specifies Bob's distribution revision and Kanban B, and that revision of Bob recommends Kanban A
- **THEN** review shows both origins and proposes the exact tested Bob revision and Kanban B
- **AND** if the recipient also selects Bob directly, incompatible recommendations require an explicit resolution

#### Scenario: Nested configuration is invalid

- **WHEN** a cycle, conflicting distribution revision, excessive expansion, path escape or local development directory appears
- **THEN** the report identifies the declaring path and chain and blocks the candidate
- **AND** no runtime script, personal module or unreviewed host action runs during discovery
