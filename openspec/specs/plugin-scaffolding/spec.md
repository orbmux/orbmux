# plugin-scaffolding Specification

## Purpose

Create a project and run its fixture and playground from the generated README.

## Requirements

### Requirement: Generate a runnable plugin

The CLI SHALL generate a self-contained, runnable local plugin without overwriting existing files, changing operator settings or contacting a remote service.

#### Scenario: A fresh profile creates a project

- **WHEN** an author runs `orbmux plug new my-board` outside the source tree
- **THEN** the generated entry point loads its module and opens the expected view
- **AND** the README fixture and playground commands succeed using only the installed binary

#### Scenario: A destination is occupied

- **WHEN** a file, directory or symbolic link already occupies the destination or appears during creation
- **THEN** creation fails with an actionable diagnostic
- **AND** all existing contents and link targets are unchanged

#### Scenario: A template cannot be written

- **WHEN** creation fails after writing part of the staging directory
- **THEN** the command reports a failure and leaves no partial destination
- **AND** personal configuration, Plug approvals, Git and remote services remain untouched
