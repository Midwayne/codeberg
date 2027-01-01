"""Check the SQLite writer under lock contention with a recovered chat."""

import json
import sqlite3
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from time import monotonic

from .runtime_api import read, request, running
from .runtime_browse import OTHER
from .runtime_fixture import message
from .runtime_matrix import convert_store, sqlite_store
from .runtime_pages import ITEM
from .runtime_projects import selected
from .runtime_row_recovery import interrupted
from .runtime_session_cases import run_cases
from .runtime_session_cleanup import CLEANUP, POLICY, blocked
from .runtime_startup import check_ports

PIN = {"pinned": True}


def failed_pin(url):
    start = monotonic()
    with request(url, ITEM, method="PATCH", body=PIN, status=500) as response:
        if b"database is locked" not in response.read():
            raise ValueError("missing lock error")

    elapsed = monotonic() - start
    if not 4 <= elapsed <= 8:
        raise ValueError("expected one five-second busy timeout")
    return elapsed


def revision(db):
    return db.execute("SELECT revision FROM chats WHERE id='seed'").fetchone()[0]


def contend(url, store):
    with closing(sqlite3.connect(store / "sessions.sqlite")) as db:
        db.execute("BEGIN IMMEDIATE")
        original = revision(db)
        with ThreadPoolExecutor(max_workers=1) as pool:
            pending = pool.submit(failed_pin, url)
            read(url, ITEM, method="PATCH", body=PIN, headers=selected(OTHER))
            blocked(url)
            elapsed = pending.result()

        db.rollback()
        if revision(db) != original:
            raise ValueError("failed attempt changed the revision")

        read(url, ITEM, method="PATCH", body=PIN)
        if revision(db) == original:
            raise ValueError("retry did not advance revision")
        return elapsed


def replay(launcher, root, home, _storage, owner):
    store = interrupted(home)
    sqlite_store(root, home, store)

    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        read(url, ITEM, method="PATCH", body={"title": "Recovered"})
        elapsed = contend(url, store)
        saved = read(url, ITEM)
        if not saved["pinned"] or saved["title"] != "Recovered":
            raise ValueError("acknowledged changes missing")
        if saved["messages"] != [message(i) for i in range(3)]:
            raise ValueError("lost recovered turns")

        result = read(url, CLEANUP, method="POST", body=POLICY)
        if result["deletedChatIds"] or result["failed"]:
            raise ValueError("unexpected cleanup result")

    exported = home / "export"
    convert_store(root, home, "json", store, exported)
    if json.loads((exported / "seed.json").read_text()) != saved:
        raise ValueError("offline export lost acknowledged state")

    (home / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")
    with running(launcher, root, home) as url:
        if (
            read(url, ITEM) != saved
            or not read(url, ITEM, headers=selected(OTHER))["pinned"]
        ):
            raise ValueError("restart changed a project")
    return f"lock timeout after {elapsed:.3f} seconds"


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("sqlite",))
