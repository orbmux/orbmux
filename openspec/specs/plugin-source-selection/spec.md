# plugin-source-selection Specification

## Purpose

Select a repository or version deliberately and catch incompatible API requirements.

## Requirements

### Requirement: Resolve source and version conflicts explicitly

Plug SHALL require an explicit personal decision for conflicting sources or versions and reject incompatible selections before replacing authorized code.

#### Scenario: A name points to different repositories

- **WHEN** two distributions name different repositories `kanban` in either order
- **THEN** the report shows both sources and origins and no selection is made by order
- **AND** the lock and eligible running installation stay unchanged until the user reviews an explicit choice

#### Scenario: An unresolved edit survives a restart

- **WHEN** the user restarts with a conflict in personal configuration
- **THEN** the client preserves the lock, identifies the conflicting files and offers clean recovery
- **AND** no cached personal configuration silently replaces the edited files

#### Scenario: Versions disagree

- **WHEN** independently selected distributions request competing commits or incompatible explicit selectors for the same source
- **THEN** Plug identifies both requests and requires an explicit personal selection
- **AND** an omitted selector alone creates no dispute and a distribution cannot resolve another root's conflict for the user

#### Scenario: A consumer still needs a different source

- **WHEN** a personal resolution selects a repository that cannot satisfy a consumer's explicit dependency
- **THEN** Plug identifies the incompatible edge and offers a distinct alias or an edit
- **AND** no settings, dependency, approval or record access move from the rejected source

#### Scenario: An API requirement is incompatible

- **WHEN** a declaration requires an unsupported client API major
- **THEN** review identifies the plugin and required and available majors before activation
- **AND** a legacy plugin with no declared major remains eligible for standard validation
