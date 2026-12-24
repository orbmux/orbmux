# playground-scenarios Specification

## Purpose

Repeat the same question, disconnection and recovery interactively and in CI.

## Requirements

### Requirement: Replay agent scenarios

The playground SHALL support bounded deterministic replay of synthetic agent and connectivity events through the same transition rules in interactive and headless runs.

#### Scenario: Repeat a waiting thread

- **WHEN** a Lua scenario starts an agent, asks a question, disconnects, reconnects and finishes on one of two hosts with equal thread IDs
- **THEN** interactive and headless runs reach the same ordered observations
- **AND** the other host is unchanged

#### Scenario: Reset in flight

- **WHEN** the developer resets before a delayed event is delivered
- **THEN** the original clock and fixture return and no old callback is accepted

#### Scenario: Fail a scenario

- **WHEN** an assertion fails, an illegal transition is requested or the step budget is exhausted
- **THEN** the runner identifies the failing step and exits unsuccessfully in headless mode
- **AND** the terminal remains recoverable and no production event is injected
