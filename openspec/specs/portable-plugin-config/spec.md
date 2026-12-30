# portable-plugin-config Specification

## Purpose

Open Kanban from one copied Lua file in a fresh profile.

## Requirements

### Requirement: Load a copied plugin declaration

Plug SHALL discover portable declarations under `lua/plugins/` in a profile without a root `init.lua` and preserve explicit configuration, review and clean startup.

#### Scenario: One file and no distribution

- **WHEN** a user copies only `lua/plugins/kanban.lua` with its dependencies into a fresh profile
- **THEN** Plug lists the board and library for review without contacting the source distribution or creating a root file
- **AND** after approval the command and prefix key open the configured board and the shared library loads once

#### Scenario: An existing setup chooses its files

- **WHEN** a root `init.lua` omits the directory or imports it explicitly
- **THEN** the loader honors that decision and an explicit import runs once with the directory's `init.lua` first and remaining files in filename order
- **AND** personal scripts remain separate and `--clean` skips both kinds of user Lua

#### Scenario: A file cannot load

- **WHEN** the directory is missing, a declaration is invalid or an import escapes the profile
- **THEN** an absent directory is harmless and invalid input reports a bounded file diagnostic
- **AND** a failed reload preserves the eligible working configuration and cannot silently fall back to another setup
