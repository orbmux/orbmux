# plugin-authoring Specification

## Purpose

Diagnose missing approval and use help and LuaLS from an installed binary.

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
