"""Race two disposable launchers for a scheduled tool call in the same home."""

from pathlib import Path

from .runtime_api import running
from .runtime_busy import schedule
from .runtime_fixture import fixture, launch
from .runtime_matrix import sqlite_store
from .runtime_schedule_clock import journals, now, until
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports


def compete(launcher, root, home, preload, gate):
    with (home / "contender.log").open("wb") as log:
        second = launch(launcher, home, root=root, log=log, preload=preload)
        try:
            until(
                lambda: second.poll() is not None
                or len(list(home.glob("reserved-*"))) == 2
            )
            refused = second.poll() not in (None, 0)
            gate.unlink()
            until(lambda: (home / "demo-tools").exists())
            if not refused:
                until(lambda: len((home / "demo-tools").read_text().splitlines()) >= 2)
        finally:
            gate.unlink(missing_ok=True)
            if second.poll() is None:
                second.terminate()
                second.wait(timeout=30)
    return refused


def replay(launcher, root, home, storage, owner):
    store = fixture(home).parent
    if storage == "sqlite":
        sqlite_store(root, home, store)

    schedule(store, now() - 1000, prompt="chunk")
    gate = home / "hold-reservation"
    gate.touch()
    preload = Path(__file__).with_suffix(".mjs")
    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        until(lambda: len(list(home.glob("reserved-*"))) == 1)
        refused = compete(launcher, root, home, preload, gate)
        until(lambda: any(run["status"] == "completed" for run in journals(store)))

    calls = (home / "demo-tools").read_text().splitlines()
    if calls != ["grep"] or not refused:
        raise ValueError(
            f"competing launch refused={refused}, observed {len(calls)} tool calls"
        )

    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)

    (run,) = journals(store)
    if run["requestId"] != "scheduled-0" or run["status"] != "completed":
        raise ValueError("restart lost the scheduled occurrence")


if __name__ == "__main__":
    run_cases(__doc__, replay)
