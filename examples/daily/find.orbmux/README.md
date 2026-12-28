# Find

Run `:Find` to search the active threads visible in this pane. Paste a
notification address such as `desk/one`, type a public thread name or
enter a few letters of a workspace, session or provider. For example,
`cdx` matches `codex`. Each query matches a single field. Exact matches
come first, followed by prefixes, literal substrings and letters in order.
An exact address takes priority, including case. Other searches ignore ASCII case. Other Unicode characters match exactly.

Use ↑/↓ or Ctrl-P/Ctrl-N to select, Enter to read, Backspace in reader
navigation mode to return to the query and Esc to cancel. Choose
**All sessions** in the Orbmux workspace chooser to search other projects.

## Try a local checkout

With Orbmux on your PATH, run the synthetic fixtures from this directory.

```sh
python3 tests/check.py
```

For live use, add this entry to your personal `require("plug").setup`
list with the actual directory of this checkout.

```lua
{ dir = "~/src/find.orbmux", name = "find" },
```

Run `:Plug install`, review the local code, then run `:Plug reload` and
`:Find`. The plugin registers no shortcuts on its own.

## Optional message search

Review `:Plug previews find` to allow matching the bounded tails of the
last eligible user and agent messages in this client. The grant applies
across workspaces. Each query sees only the current pane's rows. The
preview identifies the message source without echoing or saving its
text. Private drafts stay out of search. Use `:Plug revoke find` followed
by `:Plug reload` to return to metadata alone.
