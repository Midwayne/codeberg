"""Probe a sidebar read before and after launch-time journal recovery."""

import argparse
import json
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, request, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import ROOT, message
from .runtime_matrix import sqlite_store
from .runtime_projects import selected


def interrupted(home):
    chat, _ = prepare(home, 1, 1)
    snapshot = json.loads(chat.read_text())
    snapshot["serverRunId"] = "run"
    chat.write_text(json.dumps(snapshot))

    # The legacy inline journal is ahead of the one-turn snapshot.
    directory = chat.parent / ".runs" / "seed" / "run"
    directory.mkdir(parents=True)
    journal = {
        "id": "run",
        "chatId": "seed",
        "requestId": "first",
        "status": "running",
        "createdAt": 1,
        "messages": [message(i) for i in range(3)],
    }
    (directory / "run.json").write_text(json.dumps(journal))
    return chat.parent


def first_list(url):
    rows = read(url, "/api/sessions")
    if len(rows) != 1 or rows[0]["id"] != "seed" or rows[0]["turns"] != 2:
        raise ValueError("first sidebar missed recovered history")

    other = read(url, "/api/sessions", headers=selected(OTHER))
    if len(other) != 1 or other[0]["title"] != "Independent" or other[0]["turns"]:
        raise ValueError("same chat id crossed projects")

    with request(
        url, "/api/sessions", headers=selected("p-0000000000000003"), status=404
    ):
        pass

    return rows


def replay(launcher, root, reader, storage, home):
    store = interrupted(home)
    if storage == "sqlite":
        sqlite_store(root, home, store)

    def direct():
        return json.loads(subprocess.check_output([reader, storage, store], timeout=30))

    before = direct()
    with running(launcher, root, home) as url:
        rows = first_list(url)

    if len(before) != 1 or before[0]["turns"] != 1 or direct() != rows:
        raise ValueError("expected only the pre-recovery list to be stale")

    journal = store / ".runs" / "seed" / "run" / "run.json"
    if json.loads(journal.read_text())["status"] != "interrupted":
        raise ValueError("journal still has a live owner")

    with running(launcher, root, home) as url:
        if first_list(url) != rows:
            raise ValueError("second launch changed recovered rows")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--reader", type=Path, required=True)
    args = parser.parse_args()

    for storage in ("json", "sqlite"):
        with TemporaryDirectory() as home:
            replay(
                args.launcher.resolve(),
                args.root.resolve(),
                args.reader.resolve(),
                storage,
                Path(home),
            )
        print(storage, "requires recovery before first list")


if __name__ == "__main__":
    main()
