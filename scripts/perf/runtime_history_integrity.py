"""Exercise startup recovery with a damaged shared message in a temporary home."""

import json
from hashlib import sha256

from .runtime_api import read, request, running
from .runtime_browse import OTHER
from .runtime_fixture import message
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM
from .runtime_projects import selected
from .runtime_row_recovery import interrupted
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports


def damaged_history(store):
    chat = store / ".runs" / "seed"
    path = chat / "run" / "run.json"
    record = json.loads(path.read_text())
    record.pop("messages")

    original = json.dumps(message(1)).encode()
    digest = sha256(original).hexdigest()
    record.update(status="completed", messageRefs=[digest])
    path.write_text(json.dumps(record))

    shared = chat / ".messages"
    shared.mkdir()
    damaged = shared / f"{digest}.json"
    damaged.write_text(json.dumps(message(42)))
    return damaged.relative_to(store), original


def replay(launcher, root, home, storage, owner):
    store = interrupted(home)
    relative, original = damaged_history(store)
    if storage == "sqlite":
        sqlite_store(root, home, store)

    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        with request(url, ITEM, status=503) as response:
            if b"Damaged journal message" not in response.read():
                raise ValueError("unrelated startup failure")
        if read(url, ITEM, headers=selected(OTHER))["title"] != "Independent":
            raise ValueError("damaged history affected another project")

    (store / relative).write_bytes(original)
    with running(launcher, root, home) as url:
        if read(url, ITEM)["messages"] != [message(1)]:
            raise ValueError("restored history was not recovered")


if __name__ == "__main__":
    run_cases(__doc__, replay)
