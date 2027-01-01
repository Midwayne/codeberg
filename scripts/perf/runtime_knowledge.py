"""Verify saved study notes across projects with automatic studies disabled."""

import json

from .runtime_api import read, request, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT
from .runtime_projects import selected
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports
from .runtime_worker_trace import PRELOAD, workers

STUDY = "/api/learning/codebase"
MARKER = "synthetic-credential-marker"


def replay(launcher, root, home, storage, owner):
    prepare(home, 1, 1)
    folder = home / "projects" / PROJECT / "learning"
    folder.mkdir()
    saved = folder / "codebase-learnings.json"
    record = dict(
        status="failed",
        updated_at="2026-01-02T00:00:00.000Z",
        studied_at="2026-01-01T00:00:00.000Z",
        notes="Saved synthetic finding",
        files=["sample/lib.rs"],
        error=f"Study failed: Bearer {MARKER}",
    )
    saved.write_text(json.dumps(record))
    original = saved.read_bytes()
    with running(launcher, root, home, preload=PRELOAD) as url:
        check_ports(url, launcher, web_owner=owner)
        initial = workers(home)
        first = read(url, STUDY)
        if first["active"] or first["status"] != "failed" or MARKER in first["error"]:
            raise ValueError("unexpected study status or unredacted provider error")
        if first["notes"] != record["notes"] or first["files"] != record["files"]:
            raise ValueError("previous study lost on failed refresh")

        other = read(url, STUDY, headers=selected(OTHER))
        if other["status"] != "idle" or other.get("notes"):
            raise ValueError("second project saw the first project's findings")
        viewed = workers(home)

        with request(url, STUDY, method="POST", body={}, status=409):
            pass
        if read(url, STUDY) != first:
            raise ValueError("disabled study changed the saved result")
        attempted = workers(home)

    if saved.read_bytes() != original:
        raise ValueError("reading or rejecting study altered stored findings")
    return f"workers for view +{viewed-initial}, disabled study +{attempted-viewed}"


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
