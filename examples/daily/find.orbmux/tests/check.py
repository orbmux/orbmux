"""Run the picker through the installed orbmux CLI with synthetic data only."""

import json
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[1]
THREADS = [
    dict(execution_host="edge", thread_id="one", thread_name="Orbit API"),
    dict(execution_host="desk", thread_id="one", thread_name="Orbit API",
         workspace_name="Studio", session_name="Nightly", provider="codex",
         status="waiting_for_you", pending_request="approval",
         last_user_message="request marigold", last_agent_message="completed zircon"),
    dict(execution_host="box", thread_id="two", thread_name="ORBIT"),
    dict(execution_host="box", thread_id="three", thread_name="Fix orbit"),
    dict(execution_host="box", thread_id="four", thread_name="Outermost Rabbit"),
    dict(execution_host="box", thread_id="five", thread_name="東京🪐Release"),
    dict(execution_host="away", thread_id="six", thread_name="v1.2",
         online=False, last_agent_message="hidden offline tail"),
]


def pick(query, *, threads=THREADS, previews=False, width=50):
    with tempfile.TemporaryDirectory() as tmp:
        fixture = Path(tmp, "pane.json")
        fixture.write_text(json.dumps(dict(
            threads=threads, query=query, previews=previews, width=width,
        )), encoding="utf-8")
        result = subprocess.run(
            ["orbmux", "plug", "test", str(ROOT), "--fixture", str(fixture), "--command", "Find"],
            cwd=tmp, capture_output=True, text=True, timeout=5,
        )
    assert result.returncode == 0, result.stderr
    data = json.loads(result.stdout)
    assert data["kind"] == "picker" and data["title"] == "Find · Visible threads"
    return data["rows"]


def addresses(query, **options):
    return [row["address"] for row in pick(query, **options)]


def check():
    assert pick("", threads=[]) == []
    assert addresses("")[0] == "desk/one"
    expected = ["box/two", "desk/one", "edge/one", "box/three", "box/four"]
    for width in (50, 120):
        assert addresses("OrBiT", width=width) == expected
        assert addresses("orbit", width=width, threads=THREADS[::-1]) == expected
        assert addresses("desk/one", width=width) == ["desk/one"]
        row, = pick("京🪐ls", width=width)
        assert row["address"] == "box/five"
        assert row["highlights"] == [2, 3, 6, 9], row
    # A notification address must beat the same text inside a public title.
    alias = dict(THREADS[1], thread_name="edge/one")
    assert addresses("edge/one", threads=[alias, THREADS[0]]) == ["edge/one", "desk/one"]
    # Host addresses preserve case even in a case-insensitive search.
    case = [dict(THREADS[0], execution_host=host) for host in ("Desk", "desk")]
    assert addresses("desk/one", threads=case) == ["desk/one", "Desk/one"]
    assert addresses("Desk/one", threads=case[::-1]) == ["Desk/one", "desk/one"]
    # Equal metadata and status still produce stable ordering on a refresh.
    twins = [THREADS[0], dict(THREADS[0], execution_host="desk")]
    assert addresses("orbit", threads=twins) == ["desk/one", "edge/one"]
    assert addresses("orbit", threads=twins[::-1]) == ["desk/one", "edge/one"]
    assert addresses("orbit", threads=twins[:1]) == ["edge/one"]
    for query in ("stud", "nght", "cdx", "dsk/on"):
        row, = pick(query)
        assert row["address"] == "desk/one"
        assert "desk/one" in row["preview"]
        assert all(any(value in line for line in row["preview"])
                   for value in ("Studio", "Nightly", "codex", "approval"))
    assert addresses("v1.2") == ["away/six"]
    assert pick("v1X2") == []
    assert pick("é", threads=[dict(execution_host="x", thread_id="x", thread_name="ÅΩ")]) == []
    for query, source in [("marigold", "user"), ("zircon", "agent")]:
        assert pick(query) == []
        row, = pick(query, previews=True)
        assert row["address"] == "desk/one"
        assert f"Matched {source} message" in row["preview"]
        assert query not in json.dumps(row)
        assert pick(query) == []
    assert pick("hidden offline tail", previews=True) == []
    assert addresses("Studio", previews=False) == ["desk/one"]
    print("Find passed ranking, identity, scope, Unicode and excerpt checks")


if __name__ == "__main__":
    check()
