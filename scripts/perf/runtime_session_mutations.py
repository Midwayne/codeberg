"""Replay competing browser writes on two isolated synthetic project stores."""

import argparse
import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Barrier

from .runtime_api import read, request, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import ROOT, message
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM
from .runtime_projects import selected
from .runtime_startup import check_ports

BRANCH = "/api/sessions/branch"
PIN = message(0)["id"]
MESSAGES = [message(index) for index in range(3)]


def competing_edits(url):
    operations = [
        (ITEM, "PUT", {"title": "Derived", "messages": MESSAGES}),
        (ITEM, "PATCH", {"title": "Manual"}),
        (ITEM, "PATCH", {"pinned": True}),
        (ITEM, "PATCH", {"archived": True, "read": True}),
        (ITEM + "/pins", "PATCH", {"messageId": PIN, "pinned": True}),
    ]
    start = Barrier(len(operations), timeout=10)

    def edit(operation):
        path, method, body = operation
        start.wait()
        return read(url, path, method=method, body=body)

    with ThreadPoolExecutor(max_workers=len(operations)) as pool:
        responses = list(pool.map(edit, operations))

    if responses != [{"ok": True}] * 4 + [{"messageIds": [PIN]}]:
        raise ValueError("unexpected acknowledgement")


def verify_record(record):
    expected = {
        "title": "Manual",
        "titleEdited": True,
        "createdAt": 1,
        "messages": MESSAGES,
        "pinned": True,
        "archived": True,
        "pinnedMessageIds": [PIN],
    }
    if any(record.get(key) != value for key, value in expected.items()):
        raise ValueError("lost acknowledged edit")
    if record.get("readAt", 0) < record["respondedAt"]:
        raise ValueError("lost read marker")


def exercise(url):
    other = read(url, ITEM, headers=selected(OTHER))
    competing_edits(url)
    record = read(url, ITEM)
    verify_record(record)

    with request(
        url, ITEM, method="PATCH", body={"title": "Invalid", "extra": True}, status=400
    ):
        pass
    with request(
        url,
        BRANCH,
        method="PUT",
        body={"parentId": "absent", "messages": []},
        status=404,
    ):
        pass
    with request(url, BRANCH, status=404):
        pass

    read(url, BRANCH, method="PUT", body={"parentId": "seed", "messages": MESSAGES})
    if read(url, BRANCH)["parentId"] != "seed":
        raise ValueError("branch lost its parent")

    with request(url, BRANCH, method="DELETE", status=204):
        pass
    with request(url, BRANCH, status=404):
        pass

    if read(url, ITEM) != record or read(url, ITEM, headers=selected(OTHER)) != other:
        raise ValueError("rejected update or branch operation changed a saved chat")
    return record, other, read(url, "/api/sessions")


def prepare_store(root, home, storage):
    path, _ = prepare(home, 1, 1)
    chat = json.loads(path.read_text())
    chat.update(titleEdited=False, respondedAt=2)
    path.write_text(json.dumps(chat))

    if storage == "sqlite":
        sqlite_store(root, home, path.parent)

    return path.parent


def replay(stack, rollback, home, storage, first):
    launcher, root = stack
    prepare_store(root, home, storage)

    config = home / "config"
    config.write_text(f"CODEBERG_WEB_RUNTIME={first}\n")
    with running(launcher, root, home) as url:
        check_ports(
            url, launcher, web_owner="codeberg-d" if first == "rust" else "node"
        )
        expected = exercise(url)

    config.write_text("CODEBERG_WEB_RUNTIME=node\n")
    previous, checkout = rollback
    with running(previous, checkout, home) as url:
        check_ports(url, previous)
        actual = (
            read(url, ITEM),
            read(url, ITEM, headers=selected(OTHER)),
            read(url, "/api/sessions"),
        )
        if actual != expected:
            raise ValueError("restart changed saved chats")
        with request(url, BRANCH, status=404):
            pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--rollback", type=Path, nargs=2, metavar=("LAUNCHER", "ROOT"))
    args = parser.parse_args()
    stack = args.launcher.resolve(), args.root.resolve()
    rollback = (
        tuple(path.resolve() for path in args.rollback) if args.rollback else stack
    )

    for storage in ("json", "sqlite"):
        for listener in ("node", "rust"):
            with TemporaryDirectory() as home:
                replay(stack, rollback, Path(home), storage, listener)
            print(storage, listener, "concurrent edits survived restart")


if __name__ == "__main__":
    main()
