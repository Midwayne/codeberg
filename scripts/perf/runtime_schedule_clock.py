"""Replay missed intervals and clock reversal with no browser requests."""

import json
import time
from pathlib import Path

from .runtime_api import running
from .runtime_busy import schedule
from .runtime_fixture import fixture
from .runtime_matrix import sqlite_store
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports

HOUR = 3_600_000


def now():
    return time.time_ns() // 1_000_000


def set_offset(home, milliseconds):
    temp = home / "offset.tmp"
    temp.write_text(str(milliseconds))
    temp.replace(home / "offset")


def until(condition, seconds=12):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if condition():
            return
        time.sleep(0.05)
    raise TimeoutError("scheduled state did not advance")


def journals(store):
    return [json.loads(p.read_text()) for p in (store / ".runs").glob("*/*/run.json")]


def replay(launcher, root, home, storage, owner):
    store = fixture(home).parent
    if storage == "sqlite":
        sqlite_store(root, home, store)

    due = now() + HOUR
    queue = schedule(store, due)
    (job,) = json.loads(queue.read_text())
    deleted = dict(job, id="deleted", chatId="missing", dueAt=now() - HOUR)
    queue.write_text(json.dumps([deleted, dict(job, everySeconds=3600)]))

    def jobs():
        return json.loads(queue.read_text())

    set_offset(home, 0)
    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        check_ports(url, launcher, web_owner=owner)
        until(lambda: jobs()[0]["status"] == "cancelled")
        if journals(store):
            raise ValueError("deleted or future occurrence was admitted")

        # Jump past three occurrences and leave half an interval before the next.
        wake = now()
        set_offset(home, 3 * HOUR + HOUR // 2)
        until(lambda: jobs()[1]["occurrence"] == 1)
        (first,) = journals(store)
        if first["requestId"] != "scheduled-0" or jobs()[1]["dueAt"] != due + 3 * HOUR:
            raise ValueError("missed intervals were not coalesced")

        set_offset(home, -HOUR)
        ticks = home / "ticks"
        previous = ticks.stat().st_size
        until(lambda: ticks.stat().st_size >= previous + 2)
        if journals(store) != [first]:
            raise ValueError("backward clock change replayed an occurrence")

        set_offset(home, 4 * HOUR + HOUR // 2)
        until(lambda: jobs()[1]["occurrence"] == 2)
        runs = journals(store)
        if sorted(run["requestId"] for run in runs) != ["scheduled-0", "scheduled-1"]:
            raise ValueError("wrong recurring identities")
        if any(run["status"] != "completed" for run in runs):
            raise ValueError("unfinished scheduled run")

    delay = first["createdAt"] - wake - 3 * HOUR - HOUR // 2
    return f"first admission {delay} ms after simulated wake"


if __name__ == "__main__":
    run_cases(__doc__, replay)
