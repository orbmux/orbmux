# ORB-47 · Mesh discovery and routing

## Context

A thread's execution address and owning session can name different hosts. A relay adds another host to the route without acquiring either identity. Existing operator links carry private state and cannot serve as public mesh grants.

## Decisions

- Enable discovery only with a non-nil `mesh.id`. Pin each configured neighbor's host, UUID, loopback socket and grant file. Resolve relative grant files beside the configuration or direct profile and reread link grants on use. A tunnel, if needed, is configured outside Orbmux.
- Poll `GET /api/v1/mesh` in the background. Advertise the source identity, selected online paths and authorized public rows. Validate the neighbor and every path before publishing a snapshot. Ignore paths returning through the receiving orb or exceeding eight hops. Reject conflicting name and UUID mappings.
- Prefer the shortest online path, breaking ties by the sequence of host names. Publish only that path's rows. Keep other known paths for `GET /api/v1/routes`. A transport failure marks the affected path offline until five seconds after its last success. Invalid advertisements or revoked access withdraw it immediately upon detection.
- Check the caller's operation and scope locally. Each relay uses its own next-hop grant and verifies the expected identity, remaining path and owning session against current state. Only the execution orb reads the conversation or performs the prompt action. Never forward a caller's bearer token, arbitrary HTTP requests or private operator actions.
- Keep the existing event cursor local to the serving orb. Observe changes in its validated public rows. Never retry a failed request through another relay or infer delivery from a snapshot.
- Keep the local orb as the default. An explicit `--profile FILE` verifies the host and UUID through capabilities before sending content and pins the expected UUID on every request. It leaves local discovery unchanged.

## Verification

Run the mesh configuration, CLI and loopback routing tests. Exercise two paths to one orb, a conflicting identity, stale and revoked links, changed session ownership, a denied operation on the preferred path and a mismatched direct profile. Check the existing public protocol, event and operator suites for regressions.
