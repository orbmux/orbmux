# Replaceable interfaces

**ORB-52 through ORB-64 are complete.** Try the [two-file attachment example](../plugins.md#choose-what-opens-on-attachment) to open the dashboard when an agent needs you and return to your draft with `:Tab resume`. After a restart, press `i` in the same thread or use [`:Drafts`](../plugins.md#recover-and-discard-private-drafts) to recover a private prompt. Try the [selection formatter](../plugins.md#grant-a-plugin-access-to-a-draft) with read and edit access. Use the [Sessions example](../plugins.md#manage-sessions-from-a-lua-dashboard) to manage threads, workspaces and empty sessions. You can now [copy the bundled Lua dashboard](../plugins.md#customize-the-bundled-dashboard) and edit its layout and keys. Choose a [Lua conversation reader](../plugins.md#customize-the-conversation-reader) independently and follow live replies without granting it the text. Use a [Lua composer](../plugins.md#customize-the-prompt-composer) to arrange the private editor and opt into Vim editing. [Customize a view](../plugins.md#customize-a-view) in `init.lua` and inspect the active keys with `:help bindings`. [Replace all three roles](../plugins.md#replace-all-three-roles) in a temporary profile or read the [authoring report](../decisions/interface-replacement.md). The [design](../superpowers/specs/2026-12-21-replaceable-interfaces-design.md) covers the full migration.

Each row links to one OpenSpec proposal and its verification tasks. Start after the listed dependencies pass. **Yes** recommends maximum reasoning effort (`ultra`). **No** recommends the session's usual effort (`default`).

## Windows and tabs

| Task | First observable result | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-52 · Open a Lua dashboard · Complete](../../openspec/changes/archive/2026-12-21-mount-lua-dashboard/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-21-mount-lua-dashboard/tasks.md) | Start in a configured Lua view, open a waiting thread and return to the same selection with zero default dashboard instances. | ORB-51 | **Yes** (`ultra`) |
| [ORB-53 · Arrange windows · Complete](../../openspec/changes/archive/2026-12-21-compose-window-layouts/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-21-compose-window-layouts/tasks.md) | Combine independent views in resizable splits. Shrink the terminal and restore it without losing focus or input. | ORB-52 | **Yes** (`ultra`) |
| [ORB-54 · Switch tabs · Complete](../../openspec/changes/archive/2026-12-22-add-client-tabs/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-22-add-client-tabs/tasks.md) | Keep two layouts, view instances and selections independent. Close one without stopping its agents. | ORB-53 | **Yes** (`ultra`) |

## Plugin communication

| Task | First observable result | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-55 · Connect plugins · Complete](../../openspec/changes/archive/2026-12-22-connect-plugin-views/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-22-connect-plugin-views/tasks.md) | Wire a selection to two unrelated plugins through Lua. Pin one reader and reject stale or unauthorized updates. | ORB-54 | **Yes** (`ultra`) |
| [ORB-56 · Program attachment · Complete](../../openspec/changes/archive/2026-12-22-configure-orb-attach/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-22-configure-orb-attach/tasks.md) | Use `OrbAttached` to open a dashboard when work is waiting and otherwise resume the exact view after `prefix a`. | ORB-55 | **Yes** (`ultra`) |

## Persistent drafts

| Task | First observable result | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-57 · Recover shared drafts · Complete](../../openspec/changes/archive/2026-12-22-persist-private-drafts/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-22-persist-private-drafts/tasks.md) | Edit a reply in two windows, restart and recover the text and caret. Keep conflicting edits and preserve Ctrl+G. | ORB-54 | **Yes** (`ultra`) |
| [ORB-58 · Grant draft access · Complete](../../openspec/changes/archive/2026-12-22-authorize-draft-buffers/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-22-authorize-draft-buffers/tasks.md) | Let a trusted formatter edit a selection as one undo step. Deny a send without a separate grant and revoke access live. | ORB-55, ORB-57 | **Yes** (`ultra`) |

## Replaceable interfaces

| Task | First observable result | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-59 · Drive session and thread actions · Complete](../../openspec/changes/archive/2026-12-22-expose-dashboard-actions/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-22-expose-dashboard-actions/tasks.md) | Use a custom dashboard to create a session, switch workspace and request validated actions without the default list. | ORB-55 | **Yes** (`ultra`) |
| [ORB-60 · Ship the Lua dashboard · Complete](../../openspec/changes/archive/2026-12-22-bundle-lua-dashboard/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-22-bundle-lua-dashboard/tasks.md) | Start with the bundled Lua dashboard, switch only that role to a personal plugin and recover from a broken configuration. | ORB-56, ORB-59 | **Yes** (`ultra`) |
| [ORB-61 · Replace the reader · Complete](../../openspec/changes/archive/2026-12-22-bundle-lua-reader/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-22-bundle-lua-reader/tasks.md) | Read a streaming conversation, review a specific result and return to the selected card using either reader. | ORB-60 | **Yes** (`ultra`) |
| [ORB-62 · Replace the composer · Complete](../../openspec/changes/archive/2026-12-23-bundle-lua-composer/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-bundle-lua-composer/tasks.md) | Use a different composer with the same private editor, submit once to the intended target and disable all bundled roles. | ORB-58, ORB-61 | **Yes** (`ultra`) |

## Plugin ecosystem

| Task | First observable result | Start after | Max effort |
| --- | --- | --- | --- |
| [ORB-63 · Style views and map keys · Complete](../../openspec/changes/archive/2026-12-23-customize-interface-style/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-customize-interface-style/tasks.md) | Change highlights, status lines and local keys in user configuration. Reload at two widths without changing a plugin. | ORB-62 | **No** (`default`) |
| [ORB-64 · Repeat the author workflow · Complete](../../openspec/changes/archive/2026-12-23-verify-interface-replacement/proposal.md) · [Tasks](../../openspec/changes/archive/2026-12-23-verify-interface-replacement/tasks.md) | Install three independent roles in a clean profile using only public instructions. Repeat the tmux round trip and publish evidence. | ORB-63 | **No** (`default`) |

## Verification

Run `cargo test --locked --test interface_replacement` to repeat both installs and the private tmux exercise. The [report](../decisions/interface-replacement.md) records the fixture commands, observed outcomes and the proposed next milestone. Run `cargo test --locked` for the full suite and `openspec validate --all --strict --no-interactive` to check the specifications.
