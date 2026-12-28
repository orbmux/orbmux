"""Verify the bundled watcher without access to a desktop or a personal profile."""
import json
from pathlib import Path
import shutil
import subprocess
import sys

from terminal import wait_for

WATCHER = Path(__file__).resolve().parents[1] / "notify_waiting.py"


def replay(folder, command, env):
    """Force disconnect and cursor expiry without waiting for a real journal to fill."""
    waiting = dict(thread="desk/build", session="desk/main", thread_name="PRIVATE",
                   online=True, status="waiting_for_you", pending_request="approval")
    offline = dict(waiting, online=False)
    working = dict(waiting, status="working", pending_request=None)
    question = dict(waiting, pending_request="question")
    records = [
        [dict(kind="snapshot", threads=[waiting, dict(offline, thread="desk/other")]),
         dict(kind="thread.connectivity", row=offline),
         dict(kind="thread.connectivity", row=waiting)],
        [dict(kind="thread.updated", row=waiting),
         dict(kind="thread.updated", row=working),
         dict(kind="request.pending", row=question),
         dict(kind="thread.updated", row=question)],
        [dict(kind="snapshot", threads=[question])],
    ]
    for i, batch in enumerate(records, 1):
        lines = [json.dumps({"version": 1, "data": dict(data, cursor=f"{i}-{j}")})
                 for j, data in enumerate(batch)]
        (folder / str(i)).write_text("\n".join(lines) + "\n")
    stream = folder / "orbmux"
    stream.write_text("""#!/bin/sh
set -eu
echo "$*" >> calls
case $(/usr/bin/wc -l < calls) in
    1) /bin/cat 1; exit 7 ;;
    2) /bin/cat 2; exit 9 ;;
    3) /bin/cat 3; exit 3 ;;
    *) exit 99 ;;
esac
""")
    stream.chmod(0o700)
    result = subprocess.run([*command, "--dry-run"], cwd=folder, env=env, text=True,
                            capture_output=True, timeout=10)
    assert result.returncode == 3 and not result.stderr, result.stderr
    assert result.stdout.splitlines() == ["desk/build needs approval", "desk/build has a question"]
    calls = (folder / "calls").read_text().splitlines()
    assert len(calls) == 3 and calls[0].endswith("--snapshot") and calls[2] == calls[0], calls
    assert calls[1].endswith("--after 1-2"), calls
    assert not (folder / "sink").exists()


def check(root, env, address, key):
    folder = root / "alerts"
    folder.mkdir()
    sink = folder / "sink"
    sender = folder / "notify-send"
    sender.write_text("#!/bin/sh\nprintf '%s\\n' \"$@\" >> sink\n")
    sender.chmod(0o700)
    # Even on a desktop the watcher can only find these two executables.
    isolated = {"HOME": str(folder), "PATH": str(folder)}
    grant = folder / "grant"
    command = [sys.executable, WATCHER, "--address", address, "--grant-file", grant]
    replay(folder, command, isolated)
    (folder / "orbmux").unlink()
    (folder / "orbmux").symlink_to(shutil.which("orbmux", path=env["PATH"]))

    def cli(*args):
        data = subprocess.check_output(["orbmux", *args], env=env, cwd=env["HOME"], timeout=8)
        return json.loads(data) if data else None

    token = cli("integration", "grant", "alerts", "--scope", "thread:" + key,
                "--preset", "custom", "--allow", "events.subscribe")
    assert set(token["operations"]) == {"capabilities.read", "events.subscribe"}
    grant.touch(mode=0o600)
    grant.write_text(json.dumps(token))
    with subprocess.Popen(command, env=isolated, cwd=folder, text=True,
                          stdout=subprocess.PIPE, stderr=subprocess.PIPE) as watcher:
        try:
            cli("--thread", key, "send")
            wait_for(lambda: sink.read_text() if sink.exists() else "", "needs approval")
            cli("integration", "revoke", "alerts")
            out, err = watcher.communicate(timeout=10)
            assert watcher.returncode == 3 and not out, err
            assert "PRIVATE" not in err and token["token"] not in err
            assert sink.read_text().splitlines() == [
                "--app-name=Orbmux", "--", "Orbmux", f"{key} needs approval"]
            pending = cli("--thread", key, "status")["summary"]["pending_request"]
            assert pending["kind"] == "approval"
            return key
        finally:
            if watcher.poll() is None:
                watcher.terminate()
