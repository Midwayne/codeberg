"""Exercise paged attachment restoration with disposable project and chat copies."""

import argparse
import hashlib
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import ROOT
from .runtime_matrix import PAYLOAD, sqlite_store
from .runtime_pages import ITEM, read_page
from .runtime_projects import selected

MISSING = "[This content could not be found on disk.]"


def save_blob(store, chat, text):
    digest = hashlib.sha256(text.encode()).hexdigest()
    folder = store / ".blobs" / chat
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f"{digest}.txt").write_text(text)
    return {"$codebergBlob": digest}


def record(home, missing):
    path, other = prepare(home, 1, 3)
    store = path.parent
    chat = json.loads(path.read_text())
    local = save_blob(store, "seed", PAYLOAD)
    parts = chat["messages"][1]["parts"]
    parts.append({"type": "file", "mediaType": "text/plain", "url": local})
    parts.append({"type": "data-example", "data": [local, local | {"literal": True}]})

    if missing:
        # A valid digest exists elsewhere, never in the selected chat.
        foreign = save_blob(other.parent, "seed", "foreign")
        save_blob(store, "sibling", "foreign")
        chat["messages"][2]["parts"][0]["text"] = foreign
    path.write_text(json.dumps(chat))

    parts[-2]["url"] = PAYLOAD
    parts[-1]["data"][0] = PAYLOAD
    if missing:
        chat["messages"][2]["parts"][0]["text"] = MISSING
    return store, chat


def replay(args, storage, home):
    store, chat = record(home, storage == "json")
    if storage == "sqlite":
        sqlite_store(args.root.resolve(), home, store)

    pages = [chat | {"messages": [message]} for message in chat["messages"]]
    with running(args.launcher.resolve(), args.root.resolve(), home) as url:
        if read(url, ITEM + "?offset=0", headers=selected(OTHER))["messages"]:
            raise ValueError("wrong project loaded")

        for index, expected in enumerate(pages):
            page = read(url, f"{ITEM}?offset={index}&limit=1")
            if page != expected:
                raise ValueError(f"unexpected attachment page {index}")

    if args.reader:
        for index, expected in enumerate(pages):
            page = read_page(args.reader.resolve(), storage, store, index, 1)
            if page != expected:
                raise ValueError(
                    f"{storage} reader disagrees on attachment page {index}"
                )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--reader", type=Path)
    args = parser.parse_args()

    for storage in ("json", "sqlite"):
        with TemporaryDirectory() as home:
            replay(args, storage, Path(home))
        print(storage, "attachment checks passed")


if __name__ == "__main__":
    main()
