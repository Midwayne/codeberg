"""Reconcile background jobs before opening a project, then restart and delete."""

import json
from pathlib import Path

from .runtime_api import read, request, running
from .runtime_browse import OTHER, prepare
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM
from .runtime_projects import selected
from .runtime_schedule_clock import until
from .runtime_session_cases import run_cases
from .runtime_session_rollback import contents
from .runtime_startup import check_ports

ROUTE = "/api/schedules"
STATES = ("running", "cancelling", "completed", "failed", "cancelled", "interrupted")


def seed(store, states):
    directory = store / ".jobs" / "seed"
    directory.mkdir(parents=True)
    for index, status in enumerate(states):
        job = {
            "id": f"{index:032x}",
            "chatId": "seed",
            "sourceRunId": "source",
            "tool": "grep",
            "args": {"pattern": "chunk"},
            "fingerprint": "synthetic",
            "createdAt": index + 1,
            "status": status,
        }
        if status not in ("running", "cancelling"):
            job.update(finishedAt=10, output={"synthetic": True})
        (directory / f"{job['id']}.json").write_text(json.dumps(job))
    return directory


def interrupted(directory):
    return all(
        json.loads((directory / f"{i:032x}.json").read_text())["status"]
        == "interrupted"
        for i in range(2)
    )


def verify(rows):
    expected = [*reversed(STATES[2:]), "interrupted", "interrupted"]
    if [row["backgroundStatus"] for row in rows] != expected:
        raise ValueError("wrong recovered background outcomes")

    for row in rows:
        if row["backgroundStatus"] == "interrupted" and row["status"] != "failed":
            raise ValueError("uncertain call shown as successful")
        if row.keys() & {"args", "output", "fingerprint", "progress"}:
            raise ValueError("private tool details escaped the summary")


def replay(launcher, root, home, storage, owner):
    first, second = prepare(home, 1, 1)
    store = first.parent
    if storage == "sqlite":
        sqlite_store(root, home, store)

    directory = seed(store, STATES)
    other = seed(second.parent, ["completed"])
    previous = contents(directory)
    independent = contents(other)
    preload = Path(__file__).with_name("runtime_admission.mjs")

    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        until(lambda: interrupted(directory))
        rows = read(url, ROUTE)
        verify(rows)
        for row in rows[-2:]:
            result = read(url, f"{ROUTE}/{row['id']}/cancel", method="POST", body={})
            if result["stopping"] or not row.get("error"):
                raise ValueError("uncertain call did not remain terminal")

        saved = contents(directory)
        for name, data in previous.items():
            if json.loads(data).get("finishedAt") == 10 and saved[name] != data:
                raise ValueError("terminal job rewritten during recovery")

    with running(launcher, root, home, preload=preload) as url:
        if read(url, ROUTE) != rows or contents(directory) != saved:
            raise ValueError("restart changed recovered background jobs")

        with request(url, ITEM, method="DELETE", status=204):
            pass
        if read(url, ROUTE) or directory.exists():
            raise ValueError("deleted chat left background jobs")

        (survivor,) = read(url, ROUTE, headers=selected(OTHER))
        if (
            survivor["backgroundStatus"] != "completed"
            or contents(other) != independent
        ):
            raise ValueError("cleanup crossed projects")

    if (home / "demo-tools").exists():
        raise ValueError("recovery repeated a demo tool")


if __name__ == "__main__":
    run_cases(__doc__, replay)
