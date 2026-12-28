"""Check saved-chat search ordering, snippets and limits in synthetic homes."""

import argparse
import json
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlencode

from .runtime_api import read, request, running
from .runtime_browse import OTHER
from .runtime_fixture import ROOT
from .runtime_matrix import sqlite_store
from .runtime_projects import selected
from .runtime_search_records import expected, pinned_cases, records

ROUTE = "/api/chat-search"


def verify(url):
    for query, hits in expected().items():
        path = ROUTE + "?" + urlencode({"q": query})
        if read(url, path) != hits:
            raise ValueError(f"wrong search response for {query!r}")

    boundary = read(url, ROUTE + "?q=boundary")
    if len(boundary) != 101 or [hit["role"] for hit in boundary[-2:]] != [
        "title",
        "user",
    ]:
        raise ValueError("title at the limit changed message admission")

    if read(url, ROUTE + "?q=history", headers=selected(OTHER)):
        raise ValueError("search crossed projects")

    for (scope, query), hits in pinned_cases().items():
        path = ROUTE + "?" + urlencode({"scope": scope, "q": query})
        if read(url, path) != hits:
            raise ValueError(f"wrong {scope} response for {query!r}")

    with request(url, ROUTE + "?scope=unknown", status=400):
        pass

    return boundary


def verify_messages(reader, store):
    messages = json.loads((store / "seed.json").read_text())["messages"]
    for query, hits in expected().items():
        selected = [
            {key: hit[key] for key in ("messageId", "role", "snippet")}
            for hit in hits
            if hit["id"] == "seed" and hit["role"] != "title"
        ]
        output = subprocess.check_output(
            [reader, query], input=json.dumps(messages).encode(), timeout=30
        )
        if json.loads(output) != selected:
            raise ValueError(f"message comparison failed for {query!r}")


def verify_store(reader, storage, store, boundary):
    cases = {("all", query): hits for query, hits in expected().items()}
    cases["all", "boundary"] = boundary
    cases.update(
        {key: hits for key, hits in pinned_cases().items() if key[0] == "pinned-chats"}
    )

    for (scope, query), hits in cases.items():
        output = subprocess.check_output(
            [reader, query, storage, store, scope], stdin=subprocess.DEVNULL, timeout=30
        )
        if json.loads(output) != hits:
            raise ValueError(f"{storage} {scope} comparison failed for {query!r}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--messages", type=Path, help="compare selected message hits")
    parser.add_argument("--reader", type=Path, help="compare both search stores")
    args = parser.parse_args()

    for storage in ("json", "sqlite"):
        with TemporaryDirectory() as directory:
            home = Path(directory)
            store = records(home)
            if storage == "json" and args.messages:
                verify_messages(args.messages.resolve(), store)

            if storage == "sqlite":
                sqlite_store(args.root.resolve(), home, store)

            with running(args.launcher.resolve(), args.root.resolve(), home) as url:
                boundary = verify(url)

            if args.reader:
                verify_store(args.reader.resolve(), storage, store, boundary)
        print(storage, "chat search checks passed")


if __name__ == "__main__":
    main()
