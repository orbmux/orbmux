# Build and install a thread board

Use one copy of this sheet per person. Agree on which observations can be recorded before starting. Keep names, private paths, draft text, markers, credentials and grant files out of the notes. Record any help you needed, including a look at the Orbmux source. A skipped step is useful evidence if you say where you stopped.

## Set up

Use the released tools for the independent trial. A local development build is useful for rehearsal. Mark which one you used. You need Git, tmux, Bash, Python 3 and an editor. The shared label exercise uses three private profiles on the same machine. Either participant can run the third profile.

If you have the local rehearsal archive, extract it, open a fresh shell in the extracted `orbmux-trial` directory and run the following commands. Repeat in each shell before starting tmux.

```sh
export ORBMUX_TRIAL="$PWD"
export PATH="$ORBMUX_TRIAL/bin:$PATH"
orbmux --version
orbmux plug guide
```

In the guide's tmux step, use `tmux run-shell 'bash "$ORBMUX_TRIAL/orbmux.tmux"'` for the bundled entry point. The archive also contains a plain copy of the guide in `GUIDE.md`.

## Run the trial

1. **Author** — Start in an empty directory outside Orbmux. Follow `orbmux plug guide` through the live heading check. Deliberately break a save, then repair it. Include the shared label, try the local board and share only an authorized repository and full commit ID.
2. **Installer** — Use a clean profile. Review the published revision independently. Compare the source and commit shown by Plug with the author's pin and your lock file. Stop if they differ.
3. **Together** — Follow the guide's workspace grant and conflict steps. Use a fresh storage profile at each width. Leave the conflict unresolved for review. Revoke both test grants when finished.
4. **Installer** — Follow the private draft check with a synthetic phrase. Never send it. Check whether it appeared on the board, in diagnostics or in public command output.

Use the same published revision at 50 and 120 columns. Check the actual width with `tmux display-message -p '#{pane_width}'` in the test pane. Run in fresh profiles at each width.

## Record your observations

| Run details | Your notes |
| --- | --- |
| Date and role | |
| Consent to record and scope of sharing | |
| Release source or local rehearsal build | |
| `orbmux --version`, `git --version`, `tmux -V` and editor version | |
| Authorized repository URL without credentials and full published commit | |

| Who | Observation | 50 columns | 120 columns |
| --- | --- | --- | --- |
| Author | Board creation, selected row before a broken save and after recovery, mapping found with `:Inspect` | | |
| Author | Live heading returned by `title()` and question state after the delayed reconnect | | |
| Installer | Source and full commit shown for approval, revision in `plug-lock.json`, result of `:MyBoard` | | |
| Both | Grant setup, offline edit, competing write and unresolved conflict seen in private review | | |
| Installer | Remapped prefix, original pane ID and ID after each return | | |
| Installer | Ctrl+G success and failure, recovery after restart and draft list after discard and restart | | |
| Installer | Screens and commands checked for an unsent marker, whether it appeared and whether any turn ran | | |
| Both | First point of confusion, failures, retries, source access and any private instructions or intervention | | |
