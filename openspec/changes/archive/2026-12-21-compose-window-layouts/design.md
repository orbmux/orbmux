# ORB-53 · Arrange windows

## Context

Combine independent views in resizable splits. Shrink the terminal and restore it without losing focus or input.

## Decisions

- Give each leaf a stable window identity independent of its path. Bind callbacks to that identity and generation. Preserve the existing buffer and viewport when resizing.
- Validate unique names, finite sizes, bounded depth, known factories and a usable focus before applying the tree. Resolve fixed sizes first, divide remaining cells in declaration order and clip complete graphemes. Preserve configured sizes while the terminal is too small.
- Limit changes to explicit user actions. Hosts can mount several independent factories. A factory cannot select placement or steal focus. Preserve the previous working tree if a reload fails.

[Architecture and constraints](../../../../docs/superpowers/specs/2026-12-21-replaceable-interfaces-design.md)
