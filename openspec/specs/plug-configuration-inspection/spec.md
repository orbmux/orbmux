# plug-configuration-inspection Specification

## Purpose

Trace a setting or conflict to the file that supplied it without loading the plugin.

## Requirements

### Requirement: Explain the effective configuration

Plug SHALL explain effective selections and conflicts through the client and shell without activating a plugin or disclosing private values.

#### Scenario: Three origins contribute settings

- **WHEN** the operator explains a deferred board whose columns, sorting and preview come from three files
- **THEN** the report maps each field to its winning origin and identifies displaced settings
- **AND** the shell reports the same disk origins and the lazy plugin remains unloaded

#### Scenario: Installed and active versions differ

- **WHEN** a second client updated a distribution or a candidate failed activation
- **THEN** the client distinguishes active and on-disk selections and names the next safe action
- **AND** the shell describes disk state without claiming to know the live view

#### Scenario: A configuration cannot activate

- **WHEN** an unresolved source choice, disabled dependency or API mismatch blocks a plugin
- **THEN** the explanation names the conflicting files or requirement and a repair action
- **AND** lookup of an unknown plugin is safe and the output omits private markers, terminal escapes and option values
