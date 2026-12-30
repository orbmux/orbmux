"""Reproduce the v0.0.1 Git origins and run Plug against them without network access."""
import argparse
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
PLUGINS = ("find", "home", "kanban")
SOURCES = (*PLUGINS, "daily")
# Publish only the files in the release manifest. Never copy a working tree or .git.
DAILY = ("README.md", "init.lua", "plug-lock.json", "plugin/daily-attach.lua",
         *(f"lua/plugins/{name}.lua" for name in PLUGINS),
         "release.py", "notify_waiting.py", ".github/workflows/check.yml",
         "tests/verify.py", "tests/install.py", "tests/terminal.py",
         "tests/worker.py", "tests/sandbox.py", "tests/alerts.py", "tests/handoff.py", "tests/navigation.py", "tests/profiles.py")
STAMP = "2026-12-28T00:00:00Z"


def commit(repo, message):
    # Synthetic release snapshots have stable IDs even across fresh checkouts.
    env = dict(PATH=os.environ["PATH"], GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL=os.devnull, GIT_AUTHOR_DATE=STAMP, GIT_COMMITTER_DATE=STAMP)
    def git(*args):
        return subprocess.check_output(
            ["git", "-c", "user.name=Orbmux release", "-c", "user.email=release@example.invalid",
             *args], env=env, cwd=repo, text=True).strip()

    if not (repo / ".git").exists():
        git("init", "--quiet", "--template=", "-b", "main", "--object-format=sha1")
    git("add", "--", ".")
    git("commit", "-qm", message)
    return git("rev-parse", "HEAD")


def export(source, repo, files):
    repo.mkdir()
    for name in ("LICENSE", *files):
        src = (ROOT if name == "LICENSE" else source) / name
        dst = repo / name
        if not src.is_file() or src.resolve() != src:
            raise SystemExit(f"Missing or linked release file: {src}")
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes(src.read_bytes())
        dst.chmod(0o644)
    return commit(repo, f"Package {repo.name} v0.0.1")


def build(dest, *, lock_only=False):
    """Build fresh independent plugin histories before sealing the configuration."""
    dest.mkdir()
    lock = {"version": 1, "plugins": {}}
    files = list(DAILY)
    for name in PLUGINS:
        slug = f"{name}.orbmux"
        plugin = ("README.md", f"plugin/{name}.lua", "tests/check.py")
        rev = export(ROOT / slug, dest / slug, plugin)
        files.extend(f"{slug}/{f}" for f in plugin)
        lock["plugins"][name] = {
            "source": f"https://github.com/orbmux/{slug}.git", "requested": "HEAD", "commit": rev,
        }
    if lock_only:
        print(json.dumps(lock, indent=2))
        return
    if json.loads((ROOT / "plug-lock.json").read_text()) != lock:
        raise SystemExit("Plugin revisions changed. Review sources and regenerate plug-lock.json.")
    rev = export(ROOT, dest / "daily.orbmux", files)
    return rev


def local_sources(dest, env):
    """Redirect only this child process to an allowlist of local upload-pack servers."""
    command = shlex.join([sys.executable, str(Path(__file__).resolve()), "upload", str(dest)])
    return dict(env, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull,
                GIT_ALLOW_PROTOCOL="ssh", GIT_SSH_VARIANT="ssh", GIT_SSH_COMMAND=command,
                GIT_CONFIG_COUNT="1", GIT_CONFIG_KEY_0="url.ssh://git@local/.insteadOf",
                GIT_CONFIG_VALUE_0="https://github.com/orbmux/")


def upload(dest, request):
    for name in SOURCES:
        if request == f"git-upload-pack '/{name}.orbmux.git'":
            os.execlp("git", "git", "upload-pack", str(Path(dest) / f"{name}.orbmux" / ".git"))
    raise SystemExit("Source is outside the local release")


def demo(root, repos):
    """Keep the review, daemon, sample work and drafts in a disposable profile."""
    binary = shutil.which("orbmux")
    if not binary:
        raise SystemExit("Put the Orbmux binary on PATH before starting the demo.")
    sys.dont_write_bytecode = True
    sys.path.insert(0, str(ROOT / "tests"))
    from sandbox import daemon, orb, profile

    env, config = profile(root, binary)
    print("Temporary Daily demo · sample agents only · drafts disappear on exit", flush=True)
    result = subprocess.call(["orbmux", "plug", "install-distribution", "orbmux/daily.orbmux"],
                             cwd=env["HOME"], env=local_sources(repos, env))
    if result:
        return result
    with daemon(env, config):
        orb(env, "say", "Finish integration")
        row = orb(env, "park", "Review", "--name", "Canary", "--session", "desk/main")
        orb(env, "--thread", "desk/" + row["thread_id"], "send")
        return subprocess.call(["orbmux"], cwd=env["HOME"], env=env)


def main():
    if len(sys.argv) >= 5 and sys.argv[1] == "upload":
        upload(sys.argv[2], sys.argv[-1])
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_subparsers(dest="action", required=True)
    mode.add_parser("build", help="export the Git repositories").add_argument("dest", type=Path)
    mode.add_parser("lock", help="print the lock for the current plugin snapshots")
    mode.add_parser("demo", help="try Daily with a temporary home and sample agents")
    mode.add_parser("plug", help="run an interactive Plug operation against this kit").add_argument(
        "args", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.action == "build":
        print(build(args.dest))
        return
    with tempfile.TemporaryDirectory() as tmp:
        repos = Path(tmp) / "origins"
        build(repos, lock_only=args.action == "lock")
        if args.action == "demo":
            raise SystemExit(demo(Path(tmp) / "demo", repos))
        if args.action == "plug":
            raise SystemExit(subprocess.call(["orbmux", "plug", *args.args],
                                            env=local_sources(repos, os.environ)))


if __name__ == "__main__":
    main()
