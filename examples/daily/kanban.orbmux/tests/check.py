"""Verify the standalone board with the installed Orbmux and synthetic threads."""

import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

PLUGIN = Path(__file__).resolve().parents[1]
THREADS = [
    dict(execution_host="desk", thread_id="main", thread_name="Build 東京",
         workspace_name="Studio", session_name="Launch", status="working"),
    dict(execution_host="orb", thread_id="main", thread_name="Review tests",
         provider="codex", status="waiting_for_you", pending_request="approval",
         last_user_message="synthetic excerpt"),
    dict(execution_host="orb", thread_id="docs", status="ready_for_review"),
    dict(execution_host="away", thread_id="main", status="working", online=False),
]


def board(root, width, query="", threads=THREADS, previews=False):
    fixture = root / "pane.json"
    fixture.write_text(json.dumps(dict(threads=threads, query=query, previews=previews)))
    output = subprocess.check_output([
        "orbmux", "plug", "test", PLUGIN, "--command", "Kanban",
        "--width", str(width), "--fixture", fixture,
    ], cwd=root)
    report = json.loads(output)
    assert report["editable"] is False
    assert set(report["mappings"]) == set("hjkl")
    assert b"synthetic excerpt" not in output
    layout = report["regions"]
    lines = [entry["text"] for entry in layout["drawings"]]
    return layout["selected"], layout["regions"], "\n".join(lines)


def check_layout(root, width):
    selected, regions, text = board(root, width)
    assert selected == "orb/main"
    assert [(r["id"], r["thread"]) for r in regions] == [
        ("orb/main", 2), ("desk/main", 1), ("orb/docs", 3), ("away/main", 4)
    ]
    assert "> Review tests" in text and "approval  orb/main" in text
    assert "Build 東京" in text and "offline  away/main" in text
    if width == 120:
        assert len({r["row"] for r in regions}) == 1
        assert len({r["column"] for r in regions}) == 4
    else:
        assert len({r["row"] for r in regions}) == 4
        assert {r["column"] for r in regions} == {1}
    for query in ("東京", "sTudio", "launch", "desk/main"):
        assert board(root, width, query)[0] == "desk/main"
    assert board(root, width, "CODEX")[0] == "orb/main"
    assert board(root, width, "excerpt", previews=True)[0] == "orb/main"
    assert board(root, width, "excerpt")[:2] == (None, [])
    assert "No matches" in board(root, width, "missing")[2]
    assert "No threads" in board(root, width, threads=[])[2]

    same = [dict(THREADS[1], execution_host="laptop-workspace", thread_id=name)
            for name in ("alpha", "beta")]
    _, _, detail = board(root, width, threads=same)
    assert "/alpha" in detail and "/beta" in detail, detail
    many = [dict(execution_host="worker", thread_id=f"job{i}", thread_name="界" * 150)
            for i in range(75)]
    _, visible, text = board(root, width, threads=many)
    assert len(visible) == 60 and "60 of 75" in text and "/ filter" in text
    assert "界" in text and "…" in text
    assert board(root, width, "job74", many)[0] == "worker/job74"


def check_transitions(root, width):
    fixture = root / "agents.json"
    fixture.write_text(json.dumps({"threads": [
        dict(execution_host=host, thread_id="main") for host in ("desk", "orb")
    ]}))
    steps = root / "steps.lua"
    steps.write_text("""
        local target = "orb/main"
        return {
          {action="agent.start", target=target, expect={status="working"}},
          {action="agent.question", target=target, expect={status="waiting_for_you", pending="question"}},
          {action="host.disconnect", target=target, expect={online=false, pending="question"}},
          {action="host.reconnect", target=target, expect={online=true, pending="question"}},
          {action="agent.finish", target=target, expect={status="turn_finished", pending="none"}},
        }
    """)
    output = subprocess.check_output([
        "orbmux", "plug", "playground", PLUGIN, "--command", "Kanban", "--headless",
        "--fixture", fixture, "--scenario", steps, "--width", str(width),
    ], cwd=root)
    assert [step["target"] for step in json.loads(output)["checkpoints"]] == ["orb/main"] * 5


if __name__ == "__main__":
    with TemporaryDirectory() as home:
        for width in (50, 120):
            check_layout(Path(home), width)
            check_transitions(Path(home), width)
    print("Kanban layout, filtering and live scenarios passed at 50 and 120 columns")
