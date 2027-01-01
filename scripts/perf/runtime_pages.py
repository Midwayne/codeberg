"""Compare complete page responses with slices of an isolated saved chat."""

import argparse
import json
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import parse_qs

from .runtime_api import read, request, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import ROOT
from .runtime_matrix import sqlite_store
from .runtime_projects import selected

ITEM = "/api/sessions/seed"
PAGES = (
    ("offset=0", 0, 100),
    ("offset=1&limit=999", 1, 400),
    ("offset=400&limit=10", 400, 10),
    ("offset=403", 403, 100),
    ("offset=9007199254740991", 9007199254740991, 100),
)


def saved_chat(home):
    path, _ = prepare(home, 1, 403)
    chat = json.loads(path.read_text())
    chat.update(
        title="Résumé 🐾",
        pinnedMessageIds=[chat["messages"][400]["id"]],
        parentId="original",
    )
    chat["messages"][400]["parts"].append(
        {"type": "data-example", "data": {"payload": ["λ", 0, None, True]}}
    )
    path.write_text(json.dumps(chat))
    return path.parent, chat


def pages(chat):
    for query, start, size in PAGES:
        yield query, chat | {"messages": chat["messages"][start : start + size]}


def verify_http(url, chat):
    if read(url, ITEM + "?limit=1") != chat:
        raise ValueError("limit alone truncated the full conversation")

    for query, expected in pages(chat):
        if read(url, ITEM + "?" + query) != expected:
            raise ValueError(f"unexpected page for {query}")

    other = read(url, ITEM + "?offset=0", headers=selected(OTHER))
    if other["messages"] or other["title"] != "Independent":
        raise ValueError("page crossed project boundary")

    for query in (
        "offset=-1",
        "offset=1.5",
        "offset=9007199254740992",
        "offset=0&limit=0",
        "limit=x",
    ):
        with request(url, ITEM + "?" + query, status=400):
            pass

    with request(url, "/api/sessions/missing?offset=0", status=404):
        pass


def read_page(reader, storage, store, offset, limit):
    args = [reader, storage, store, "seed", str(offset), str(limit)]
    return json.loads(subprocess.check_output(args, timeout=30))


def verify_reader(reader, storage, store, chat):
    for query, expected in pages(chat):
        params = parse_qs(query)
        offset = params["offset"][0]
        limit = params.get("limit", ["100"])[0]
        record = read_page(reader, storage, store, offset, limit)

        if record != expected:
            raise ValueError(f"{storage} reader disagrees for {query}")


def replay(args, storage, home):
    store, chat = saved_chat(home)
    if storage == "sqlite":
        sqlite_store(args.root.resolve(), home, store)

    with running(args.launcher.resolve(), args.root.resolve(), home) as url:
        verify_http(url, chat)

    if args.reader:
        verify_reader(args.reader.resolve(), storage, store, chat)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument(
        "--reader", type=Path, help="compare stored pages for both stores"
    )
    args = parser.parse_args()

    for storage in ("json", "sqlite"):
        with TemporaryDirectory() as home:
            replay(args, storage, Path(home))
        print(storage, "page checks passed")


if __name__ == "__main__":
    main()
