# ORB-36 · User-controlled plugin placement

## Context

ORB-34 gives each pane a view onto a client-local document. ORB-35 draws at the dimensions of that view. Orbmux already manages internal split geometry and its own terminal frame.

## Goals / Non-Goals

Give users placement control for `orb.view.open` views. Preserve plugin independence, callback isolation, document identity and existing prefix navigation. Leave older thread panels, pickers, the composer and invocation from external tmux panes alone.

## Decisions

- Add `require("plug").place({ ["scratch.lua"] = "popup", ["worklog.lua"] = "vsplit" })` in the user's init.lua. Keep the optional table separate from installation specs and plugin Lua states. Resolve it by the registered owner's name after successful invocation.
- Use current by default. Reuse the native row and column split tree for split below and vsplit right. Bind the worker's callback route to the destination and preserve the original panel when creating a sibling. Close only a temporary plugin split when its buffer is dismissed. Reuse the current pane when space is insufficient or pane commands are unavailable.
- Draw a centered, bordered popup over the underlying dashboard or reader within one pane. Give the editor only its interior dimensions. Keep mode and command lines inside the popup. Recompute bounds on resize and use the whole pane if necessary.
- Keep the ordinary view model, buffer name, local key registration and shared history independent of placement. Drop callbacks on reload as before. Buffer recovery opens detached in place.

## Risks / Trade-offs

- A delayed reply could open in the wrong pane. Validate the original pane, generation and request before changing layout and keep callback ownership explicit.
- A styled background can affect cell positions. Position overlay rows at absolute terminal columns and check an inset inside a split in tmux.
- A new split must not discard a private draft on dismissal. Only the automatic buffer view owns its temporary return path.
