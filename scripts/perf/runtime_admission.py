"""Race duplicate admissions and retry a disconnected demo search after restart."""

from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path
from threading import Barrier
from time import sleep

from .runtime_api import events, read, request, running, submission
from .runtime_contract import run_id
from .runtime_fixture import fixture
from .runtime_matrix import sqlite_store
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports

BODY = submission("race", "chunk")
RUN = "/api/chat/race/run?requestId=first"


def submit(url, body=BODY, status=200):
    return request(url, "/api/chat", method="POST", body=body, status=status)


def conflicting(url):
    with submit(url, submission("race", "changed"), 409):
        pass


def race(url, home):
    gate = home / "hold-demo-tool"
    gate.touch()
    barrier = Barrier(2, timeout=5)

    def start():
        barrier.wait()
        return submit(url)

    with ExitStack() as stack:
        with ThreadPoolExecutor(max_workers=2) as pool:
            clients = [pool.submit(start) for _ in range(2)]
            first, second = [stack.enter_context(client.result()) for client in clients]

        identifier = run_id(first)
        if run_id(second) != identifier:
            raise ValueError("duplicate requests received different runs")

        try:
            for _ in range(200):
                if (home / "demo-tools").exists():
                    break
                sleep(0.01)
            else:
                raise ValueError("demo grep not observed")

            first.close()
            conflicting(url)
            with submit(url, BODY | {"requestId": "other"}, 409):
                pass
        finally:
            gate.unlink()

        recorded = list(events(second))
        if not recorded or recorded[-1]["type"] != "finish":
            raise ValueError("subscriber did not receive completion")
        return identifier, recorded


def verify(url, identifier, recorded):
    info = read(url, RUN)
    if (
        info["id"] != identifier
        or info["status"] != "completed"
        or info["eventCount"] != len(recorded)
    ):
        raise ValueError("run identity or completion changed")

    started, completed = info["tools"]
    states = started["state"], completed["state"]
    if states != ("started", "completed") or started["id"] != completed["id"]:
        raise ValueError("unexpected tool history")

    with submit(url) as response:
        if (
            response.headers["x-codeberg-run"] != identifier
            or list(events(response)) != recorded
        ):
            raise ValueError("retry diverged")
    conflicting(url)

    cursor = next(
        i + 1 for i, e in enumerate(recorded) if e["type"] == "tool-input-available"
    )
    with request(
        url, f"/api/chat/race/stream?after={cursor}&requestId=first"
    ) as response:
        if list(events(response)) != recorded[cursor:]:
            raise ValueError("tool cursor skipped or repeated an event")
    return info


def replay(launcher, root, home, storage, owner):
    store = fixture(home).parent
    if storage == "sqlite":
        sqlite_store(root, home, store)

    preload = Path(__file__).with_suffix(".mjs")
    with running(launcher, root, home, preload=preload, delay_ms=3) as url:
        check_ports(url, launcher, web_owner=owner)
        identifier, recorded = race(url, home)
        info = verify(url, identifier, recorded)

    (home / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")
    with running(launcher, root, home, preload=preload) as url:
        if verify(url, identifier, recorded) != info:
            raise ValueError("restart changed tool outcomes")

    if (home / "demo-tools").read_text().splitlines() != ["grep"]:
        raise ValueError("tool repeated")
    journals = store / ".runs" / "race"
    if list(journals.glob("*/run.json")) != [journals / identifier / "run.json"]:
        raise ValueError("duplicate admission journal")


if __name__ == "__main__":
    run_cases(__doc__, replay)
