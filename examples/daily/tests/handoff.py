"""Use a private tmux client as the keyboard for a second, disposable server."""
import json
import shlex
import shutil
import sys

import alerts
from sandbox import orb
from terminal import screen, wait_for

MARKER = "UNSENT98"


def check(root, env, config, tmux_plugin, width, address):
    editor = root / "editor.py"
    editor.write_text("""import sys
from pathlib import Path
path = Path(sys.argv[1])
draft = path.read_text().rstrip("\\n")
fail = draft.endswith(" edited")
path.write_text(draft + (" rejected" if fail else " edited") + "\\n")
sys.exit(1 if fail else 0)
""")
    command = shlex.join([sys.executable, str(editor)])
    terminal_env = dict(env, EDITOR=command, VISUAL=command)
    with screen(root, terminal_env, width, "server") as server, \
            screen(root, terminal_env, width, "terminal") as term:
        server.run("set", "-g", "@orbmux-config", config / "orb.json")
        server.run("set", "-g", "@orbmux-bin", shutil.which("orbmux", path=env["PATH"]))
        server.run("set", "-g", "prefix", "C-a")
        server.run("run-shell", shlex.quote(str(tmux_plugin)))
        # A second pane in a different directory catches "return to first pane"
        # and implicit changes to the focused project.
        source = server.run("split-window", "-P", "-F", "#{pane_id}", "-c", root,
                            "printf 'Editor pane\\n'; exec cat")

        def editor_focused():
            assert wait_for(lambda: server.run("list-clients", "-F", "#{pane_id}"), source) == source
            assert MARKER not in term.shows("Editor pane")

        def attach():
            term.open("tmux", "-S", server.socket, "attach-session", "-t", "base")
            editor_focused()
            assert term.run("display", "-pt", term.pane, "#{pane_width}") == str(width)
            term.keys("C-a", "a")
            assert MARKER not in term.shows("Daily")

        def leave():
            term.keys("C-a", "a")
            editor_focused()

        attach()
        term.shows("> finished")
        term.keys("Enter")
        term.shows("Sapphire build passed")
        term.keys("i", MARKER)
        term.shows(MARKER)
        leave()
        term.keys("C-a", "a")
        term.shows(MARKER)
        leave()

        # While the terminal belongs to tmux, create a real pending approval.
        row = orb(env, "park", "PRIVATE prompt", "--session", "desk/main", "--name", "Canary")
        target = "desk/" + row["thread_id"]
        notified = alerts.check(root, env, address, target)

        def pending():
            return orb(env, "--thread", target, "status")["summary"]["pending_request"]

        wait_for(lambda: (pending() or {}).get("kind", ""), "approval")
        approval = pending()
        editor_focused()
        term.keys("C-a", "a")
        assert MARKER not in term.shows("Canary")
        term.shows("Daily")
        term.command("Find")
        term.shows("Visible threads")
        term.keys(notified, "Enter")
        term.shows("Approve the canary?")
        term.keys("BSpace")
        term.shows("Visible threads")
        term.keys("Escape")
        term.shows("Daily")
        term.command("Tab resume")
        term.shows(MARKER)
        term.keys("C-g")
        term.shows(MARKER + " edited")
        term.keys("C-g")
        term.shows("Editor exited with exit status: 1")
        assert "rejected" not in term.shows(MARKER + " edited")
        # Park the caret inside the text so a default end position would fail.
        term.keys("End", "Left", "Escape")
        term.shows("i or Enter to reply")
        leave()
        term.close()

        # Recreate the client from scratch, without a saved client layout.
        attach()
        term.shows("> approval")
        term.keys("j")
        term.shows("> finished")
        term.keys("Enter")
        term.shows("Sapphire build passed")
        term.keys("i")
        term.shows(MARKER + " edited")
        term.keys("!")
        term.shows(MARKER + " edite!d")
        term.keys("Escape")
        term.shows("i or Enter to reply")
        term.command("DraftDiscard")
        term.shows("Discard draft?")
        term.keys("y")
        term.shows("Draft discarded")
        term.command("Drafts")
        assert MARKER not in term.shows("No private drafts")
        term.keys("Escape")
        term.shows("i or Enter to reply")
        leave()
        term.close()
        attach()
        term.command("Drafts")
        assert MARKER not in term.shows("No private drafts")
        term.keys("Escape")
        term.shows("Daily")
        leave()
        term.close()
        assert pending() == approval
        assert MARKER not in json.dumps(orb(env, "list"))
        assert MARKER not in json.dumps(orb(env, "status"))
