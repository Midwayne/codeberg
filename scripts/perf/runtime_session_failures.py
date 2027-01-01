"""Exercise failed writes on disposable homes, reopening after every outcome."""

import sqlite3
from contextlib import closing
from pathlib import Path
from typing import NamedTuple

from .runtime_api import read, request, running, submission
from .runtime_faults import inject
from .runtime_fixture import fixture
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM
from .runtime_protocol import worker_replies
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports


class DatabaseState(NamedTuple):
    revision: str
    header: tuple
    messages: list
    index: list


def snapshot(store):
    path = store / "sessions.sqlite"
    if not path.exists():
        return (store / "seed.json").read_bytes()

    with closing(sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)) as db:
        revision, *header = db.execute(
            "SELECT revision, meta, updated, title FROM chats WHERE id='seed'"
        ).fetchone()
        messages = db.execute("SELECT * FROM messages ORDER BY pos").fetchall()
        index = db.execute("SELECT rowid, folded FROM terms ORDER BY rowid").fetchall()
        return DatabaseState(revision, tuple(header), messages, index)


def abort_replacement(store):
    with closing(sqlite3.connect(store / "sessions.sqlite")) as db:
        db.execute("""
            CREATE TRIGGER interrupt_replacement BEFORE INSERT ON messages
            WHEN NEW.chat='seed' AND instr(NEW.payload, 'blocked') > 0
            BEGIN
                SELECT RAISE(ABORT, 'fixture interrupted replacement');
            END
        """)


def reject_stale_writes(root, store, revision):
    base = {"id": "seed", "revision": revision}
    stale = [
        dict(base, op="delete"),
        dict(base, op="save", meta={"updatedAt": 1}, title="lost", count=0, changes=[]),
    ]
    expected = {"error": "chat changed during save, reload before retrying"}
    if worker_replies(root / "target/release/codeberg-d", store, stale) != [
        expected,
        expected,
    ]:
        raise ValueError("stale delete or save did not report a revision conflict")


def replace(url, text, status):
    messages = submission("seed", text)["messages"]
    with request(
        url, ITEM, method="PUT", body={"messages": messages}, status=status
    ) as response:
        if status == 500:
            return response.read()

    saved = read(url, ITEM)
    if saved["messages"] != messages:
        raise ValueError("acknowledged replacement was not readable")
    return saved


def replay(launcher, root, home, storage, owner):
    store = fixture(home, 1, 3).parent
    if storage == "sqlite":
        sqlite_store(root, home, store)
        abort_replacement(store)

    before = snapshot(store)
    preload = Path(__file__).with_name("runtime_faults.mjs")
    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        original = read(url, ITEM)
        if storage == "json":
            with inject(home, "disk-full"):
                error = replace(url, "blocked", 500)
            cause = b"No space left"
        else:
            error = replace(url, "blocked", 500)
            cause = b"fixture interrupted replacement"

        if cause not in error or read(url, ITEM) != original:
            raise ValueError(f"unexpected failure or visible partial edit: {error!r}")

    if snapshot(store) != before:
        raise ValueError("failed replacement changed persisted state")

    with running(launcher, root, home) as url:
        if read(url, ITEM) != original:
            raise ValueError("restart exposed a failed edit")
        saved = replace(url, "accepted", 200)

    after = snapshot(store)
    if storage == "sqlite":
        if after.revision == before.revision:
            raise ValueError("accepted edit did not advance the revision")

        reject_stale_writes(root, store, before.revision)
        if snapshot(store) != after:
            raise ValueError("stale writes changed persisted state")

    (home / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")
    with running(launcher, root, home) as url:
        if read(url, ITEM) != saved:
            raise ValueError("restart lost an acknowledged edit")


if __name__ == "__main__":
    run_cases(__doc__, replay)
