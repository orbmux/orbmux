"""Install exactly the four locally exported Git sources through real Plug reviews."""
import json
import os
import pty
import select
import subprocess
import time


def review(env, *args, accept=True):
    """Reply only to the fixture's allowlisted, interactive review prompts."""
    master, slave = pty.openpty()
    data = b""
    fetches = 0
    confirmed = False
    try:
        with subprocess.Popen(["orbmux", "plug", *args], env=env, cwd=env["HOME"],
                              stdin=slave, stdout=slave, stderr=slave) as child:
            try:
                deadline = time.monotonic() + 20
                while child.poll() is None or select.select([master], [], [], 0)[0]:
                    if time.monotonic() >= deadline:
                        raise TimeoutError(data.decode(errors="replace"))
                    if not select.select([master], [], [], 0.05)[0]:
                        continue
                    data += os.read(master, 16384)
                    if data.count(b"Fetch [y/N]") > fetches:
                        fetches += 1
                        assert fetches <= 3, data
                        os.write(master, b"y\n")
                    elif not confirmed and b"Confirm [y/N/d for diff]" in data:
                        confirmed = True
                        os.write(master, b"y\n" if accept else b"n\n")
            finally:
                if child.poll() is None:
                    child.kill()
    finally:
        os.close(slave)
        os.close(master)
    assert confirmed and (child.returncode == 0) == accept, data
    return data.decode()


def install(env, config, expected):
    shortcut = ("install-distribution", "orbmux/daily.orbmux")
    review(env, *shortcut, accept=False)
    assert not (config / "init.lua").exists()
    assert not (config / "plug-lock.json").exists()
    review(env, *shortcut)
    lock = json.loads((config / "plug-lock.json").read_text())
    assert lock["plugins"] == expected["plugins"], lock
    return lock
