"""Verify resource collector handoff through both packaged listeners."""

from pathlib import Path
from time import monotonic, sleep

from .runtime_api import read, running
from .runtime_fixture import fixture
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports

ROUTE = "/api/settings/resources"


def await_collector(url, expected, seconds):
    deadline = monotonic() + seconds
    while monotonic() < deadline:
        snapshot = read(url, ROUTE)
        if snapshot["collector"] == expected and snapshot["collectorId"]:
            return snapshot["collectorId"]
        sleep(0.2)

    raise ValueError(f"missing {expected} collector after handoff")


def replay(launcher, root, home, storage, owner):
    fixture(home)
    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        check_ports(url, launcher, web_owner=owner)
        daemon = await_collector(url, "daemon", 5)
        worker = await_collector(url, "worker", 5)
        snapshot = read(url, ROUTE)
        if snapshot["collectorId"] != worker or worker == daemon:
            raise ValueError("unstable fallback")

        if await_collector(url, "daemon", 36) != daemon:
            raise ValueError("retry lost the daemon history")


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
