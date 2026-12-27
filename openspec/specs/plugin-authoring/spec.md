# plugin-authoring Specification

## Purpose

Use the installed binary to diagnose missing approvals, consult help and LuaLS definitions, and share a complete configuration or a portable plugin declaration.

## Requirements

### Requirement: Ship the authoring guide and checks

Orbmux SHALL provide a version-matched offline author workflow and actionable, read-only diagnostics for missing approvals and configuration errors.

#### Scenario: Local approval is missing

- **WHEN** an operator starts with an unapproved dashboard, reader or composer
- **THEN** the recovery screen names the role and shows the review action `:Plug install`
- **AND** only explicit review can approve the source and restore the role

#### Scenario: Health is read-only

- **WHEN** the operator opens `:checkhealth` with deferred plugins, a missing tool and conflicting registrations
- **THEN** the report explains each issue and its remedy and `:Plug health` remains available
- **AND** the client performs no fetch, activation or permission change and omits sensitive values

#### Scenario: An author works offline

- **WHEN** only an installed binary, a text editor and a fresh profile are available
- **THEN** the author can retrieve matching LuaLS files, find the sample APIs in offline help and run the local tutorial
- **AND** the guide explains which later sharing steps require Git or a second profile

### Requirement: Guide authors and recipients through sharing

The installed guide, examples, help and LuaLS declarations SHALL describe one consistent workflow for sharing a whole configuration or copying a standalone plugin file.

#### Scenario: An author prepares a repository

- **WHEN** an author follows the installed guide outside the Orbmux checkout
- **THEN** the example uses ordinary configuration without a special manifest, publishing service or private API
- **AND** the guide identifies machine-specific files, approvals and credentials that must stay out of version control

#### Scenario: A recipient wants only one board

- **WHEN** a user copies the documented board declaration into a fresh profile
- **THEN** the exact file installs its declared dependencies and opens the configured command after review
- **AND** the guide covers the explicit import for an existing root and how to keep a local copy independent

#### Scenario: A recipient follows a complete distribution

- **WHEN** a user follows the full example and looks up override, version and recovery operations offline
- **THEN** the installed guide, command help and LuaLS fields agree with the supported syntax
- **AND** the example explains an unresolved choice and how to return to a working selection
