## Purpose

Publish a shareable configuration using ordinary files and the installed help.

## ADDED Requirements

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
