#!/usr/bin/env python3
"""Watch a scoped Orbmux event stream without opening a dashboard."""
import argparse
import json
import re
import signal
import subprocess
import sys
import time

ADDRESS = re.compile(r"[A-Za-z0-9._-]{1,100}/[A-Za-z0-9._-]{1,100}")


def notify(row, dry_run):
    # Desktop notifications can end up on a lock screen or in a history file.
    # Only send an address and fixed wording, never a title or a raw event.
    action = {"approval": "needs approval", "question": "has a question"}
    message = row["thread"] + " " + action.get(row["pending_request"], "needs attention")
    if dry_run:
        print(message, flush=True)
    else:
        subprocess.run(
            ["notify-send", "--app-name=Orbmux", "--", "Orbmux", message],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, timeout=5, check=True,
        )


def apply(data, alerted, dry_run):
    kind = data["kind"]
    if kind == "thread.removed":
        alerted.pop(data["thread"], None)
        return
    if kind == "snapshot":
        rows = data["threads"]
        for thread in alerted.keys() - {row["thread"] for row in rows}:
            del alerted[thread]
    elif "row" in data:
        rows = [data["row"]]
    else:
        return  # Ready record or a future change without a row.

    for row in rows:
        thread, session = row["thread"], row["session"]
        if not ADDRESS.fullmatch(thread) or not ADDRESS.fullmatch(session):
            raise ValueError("invalid address")
        if row["online"] is not True:
            continue
        if row["status"] != "waiting_for_you":
            alerted.pop(thread, None)
        elif alerted.get(thread) != session:
            notify(row, dry_run)
            alerted[thread] = session


def watch(args):
    command = [
        "orbmux", "events", "subscribe", "--format", "jsonl",
        "--address", args.address, "--grant-file", args.grant_file,
    ]
    cursor = None
    alerted = {}
    delay = 1
    while True:
        mode = ["--snapshot"] if cursor is None else ["--after", cursor]
        with subprocess.Popen(command + mode, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE) as stream:
            try:
                for line in stream.stdout:
                    data = json.loads(line)["data"]
                    apply(data, alerted, args.dry_run)
                    cursor = data["cursor"]  # Advance only after successful delivery.
                    delay = 1
                status = stream.wait()
            finally:
                if stream.poll() is None:
                    stream.terminate()
        if status == 9 and cursor is not None:
            cursor = None  # The journal expired. Refresh the visible set.
        elif status == 7:
            time.sleep(delay)
            delay = min(30, delay * 2)
        else:
            return status if status >= 0 else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--address", required=True, help="granting orb's loopback IP:PORT")
    parser.add_argument("--grant-file", required=True, help="file with events.subscribe access")
    parser.add_argument("--dry-run", action="store_true", help="print alerts in this terminal")
    args = parser.parse_args()
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    try:
        return watch(args)
    except KeyboardInterrupt:
        return 130
    except (OSError, subprocess.SubprocessError):
        sys.exit("Cannot run orbmux or deliver a notification. Check PATH and the desktop session.")
    except (KeyError, TypeError, ValueError):
        sys.exit("Unexpected Orbmux event. Check the client version.")


if __name__ == "__main__":
    sys.exit(main())
