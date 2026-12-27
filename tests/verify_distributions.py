"""Repeat the installed distribution exercise with fresh homes and private sockets."""

import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
SUITES = (
    "plug_distributions",
    "distribution_interfaces",
    "plug_update_runtime",
    "plug_sharing",
    "interface_replacement",
    "terminal_switch",
    "plugin_draft_isolation",
)


def build_tests():
    # Let Cargo locate the binaries even with a custom target directory.
    command = ["cargo", "test", "--offline", "--locked", "--no-run", "--message-format=json"]
    for suite in SUITES:
        command.extend(["--test", suite])
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, text=True)
    executables = {}
    for line in result.stdout.splitlines():
        item = json.loads(line)
        if item["reason"] == "compiler-message":
            print(item["message"]["rendered"], end="")
        if item["reason"] == "compiler-artifact" and "test" in item["target"]["kind"]:
            executables[item["target"]["name"]] = item["executable"]
    result.check_returncode()
    return executables


def exercise(executables, attempt):
    print(f"Distribution trial {attempt} of 2", flush=True)
    evidence = []
    # Pass no personal settings, credentials, editor, tmux server or provider
    # environment. Each fixture enables only its own local upload-pack shim.
    # Keep socket paths short even on hosts with a long TMPDIR.
    with TemporaryDirectory(prefix="od-", dir="/tmp") as home:
        env = {
            "PATH": os.environ["PATH"],
            "HOME": home,
            "TMPDIR": home,
            "XDG_CONFIG_HOME": f"{home}/config",
            "XDG_STATE_HOME": f"{home}/state",
            "XDG_DATA_HOME": f"{home}/data",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_ALLOW_PROTOCOL": "ssh",
            "GIT_SSH_COMMAND": "false",
            "GIT_TERMINAL_PROMPT": "0",
            "TERM": "xterm-256color",
            "LANG": "C.UTF-8",
        }
        for suite in SUITES:
            print(f"Running {suite}", flush=True)
            result = subprocess.run(
                [executables[suite], "--test-threads=4", "--show-output"],
                cwd=ROOT, env=env, text=True,
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            )
            print(result.stdout, flush=True)
            result.check_returncode()
            for line in result.stdout.splitlines():
                if line.startswith("distribution-evidence "):
                    evidence.append(json.loads(line.split(" ", 1)[1]))
    if len(evidence) != 1:
        raise SystemExit("Expected one distribution workflow report per trial")
    return evidence[0]


if __name__ == "__main__":
    for version in (["rustc", "--version"], ["git", "--version"], ["tmux", "-V"]):
        subprocess.run(version, check=True)
    binaries = build_tests()
    if exercise(binaries, 1) != exercise(binaries, 2):
        raise SystemExit("Distribution trials produced different results")
    print("Both trials matched revisions, fetches, approvals and activations.")
