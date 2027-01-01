"""Compare offline recovery selection with actual checkpoint reads at startup."""

import fcntl
import json
import os
import subprocess
from pathlib import Path
from time import perf_counter

from .runtime_api import read, running
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM
from .runtime_row_recovery import first_list, interrupted
from .runtime_session_cases import run_cases
from .runtime_session_rollback import contents
from .runtime_startup import check_ports

PENDING = [["seed", "run"]]


def observe(launcher, root, home, owner):
    trace = home / "opened"
    trace.write_text("")
    started = perf_counter()
    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        first_list(url)
        record = read(url, ITEM)
        elapsed = round((perf_counter() - started) * 1000, 2)
        check_ports(url, launcher, web_owner=owner)

    return [row.split() for row in trace.read_text().splitlines()], record, elapsed


def compare(reader, store, expected, storage="json"):
    before = contents(store)
    result = subprocess.check_output([reader, store, storage], timeout=10)
    if json.loads(result) != expected or contents(store) != before:
        raise ValueError("selection mismatch or store changed during inspection")


def during_admission(reader, store, storage):
    """Model a cooperating admission process on a stopped fixture."""
    before = contents(store)
    descriptor = os.open(store, os.O_RDONLY | os.O_DIRECTORY)
    try:
        fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
        result = subprocess.run(
            [reader, store, storage], capture_output=True, timeout=5
        )
    finally:
        os.close(descriptor)

    if not result.returncode or result.stdout or contents(store) != before:
        raise ValueError("recovery must refuse an occupied project without changes")


def replay(launcher, root, home, storage, owner):
    store = interrupted(home)
    reader = root / "target/release/examples/recovery_compare"
    if storage == "sqlite":
        sqlite_store(root, home, store)

    during_admission(reader, store, storage)

    if storage == "sqlite":
        original = None
        for case in ("interrupted", "current", "missing"):
            if case == "missing":
                journal = store / ".runs" / "seed" / "run" / "run.json"
                journal.rename(home / "missing-checkpoint")

            compare(reader, store, PENDING, storage)
            observed, record, _ = observe(launcher, root, home, owner)
            if observed != PENDING or (original is not None and original != record):
                raise ValueError("SQLite recovery changed run selection or saved data")
            original = record
        return

    marker = store / ".meta" / "seed.json"
    path = store / "seed.json"
    original = None
    for case in ("interrupted", "current", "wrong-id", "stale", "missing", "verified"):
        if case == "wrong-id":
            cached = json.loads(marker.read_text())
            cached["savedRunId"] = "old"
            marker.write_text(json.dumps(cached))
        elif case == "stale":
            replacement = home / "replacement"
            replacement.write_bytes(path.read_bytes())
            replacement.replace(path)
        elif case == "missing":
            marker.unlink()

        expected = [] if case in ("current", "verified") else PENDING
        compare(reader, store, expected)
        observed, record, _ = observe(launcher, root, home, owner)
        if observed != expected:
            raise ValueError(f"{case} owner opened {observed} instead of {expected}")
        if original is None:
            original = record
        elif original != record:
            raise ValueError(f"{case} recovery changed an already saved chat")


if __name__ == "__main__":
    run_cases(__doc__, replay)
