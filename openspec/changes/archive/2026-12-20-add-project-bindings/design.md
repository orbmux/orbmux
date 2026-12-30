# ORB-50 · Project and thread bindings

## Context

A single checkout can be open in multiple editors. A repository URL, branch or common Git directory can also describe several distinct working trees. Existing clients can select an address explicitly or use the operator's configured default for reads and composition.

## Decisions

- Use an explicit `--project DIR` to opt in. Hash the canonical Git working tree root and filesystem identities of the root and its Git marker. Bind linked worktrees separately. Paths stay on the client. A move, replacement or change of filesystem identity may require another bind.
- The operator manages the mapping because changing it redirects work for other clients. A custom `bindings.resolve` grant allows scoped lookup. The editor retains a pin locally for each buffer. The daemon receives no filenames, buffer identifiers or unsent text during lookup.
- Prefer an explicit thread, then a buffer pin, then a project. Resolve only the chosen selector. No selector preserves the existing CLI rules. A failed selection never tries the next one.
- A pin joins the thread address to a fingerprint of the originating catalog and orb, execution identity, thread and owning session. It carries no authority. A project stores that same pin. Keep it independent of the chosen relay, session title and branch.
- Check the returned pin again at the actual operation, including the project key for a project lookup. The execution lock protects local checks. Mesh delivery compares the selected destination and session against the pin and strips the origin's binding fields before forwarding. Each hop retains the usual routing and permission checks.
- Persist the catalog identity and project mappings in v13, replaying v10 through v12 journals before the upgrade checkpoint. Earlier writers could discard mappings. Keep a backup of the stopped orb before upgrading.

## Verification

Use independent credentials, a linked worktree, restart, permission changes and a project reassigned between lookup and use. Change the selected mesh path, then replace the execution orb while keeping its name. Only a route to the original target may succeed. Exercise the CLI against both real orbs and malformed replies.
