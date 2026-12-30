# ORB-38 · Protect draft-derived thread titles

## Why

F5 can park a new thread with the first line of the unsent prompt as its title. Today a plugin can read that line through `thread_name` in a filter, picker or event. Protect existing callbacks before adding interactive views.

## What Changes

- Give Lua a neutral label when the source of a title is private or unknown. Apply the same rule to local, remote, cached and older threads.
- Keep known public names searchable, including names explicitly supplied with `park --name` and user renames.
- Preserve the full thread address, the built-in dashboard and reader titles, the saved draft and the external editor.

## Capabilities

### New Capabilities

- `plugin-thread-summaries` covers the fields a client projects into Lua when showing live threads.

### Modified Capabilities

None.

## Impact

The execution host records the origin of a title. Host discovery carries optional public name information. The client uses it before calling Lua. Existing display-name matches can change, especially for older threads. The Lua schema and offline fixtures stay compatible. This change adds no conversation previews or finder example.
