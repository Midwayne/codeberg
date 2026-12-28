"""Compare direct reads, first recovered reads and rollback in disposable homes."""

import argparse
import json
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlencode

from .runtime_api import read, request, running
from .runtime_browse import OTHER
from .runtime_fixture import ROOT, message
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM, read_page
from .runtime_projects import selected
from .runtime_row_recovery import interrupted
from .runtime_startup import check_ports

QUERY = "Synthetic history 2"
PATHS = {
    "page": ITEM + "?offset=2&limit=1",
    "search": "/api/chat-search?" + urlencode({"q": QUERY}),
}


def direct(readers, storage, store, operation):
    if operation == "page":
        return read_page(readers / "page_compare", storage, store, 2, 1)

    command = [readers / "search_compare", QUERY, storage, store]
    return json.loads(
        subprocess.check_output(command, stdin=subprocess.DEVNULL, timeout=30)
    )


def items(operation, value):
    return value["messages"] if operation == "page" else value


def verify(url, operation):
    path = PATHS[operation]
    value = read(url, path)
    if operation == "page":
        if value["messages"] != [message(2)]:
            raise ValueError("first page did not include recovered turn")
    elif len(value) != 1 or value[0]["messageId"] != message(2)["id"]:
        raise ValueError("first search missed recovered turn")

    other = read(url, path, headers=selected(OTHER))
    if items(operation, other):
        raise ValueError("read crossed project boundary")

    with request(url, path, headers=selected("p-0000000000000003"), status=404):
        pass

    return value


def replay(args, storage, operation, home):
    store = interrupted(home)
    if storage == "sqlite":
        sqlite_store(args.root, home, store)

    before = direct(args.readers, storage, store, operation)
    if items(operation, before):
        raise ValueError("expected an unrecovered snapshot")

    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    with running(args.launcher, args.candidate, home) as url:
        check_ports(url, args.launcher, web_owner="codeberg-d")
        recovered = verify(url, operation)

    if direct(args.readers, storage, store, operation) != recovered:
        raise ValueError("post-recovery reader disagrees")

    (home / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")
    with running(args.launcher, args.root, home) as url:
        check_ports(url, args.launcher)
        if verify(url, operation) != recovered:
            raise ValueError("rollback changed recovered data")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--candidate", type=Path)
    args = parser.parse_args()

    args.launcher = args.launcher.resolve()
    args.root = args.root.resolve()
    args.candidate = (args.candidate or args.root).resolve()
    args.readers = args.candidate / "target/release/examples"

    for storage in ("json", "sqlite"):
        for operation in PATHS:
            with TemporaryDirectory() as directory:
                replay(args, storage, operation, Path(directory))
            print(storage, operation, "requires recovery and survives rollback")


if __name__ == "__main__":
    main()
