"""Try Orbmux with a private orb and a scripted Codex agent."""

import argparse
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from uuid import uuid4


ROOT = Path(__file__).resolve().parents[1]


def receive():
    while True:
        line = sys.stdin.readline()
        if not line:
            raise EOFError
        frame = json.loads(line)
        if frame.get("method") != "thread/inject_items":
            return frame
        # A teammate status can arrive while a decision is pending.
        emit(id=frame["id"], result={})


def emit(**frame):
    print(json.dumps(frame), flush=True)


def scripted_provider():
    init = receive()
    emit(id=init["id"], result={"userAgent": "orbmux-demo"})
    receive()  # initialized notification
    opened = receive()
    thread = opened["params"].get("threadId") or str(uuid4())
    emit(id=opened["id"], result={"thread": {"id": thread}, "model": "demo-model", "reasoningEffort": "high"})
    started = receive()
    turn = str(uuid4())
    scope = {"threadId": thread, "turnId": turn}
    emit(id=started["id"], result={"turn": {"id": turn, "status": "inProgress"}})
    emit(method="thread/tokenUsage/updated", params={**scope,
         "tokenUsage": {"last": {"totalTokens": 32000}, "modelContextWindow": 128000}})
    emit(method="item/agentMessage/delta", params={**scope, "itemId": "intro",
         "delta": "I’ll read the callback test report and submit the result."})
    emit(id="read-report", method="item/commandExecution/requestApproval", params={**scope,
         "itemId": "read", "command": "cat callback-report.txt", "reason": "Read the fixture report"})
    reply = receive()
    if reply["result"]["decision"] == "accept":
        emit(method="item/started", params={**scope, "item": {
            "type": "commandExecution", "id": "read", "command": "Read callback-report.txt"}})
        report = Path("callback-report.txt").read_text().strip()
        emit(id="submit", method="item/tool/call", params={**scope, "tool": "orbmux_submit_result",
             "callId": turn, "arguments": {"text": report}})
        receive()  # durable result receipt
    else:
        emit(method="item/agentMessage/delta", params={**scope, "itemId": "finish",
             "delta": "Skipped reading the report."})
    emit(method="turn/completed", params={"threadId": thread, "turn": {"id": turn, "status": "completed"}})


def plugin_dashboard(cli, directory, name):
    """Keep the plugin and the author's edits local to this demo."""
    plugin = directory / "config/orbmux/plugin"
    plugin.mkdir(parents=True)
    script = "dashboard" if name in ("layout", "connections") else name
    source = ROOT / "examples" / f"{script}.orbmux" / "plugin" / f"{script}.lua"
    shutil.copyfile(source, plugin / source.name)
    if name in ("layout", "connections"):
        layout = ROOT / "examples" / name
        shutil.copyfile(layout / "init.lua", plugin.parent / "init.lua")
        for path in (layout / "plugin").glob("*.lua"):
            shutil.copyfile(path, plugin / path.name)
    elif name == "dashboard":
        (plugin.parent / "init.lua").write_text(
            'require("plug").dashboard({ plugin = "dashboard.lua", view = "home" })\n'
        )
    for platform in ("Linux", "macOS"):
        work = directory / "checkout" / platform
        work.mkdir()
        shutil.copyfile(work.parent / "callback-report.txt", work / "callback-report.txt")
        row = json.loads(subprocess.check_output([
            *cli, "park", "Read the callback test report.", "--session", "devbox/oauth",
            "--name", f"{platform} checks", "--directory", str(work),
        ]))
        thread = [*cli, "--thread", "devbox/" + row["thread_id"]]
        subprocess.run([*thread, "send"], stdout=subprocess.DEVNULL, check=True)
        # Show both approval requests in the first frame.
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            status = json.loads(subprocess.check_output([*thread, "status"]))
            if status["summary"].get("pending_request"):
                break
            time.sleep(0.05)
        else:
            raise RuntimeError(f"No scripted approval for {platform} checks")
    env = dict(os.environ, XDG_CONFIG_HOME=str(directory / "config"),
               XDG_STATE_HOME=str(directory / "state"), XDG_DATA_HOME=str(directory / "data"))
    subprocess.run([*cli, "dashboard"], env=env, check=True)


def demo(plugin=None):
    subprocess.run(["cargo", "build", "--locked", "--quiet", "--target-dir", str(ROOT / "target")],
                   cwd=ROOT, check=True)
    binary = ROOT / "target/debug/orbmux"
    with tempfile.TemporaryDirectory(prefix="orbmux-dashboard-") as tmp:
        directory = Path(tmp)
        work = directory / "checkout"
        work.mkdir()
        (work / "callback-report.txt").write_text("All 4 callback tests passed.\n")
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        config = directory / "orb.json"
        config.write_text(json.dumps({
            "thread": "devbox/oauth", "workspace": str(work), "listen": f"127.0.0.1:{port}",
            "control_token": secrets.token_hex(32), "provider": "codex",
            "worker": [sys.executable, str(Path(__file__).resolve()), "--scripted-provider"],
        }))
        config.chmod(0o600)
        cli = [str(binary), "--config", str(config)]
        with (directory / "orb.log").open("w") as log:
            server = subprocess.Popen([*cli, "serve"], stdin=subprocess.DEVNULL, stderr=log)
            try:
                deadline = time.monotonic() + 8
                while subprocess.run([*cli, "list"], capture_output=True).returncode:
                    if server.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError((directory / "orb.log").read_text() or "Orb startup timed out")
                    time.sleep(0.05)
                subprocess.run([*cli, "rename-thread", "Scratch thread"], check=True)
                subprocess.run([*cli, "park", "Read the callback test report.", "--session", "devbox/oauth",
                                "--name", "OAuth callback"], stdout=subprocess.DEVNULL, check=True)
                if plugin:
                    plugin_dashboard(cli, directory, plugin)
                else:
                    subprocess.run([*cli, "dashboard"], check=True)
            finally:
                server.terminate()
                server.wait(timeout=5)


if __name__ == "__main__":
    if sys.argv[1:] == ["--scripted-provider"]:
        try:
            scripted_provider()
        except EOFError:
            pass  # the owning orb closed the transport
    else:
        parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
        views = parser.add_mutually_exclusive_group()
        views.add_argument("--layout", dest="plugin", action="store_const", const="layout",
                           help="open threads, notes and activity in a temporary layout")
        views.add_argument("--connections", dest="plugin", action="store_const", const="connections",
                           help="link the thread list to a preview and session activity")
        views.add_argument("--dashboard", dest="plugin", action="store_const", const="dashboard",
                           help="start directly in the example Lua dashboard")
        views.add_argument("--kanban", dest="plugin", action="store_const", const="kanban",
                           help="enable the :Kanban command in a temporary profile")
        demo(parser.parse_args().plugin)
