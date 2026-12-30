"""Run the v0.0.1 candidate from disposable homes with no provider credentials."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from install import install
from sandbox import profile, daemon, orb
from terminal import screen, standalone, wait_for

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import release
import handoff
import navigation
import profiles


def exercise(binary, tmux_plugin):
    with tempfile.TemporaryDirectory(prefix="daily-", dir="/tmp") as work:
        root = Path(work)
        dest = root / "sources"
        revision = release.build(dest)
        expected = json.loads((ROOT / "plug-lock.json").read_text())
        source = "https://github.com/orbmux/daily.orbmux.git"
        print("Candidate", revision, flush=True)
        fixtures, _ = profile(root / "fixtures", binary)
        for name, plugin in expected["plugins"].items():
            print(name, plugin["commit"], flush=True)
            test = dest / (name + ".orbmux") / "tests/check.py"
            subprocess.run([sys.executable, test], cwd=root, env=fixtures, check=True)

        # Only the installed tmux entry and its two runtime scripts travel with the binary.
        (root / "tmux").mkdir()
        entry = root / "orbmux.tmux"
        shutil.copy(tmux_plugin, entry)
        for file in ("orbmux.tmux", "console.bash"):
            shutil.copy(tmux_plugin.parent / "tmux" / file, root / "tmux" / file)

        env, config = profile(root / "copied", binary)
        with daemon(env, config):
            profiles.copied(root, env, config, dest, release)

        for width in (50, 120):
            work = root / str(width)
            # Later update tests modify only this private remote.
            origins = work / "sources"
            shutil.copytree(dest, origins)
            env, config = profile(work / "fresh", binary)
            if width == 50:
                env["NO_COLOR"] = "1"
            lock = install(release.local_sources(origins, env), config, expected)
            assert lock["distributions"][source]["commit"] == revision
            with daemon(env, config):
                standalone(env, width)
                with screen(work, env, width) as term:
                    navigation.check(term, lambda *args: orb(env, *args))
            print(width, "standalone, scope, picker, board and preview checks passed", flush=True)

            env, config = profile(work / "editor", binary)
            review_env = release.local_sources(origins, env)
            install(review_env, config, expected)
            with daemon(env, config) as address:
                orb(env, "say", "Finish integration")
                wait_for(lambda: str(orb(env, "status")), "Sapphire build passed")
                handoff.check(work, env, config, entry, width, address)
            print(width, "alerts, tmux, editor, draft recovery and discard passed", flush=True)

            env, config = profile(work / "existing", binary)
            with daemon(env, config):
                updated = profiles.existing(work, env, config, origins, release, width)
            print(width, "personal setup, update and rollback passed", updated, flush=True)
        return revision, lock, updated


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tmux-plugin", type=Path, required=True)
    args = parser.parse_args()
    binary = shutil.which("orbmux")
    if not binary or not __debug__:
        parser.error("Use an installed orbmux on PATH and enable Python assertions")
    subprocess.run([binary, "--version"], check=True)
    subprocess.run(["tmux", "-V"], check=True)
    first = exercise(binary, args.tmux_plugin.resolve())
    if exercise(binary, args.tmux_plugin.resolve()) != first:
        raise SystemExit("Candidate selections diverged")
    print("Both runs passed and selected the same commits.")
