"""Synthetic transcripts and expected ordered saved-chat hits."""

import json

from .runtime_browse import prepare
from .runtime_fixture import message

QUERY = "  RÉSUMÉ  "


def text(value):
    return {"type": "text", "text": value}


def records(home):
    path, _ = prepare(home, 2, 0)
    chat = json.loads(path.read_text())
    chat.update(
        title="Résumé notes",
        pinned=True,
        pinnedMessageIds=["assistant-2", "missing", "first"],
    )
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
    add_limit_case(path.parent)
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


def add_limit_case(store):
    for name, count, updated in [("batch", 99, 4), ("last", 1, 3)]:
        messages = [
            {"role": "user", "id": str(index), "parts": [text("boundary")]}
            for index in range(count)
        ]
        chat = {
            "id": name,
            "title": "boundary" if name == "last" else "Batch",
            "createdAt": 1,
            "updatedAt": updated,
            "messages": messages,
        }
        (store / f"{name}.json").write_text(json.dumps(chat))


def pinned_cases():
    title, first, reply, last = expected()[QUERY]
    preview = "a" * 70 + "🐾🐾Résumé" + "b" * 70 + "…"

    return {
        ("pinned-chats", ""): [title],
        ("pinned-chats", QUERY): [title, first, reply],
        ("pinned-chats", "history"): [],
        ("pinned-messages", "  "): [dict(first, snippet=preview), last],
        ("pinned-messages", QUERY): [first, reply, last],
        ("pinned-messages", "lines"): [reply],
        ("pinned-messages", "history"): [],
    }
