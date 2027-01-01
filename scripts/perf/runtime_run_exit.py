"""Exit a synthetic agent during tool persistence or after its run checkpoint."""

import json
from functools import partial
from http.client import IncompleteRead
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_admission import BODY, RUN, submit
from .runtime_api import events, read, request, running
from .runtime_contract import run_id
from .runtime_fixture import fixture
from .runtime_matrix import sqlite_store
from .runtime_session_cases import run_matrix, stack_parser
from .runtime_startup import check_ports

POINTS = ("before-result", "before-sync", "after-sync", "checkpoint")


def interrupt(launcher, root, home, owner, point):
    (home / "exit-at").write_text(point)
    preload = Path(__file__).with_suffix(".mjs")
    with running(launcher, root, home, preload=preload, delay_ms=4) as url:
        check_ports(url, launcher, web_owner=owner)
        with submit(url) as response:
            identifier = run_id(response)
            prefix = []
            try:
                prefix.extend(events(response))
            except (IncompleteRead, ConnectionResetError):
                pass
            except ValueError as error:
                if str(error) != "event stream ended without terminal marker":
                    raise

    marker = home / "exited"
    if not prefix or not marker.exists() or marker.read_text() != point:
        raise ValueError("missed the requested interruption")
    return identifier, prefix


def recover(launcher, root, home, identifier, prefix, point):
    preload = Path(__file__).with_name("runtime_admission.mjs")
    with running(launcher, root, home, preload=preload) as url:
        info = read(url, RUN)
        expected = "completed" if point == "checkpoint" else "interrupted"
        if info["id"] != identifier or info["status"] != expected:
            raise ValueError(f"unexpected run status: {info['status']}")

        saved = read(url, "/api/sessions/race")
        question, answer = saved["messages"]
        if question != BODY["messages"][0] or answer["id"] != info["messageId"]:
            raise ValueError("recovered transcript does not match run")

        with submit(url) as response:
            recorded = list(events(response))
        if recorded[: len(prefix)] != prefix or len(recorded) != info["eventCount"]:
            raise ValueError("lost acknowledged events after agent exit")

        with request(url, f"/api/chat/race/stream?after={len(prefix)}") as response:
            if prefix + list(events(response)) != recorded:
                raise ValueError("cursor replay changed after interruption")

        states = [entry["state"] for entry in info["tools"]]
        if point == "before-result":
            if states != ["started"] or any(
                e["type"] == "tool-output-available" for e in recorded
            ):
                raise ValueError("recovery invented a tool outcome")
        elif states != ["started", "completed"]:
            raise ValueError("unexpected tool observations")

    if (home / "demo-tools").read_text().splitlines() != ["grep"]:
        raise ValueError("tool ran more than once")


def replay(launcher, root, home, storage, owner, *, rollback=None):
    previous, checkout = rollback or (launcher, root)
    for point in POINTS:
        with TemporaryDirectory(dir=home) as tmp:
            case = Path(tmp)
            (case / "config").write_bytes((home / "config").read_bytes())
            store = fixture(case).parent
            if storage == "sqlite":
                sqlite_store(root, case, store)

            identifier, prefix = interrupt(launcher, root, case, owner, point)
            path = store / ".runs" / "race" / identifier / "events.jsonl"
            entries = [json.loads(line) for line in path.read_text().splitlines()]
            chunks = [entry["chunk"] for entry in entries if entry["kind"] == "chunk"]
            if chunks[: len(prefix)] != prefix:
                raise ValueError("observed stream includes an unpersisted event")

            (case / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")
            recover(previous, checkout, case, identifier, prefix, point)
            print(storage, owner, point, len(prefix), "acknowledged")


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--rollback", type=Path, nargs=2, metavar=("LAUNCHER", "ROOT"))
    args = parser.parse_args()
    rollback = (
        tuple(path.resolve() for path in args.rollback) if args.rollback else None
    )
    run_matrix(args, partial(replay, rollback=rollback))
