"""Stop a demo agent during scheduled dispatch and verify restart identity."""

import json
from functools import partial
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import running
from .runtime_busy import schedule
from .runtime_fixture import fixture
from .runtime_matrix import sqlite_store
from .runtime_schedule_clock import journals, now
from .runtime_session_cases import run_matrix, stack_parser, until
from .runtime_startup import check_ports

POINTS = ("reserved", "running", "completed")


def interrupt(launcher, root, home, owner, point):
    (home / "exit-at").write_text(point)
    marker = home / "exited"
    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        check_ports(url, launcher, web_owner=owner)
        until(marker.exists, seconds=8)

    if marker.read_text() != point:
        raise ValueError("wrong dispatch boundary")


def check(launcher, root, home, storage, owner, point, previous):
    store = fixture(home).parent
    if storage == "sqlite":
        sqlite_store(root, home, store)

    queue = schedule(store, now() - 1000)

    def job():
        (saved,) = json.loads(queue.read_text())
        return saved

    interrupt(launcher, root, home, owner, point)
    before = journals(store)
    if job()["status"] != "running" or len(before) != int(point != "reserved"):
        raise ValueError("missing reservation or unexpected admission")

    expected = "failed" if point == "running" else "completed"
    if previous:
        launcher, root = previous
        (home / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")
        owner = "node"

    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        until(lambda: job()["status"] == expected)

    (run,) = journals(store)
    if run["requestId"] != "scheduled-0" or job()["lastRunId"] != run["id"]:
        raise ValueError("scheduled request and journal disagree")
    if before and before[0]["id"] != run["id"]:
        raise ValueError("restart admitted a replacement run")

    status = "interrupted" if point == "running" else "completed"
    if run["status"] != status:
        raise ValueError("wrong outcome after scheduled recovery")


def replay(launcher, root, home, storage, owner, previous):
    for point in POINTS:
        with TemporaryDirectory(dir=home) as temp:
            case = Path(temp)
            (case / "config").write_bytes((home / "config").read_bytes())
            check(launcher, root, case, storage, owner, point, previous)
            print(storage, owner, point, "recovered")


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--previous", type=Path, nargs=2, metavar=("LAUNCHER", "ROOT"))
    args = parser.parse_args()
    previous = (
        tuple(path.resolve() for path in args.previous) if args.previous else None
    )
    run_matrix(args, partial(replay, previous=previous))
