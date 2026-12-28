"""Stop around terminal JSON publication and compare first and repeat recovery."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_admission import BODY, RUN
from .runtime_api import read, running
from .runtime_fixture import fixture
from .runtime_run_exit import interrupt
from .runtime_session_cases import run_cases

POINTS = ("snapshot-before", "snapshot-after", "snapshot-marked")
ITEM = "/api/sessions/race"


def state(path):
    return json.loads(path.read_bytes())


def first_recovery(launcher, root, home, store, identifier, point):
    path = store / "race.json"
    before = state(path)
    meta = store / ".meta" / "race.json"
    if point == "snapshot-before":
        if before["messages"] != BODY["messages"]:
            raise ValueError("expected a pending snapshot")
        meta.unlink(missing_ok=True)
    elif point == "snapshot-after":
        if "savedRunId" in state(meta):
            raise ValueError("marker published before the terminal record")
    elif state(meta).get("savedRunId") != identifier:
        raise ValueError("terminal marker missing")

    with running(launcher, root, home) as url:
        if point == "snapshot-before":
            read(url, ITEM, method="PATCH", body={"pinned": True})

        recovered = read(url, ITEM)
        info = read(url, RUN)

    question, answer = recovered["messages"]
    if question != BODY["messages"][0] or answer["id"] != info["messageId"]:
        raise ValueError("lost the terminal transcript")
    if info["status"] != "completed" or recovered["serverRunId"] != identifier:
        raise ValueError("run identity lost")
    if point != "snapshot-before" and recovered != before:
        raise ValueError("recovery rewrote a published snapshot")
    if point == "snapshot-before":
        if not recovered["pinned"]:
            raise ValueError("first concurrent edit was lost during recovery")
    elif state(meta).get("savedRunId") != identifier:
        raise ValueError("verified marker not restored")
    return recovered


def check(launcher, root, home, owner, point):
    store = fixture(home).parent
    identifier, _ = interrupt(launcher, root, home, owner, point)
    recovered = first_recovery(launcher, root, home, store, identifier, point)

    pinned = not recovered.get("pinned", False)
    with running(launcher, root, home) as url:
        read(url, ITEM, method="PATCH", body={"pinned": pinned})
        if read(url, ITEM) != dict(recovered, pinned=pinned):
            raise ValueError(
                "first conflicting edit changed the recovered transcript or timestamps"
            )

    with running(launcher, root, home) as url:
        if read(url, ITEM) != dict(recovered, pinned=pinned):
            raise ValueError("repeat recovery changed the chat")

    if state(store / ".meta" / "race.json").get("savedRunId") != identifier:
        raise ValueError("repeat recovery failed to restore the verified marker")


def replay(launcher, root, home, _storage, owner):
    for point in POINTS:
        with TemporaryDirectory(dir=home) as temp:
            case = Path(temp)
            (case / "config").write_bytes((home / "config").read_bytes())
            check(launcher, root, case, owner, point)


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
