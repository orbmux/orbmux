"""Exercise the installed client with synthetic, public dashboard data."""

import json
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]


def home(data, key=None, width=50, **extra):
    with tempfile.TemporaryDirectory() as tmp:
        fixture = Path(tmp, "home.json")
        fixture.write_text(json.dumps(dict(dashboard=data, dashboard_key=key, width=width, **extra)))
        return json.loads(subprocess.check_output(
            ["orbmux", "plug", "test", ROOT, "--fixture", fixture, "--dashboard", "home"],
            cwd=tmp,
        ))


def text(screen):
    return "\n".join(d["text"] for d in screen["regions"]["drawings"])


def session(host, workspace="", name="Inbox"):
    return dict(session_host=host, session_id="main", session_name=name,
                workspace_name=workspace, online=True)


def thread(host, owner, status="working", **extra):
    return dict(owner, execution_host=host, thread_id="job", status=status,
                thread_name="Same name", **extra)


def first_launch():
    empty = home({})
    assert not empty["editable"] and "No sessions" in text(empty)
    assert set("woWjknsJegm") <= empty["mappings"].keys()
    for key, action in [("s", "session_create"), ("W", "workspace_create"), ("w", "workspace_browse")]:
        assert home({}, key)["action"] == action
    data = {"sessions": [session("local")], "selected_session": "local/main"}
    assert "Unassigned" in text(home(data)) and "empty" in text(home(data))
    assert home(data, "o")["action"] == "session_select"
    assert home(data, "m")["action"] == "session_membership"
    compose = home(data, "n")
    assert compose["action"] == "thread_create"
    assert compose["target"][0]["session_host"] == "local"
    assert compose["target"][1] is None  # The host owns execution selection.


def projects():
    alpha, beta = session("east", "Alpha"), session("west", "Beta")
    rows = [
        thread("east", alpha),
        thread("build", alpha, "ready_for_review"),
        thread("west", beta, "waiting_for_you", pending_request="approval"),
        thread("dev", alpha, "waiting_for_you", pending_request="question"),
        thread("offline", beta, "waiting_for_you", online=False),
    ]
    data = dict(sessions=[alpha, beta], selected_session="east/main", threads=rows)
    for width in (50, 120):
        screen = home(data, width=width, threads=rows[::-1])
        labels = text(screen)
        assert "Daily" in labels and "Alpha" in labels and "Beta" not in labels
        assert "1 waiting elsewhere" in labels and "question" in labels and "review" in labels
        cells = screen["regions"]
        assert cells["selected"] == "dev/job"
        assert [x["address"] for x in cells["titles"]] == ["dev/job", "build/job", "east/job"]
        for item in cells["regions"]:
            if "thread" in item:
                row = rows[::-1][item["thread"] - 1]
                assert item["id"] == row["execution_host"] + "/job"
                assert item["height"] == (2 if width == 50 else 1)
        everything = home(data, "g", width)
        assert "All sessions" in text(everything) and "approval" in text(everything)
        assert "offline" in text(everything) and "waiting elsewhere" not in text(everything)
        assert everything["regions"]["selected"] == "dev/job"
    assert home(data, "j")["regions"]["selected"] == "build/job"
    assert "/" not in home(data, "J")["regions"]["selected"]
    assert home(data, "o")["target"]["execution_host"] == "dev"
    assert home(data, "n")["target"][0]["session_host"] == "east"
    assert "All sessions" in text(home(dict(data, selected_session="missing/main")))
    scoped = dict(data, workspace="Alpha")
    assert "Beta" not in text(home(scoped)) and "elsewhere" not in text(home(scoped))
    assert home(scoped, "g")["action"] == "workspace_browse"


def addresses():
    identity = "9d928105-f655-41c5-918e-d6cb7add08FF"
    huge = session("laptop-workspace", "Backend API", "Migrate PostgreSQL to new cloud underlay")
    row_text = text(home(dict(sessions=[huge]))).splitlines()[-1]
    assert len(row_text) <= 50 and "[empty]" in row_text and "/main" in row_text, row_text
    ws = session("east", "Studio", "Release")
    row = dict(thread("laptop-workspace", ws, provider="codex"), thread_id=identity)
    for width in (50, 120):
        screen = home(dict(sessions=[ws], threads=[row]), width=width)
        detail, = [line for line in text(screen).splitlines() if "9d928105" in line]
        assert "Studio/Release" in detail and "codex" in detail and "…" in detail, detail
        assert len(detail) <= (48 if width == 50 else 60), detail
        assert screen["regions"]["selected"] == "laptop-workspace/" + identity


def long_session_keys():
    # Each invocation mounts a fresh view, as happens on a named reload.
    host = "a" * 99
    identity = "b" * 99
    first = dict(session(host + "1"), session_id=identity + "1")
    other_owner = dict(first, session_host=host + "2")
    other_id = dict(first, session_id=identity + "2")

    def keys(*sessions):
        layout = home(dict(sessions=sessions))["regions"]
        return [r["id"] for r in layout["regions"]]

    initial = keys(first, other_owner, other_id)
    assert len(set(initial)) == 3
    assert all("/" not in key and len(key.encode()) <= 128 for key in initial)
    assert keys(other_id, first, other_owner) == [initial[2], initial[0], initial[1]]
    assert keys(other_owner) == [initial[1]]
    request = home(dict(sessions=[other_owner, first]), "n")
    assert request["target"][0]["session_host"] == other_owner["session_host"]
    assert request["target"][0]["session_id"] == other_owner["session_id"]


def crowded():
    # Exercise full-length identities and multi-cell display names. All 100
    # visible rows must fit both the drawing count and canvas byte budgets.
    sessions = [
        dict(session("a" * 100, "東" * 60, "西" * 60), session_id=f"{i:0100d}")
        for i in range(53)
    ]
    rows = [
        dict(thread("b" * 100, item, provider="c" * 180), thread_id=item["session_id"])
        for item in sessions
    ]
    data = dict(sessions=sessions, threads=rows)
    first = home(data)
    assert "Page 1/2" in text(first)
    assert len(first["regions"]["regions"]) == 100
    second = home(data, "]")
    assert "Page 2/2" in text(second)
    assert len(second["regions"]["regions"]) == 6
    assert second["regions"]["selected"] is None
    assert second["regions"]["titles"][0]["address"].endswith("50")
    assert home(dict(threads=[dict(rows[0], online=False)]), "o")["kind"] == "buffer"
    assert home(dict(sessions=[dict(sessions[0], deletion_pending=True)]), "n")["kind"] == "buffer"


if __name__ == "__main__":
    first_launch()
    projects()
    addresses()
    long_session_keys()
    crowded()
    print("Daily home checks passed")
