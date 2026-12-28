"""Check saved-chat search ordering, snippets and limits in synthetic homes."""

import argparse
import json
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlencode

from .runtime_api import read, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import ROOT, message
from .runtime_matrix import sqlite_store
from .runtime_projects import selected

ROUTE = "/api/chat-search"
QUERY = "  RÉSUMÉ  "


def text(value):
    return {"type": "text", "text": value}


def records(home):
    path, _ = prepare(home, 2, 0)
    chat = json.loads(path.read_text())
    chat.update(title="Résumé notes", pinned=True, pinnedMessageIds=["first"])
    chat["messages"] = [
        {
            "role": "user",
            "id": "first",
            "parts": [
                text("a" * 70 + "🐾🐾Résumé" + "b" * 120),
                {"type": "reasoning", "text": "hidden"},
            ],
        },
        {"role": "system", "id": "system", "parts": [text("hidden")]},
        {
            "role": "assistant",
            "parts": [
                text("Two\t lines"),
                {"type": "data-example", "data": "hidden"},
                text("résumé\nΣΟΣ"),
            ],
        },
    ]
    path.write_text(json.dumps(chat))

    older = path.parent / "chat-1.json"
    chat = json.loads(older.read_text())
    chat["messages"] = [message(index) for index in range(105)]
    chat["messages"][0]["parts"] = [text("Résumé old")]
    chat["pinnedMessageIds"] = [message(0)["id"]]
    older.write_text(json.dumps(chat))
    return path.parent


def expected():
    seed = dict(
        id="seed",
        title="Résumé notes",
        updatedAt=2,
        turns=1,
        pinned=True,
        archived=False,
    )
    older = dict(
        id="chat-1",
        title="Sample 1",
        updatedAt=1,
        turns=53,
        pinned=False,
        archived=False,
    )

    title = dict(seed, role="title", snippet=seed["title"])
    first = dict(
        seed,
        role="user",
        messageId="first",
        snippet="…" + "a" * 51 + "🐾🐾Résumé" + "b" * 95 + "…",
    )
    reply = dict(
        seed, role="assistant", messageId="assistant-2", snippet="Two lines résumé ΣΟΣ"
    )
    last = dict(older, role="user", messageId=message(0)["id"], snippet="Résumé old")

    capped = [
        dict(
            older,
            role=message(i)["role"],
            messageId=message(i)["id"],
            snippet=f"Synthetic history {i}",
        )
        for i in range(1, 101)
    ]
    return {
        QUERY: [title, first, reply, last],
        "lines résumé": [reply],
        "σος": [reply],
        "🐾": [dict(first, snippet="…" + "a" * 55 + "🐾🐾Résumé" + "b" * 87 + "…")],
        "hidden": [],
        " ": [],
        "history": capped,
    }


def verify(url):
    for query, hits in expected().items():
        path = ROUTE + "?" + urlencode({"q": query})
        if read(url, path) != hits:
            raise ValueError(f"wrong search response for {query!r}")

    if read(url, ROUTE + "?q=history", headers=selected(OTHER)):
        raise ValueError("search crossed projects")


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--messages", type=Path, help="compare selected message hits")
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
                verify(url)
        print(storage, "chat search checks passed")


if __name__ == "__main__":
    main()
