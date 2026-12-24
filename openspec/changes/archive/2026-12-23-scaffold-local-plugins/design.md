# ORB-73 · Generate a runnable plugin

## Context

Create a project and run its fixture and playground from the generated README. A first-time author should be able to create and run a complete local plugin using only an installed Orbmux binary and a text editor.

## Decisions

- Create a minimal project with `orbmux plug new my-board`. Include an entry point, a local module, a named view, a synthetic fixture, a setup snippet and a README with exact test and playground commands.
- Validate the project name and destination before writing. Reject invalid names, occupied paths and symlink collisions. Build in a private staging directory and publish the completed directory without replacing any existing path.
- Keep creation independent of personal configuration and network access. Leave approval, version control and publication to the operator. Make generated examples work from a path containing spaces.

## Verification

Test generation in an empty profile outside the repository. Run the exact generated commands and verify the fixture and named view. Inject invalid names, a link collision, a concurrent creator and a write failure. Compare the destination and profile before and after each run.

[Milestone design](../../../../docs/superpowers/specs/2026-12-23-plugin-development-design.md) · [Task index](../../../../docs/tasks/plugin-development.md)
