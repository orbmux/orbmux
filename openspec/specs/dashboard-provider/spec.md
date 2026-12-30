# dashboard-provider Specification

## Purpose

Give every user a working Lua dashboard and a way to replace it independently through the same public APIs and plugin manager.

## Requirements

### Requirement: Bundled dashboard parity

An unconfigured normal client SHALL use a bundled Lua dashboard through the same public interface available to any author. Users SHALL be able to replace that dashboard independently of the reader and composer.

#### Scenario: Start offline

- **WHEN** a fresh installation starts without a user config or plugin downloads
- **THEN** the local Lua dashboard offers the existing session and thread navigation, commands and keybindings
- **AND** the default source can be read through offline help

#### Scenario: Switch one provider

- **WHEN** a user selects a personal dashboard and returns from tmux
- **THEN** only the selected dashboard loads and existing reader and composer choices still work
- **AND** the disabled provider receives no refresh or input callbacks

### Requirement: Recover from provider failure

The client SHALL keep the last valid configuration on a failed reload and provide a recovery path without silently running a disabled provider. Clean startup SHALL remain independent of Lua.

#### Scenario: Repair a bad selection

- **WHEN** the selected dashboard fails on initial load and the operator starts clean
- **THEN** the initial failure identifies the provider and offers recovery
- **AND** the clean client can navigate and open help without loading any Lua
