"""A throwaway profile, loopback daemon and synthetic worker for the demo and checks."""
import contextlib
import json
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]


def profile(path, binary):
    home = path / "home"
    home.mkdir(parents=True)
    (path / "bin").mkdir()
    shutil.copy(binary, path / "bin/orbmux")
    env = {
        "HOME": str(home), "PATH": f"{path}/bin:{os.environ['PATH']}",
        "LANG": "C.UTF-8", "TERM": "xterm-256color", "TMPDIR": str(path),
        "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_ALLOW_PROTOCOL": "ssh", "GIT_SSH_COMMAND": "false",
        "XDG_CONFIG_HOME": str(path / "config"), "XDG_STATE_HOME": str(path / "state"),
        "XDG_DATA_HOME": str(path / "data"), "PYTHONDONTWRITEBYTECODE": "1",
    }
    config = path / "config/orbmux"
    config.mkdir(parents=True)
    return env, config


def orb(env, *args):
    result = subprocess.check_output(["orbmux", *args], cwd=env["HOME"], env=env, text=True)
    return json.loads(result) if result else None


@contextlib.contextmanager
def daemon(env, config):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        address = "127.0.0.1:" + str(sock.getsockname()[1])
    settings = {
        "thread": "desk/main", "listen": address, "control_token": secrets.token_hex(32),
        "workspace": env["HOME"], "worker": [sys.executable, str(ROOT / "tests/worker.py")],
    }
    (config / "orb.json").write_text(json.dumps(settings))
    # The daemon can launch only the synthetic worker by absolute path.
    restricted = dict(env, PATH=str(config.parents[1] / "bin"))
    with subprocess.Popen(["orbmux", "serve"], cwd=env["HOME"], env=restricted) as server:
        try:
            for _ in range(150):
                if server.poll() is not None:
                    raise RuntimeError("Daemon exited during startup")
                if not subprocess.call(["orbmux", "list-sessions"], env=env, cwd=env["HOME"],
                                       stderr=subprocess.DEVNULL, stdout=subprocess.DEVNULL):
                    break
                time.sleep(0.03)
            else:
                raise TimeoutError("Daemon did not start")
            yield address
        finally:
            server.terminate()
