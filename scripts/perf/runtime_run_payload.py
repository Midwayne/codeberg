"""Check tool payload integrity and cursor recovery from a torn journal line."""

import json
from hashlib import sha256

from .runtime_api import events, read, request, running
from .runtime_matrix import sqlite_store
from .runtime_protocol import worker_replies
from .runtime_row_recovery import interrupted
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports

RUN = "/api/chat/seed/run"
STREAM = "/api/chat/seed/stream?after="
OUTPUT = {"body": "résumé 🔎 " * 8192}
PAYLOAD = json.dumps(OUTPUT, ensure_ascii=False)
DIGEST = sha256(PAYLOAD.encode()).hexdigest()
TOOL = {"kind": "tool", "name": "grep", "id": "lookup"}
CHUNKS = [
    {"type": "start", "messageId": "answer"},
    {"type": "text-start", "id": "text"},
    {"type": "text-delta", "id": "text", "delta": "résumé 🔎"},
]


def verify(url):
    info = read(url, RUN)
    started, completed = info["tools"]
    if started["state"] != "started" or completed != dict(
        TOOL, state="completed", output=OUTPUT
    ):
        raise ValueError("external tool result changed")

    with request(url, STREAM + "0") as response:
        recorded = list(events(response))
    if recorded[: len(CHUNKS)] != CHUNKS or info["eventCount"] != len(recorded):
        raise ValueError("recovery changed complete events")
    if [event["type"] for event in recorded[len(CHUNKS) :]] != ["text-end", "error"]:
        raise ValueError("incomplete text exchange did not settle once")

    for offset in (1, len(CHUNKS), len(recorded)):
        with request(url, STREAM + str(offset)) as response:
            if list(events(response)) != recorded[offset:]:
                raise ValueError("cursor counted a tool entry or torn line")
    for invalid in ("-1", "1.5", str(len(recorded) + 1)):
        with request(url, STREAM + invalid, status=400):
            pass
    return recorded


def seed_journal(root, directory):
    binary = root / "target/release/codeberg-d"
    operation = {"op": "payload", "payload": PAYLOAD}
    replies = worker_replies(binary, directory, [operation, operation])
    if replies != [{"value": DIGEST}] * 2:
        raise ValueError("worker payload digest changed")

    folder = directory / ".outputs"
    payload = folder / DIGEST
    if list(folder.iterdir()) != [payload] or payload.read_bytes() != PAYLOAD.encode():
        raise ValueError("duplicate or changed external payload")

    entries = [dict(kind="chunk", chunk=chunk) for chunk in CHUNKS]
    entries[1:1] = [
        dict(TOOL, state="started", input={}),
        dict(TOOL, state="completed", outputRef=DIGEST),
    ]
    complete = "".join(
        json.dumps(entry, ensure_ascii=False) + "\n" for entry in entries
    ).encode()
    torn = '{"kind":"chunk","chunk":{"delta":"🔎'.encode()[:-1]
    (directory / "events.jsonl").write_bytes(complete + torn)

    payload.write_text("{}")
    if worker_replies(binary, directory, [operation]) != [
        {"error": "damaged journal payload"}
    ]:
        raise ValueError("worker accepted changed payload")
    return complete


def replay(launcher, root, home, storage, owner):
    store = interrupted(home)
    if storage == "sqlite":
        sqlite_store(root, home, store)
    directory = store / ".runs" / "seed" / "run"
    complete = seed_journal(root, directory)

    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        with request(url, RUN, status=503) as response:
            if b"Damaged journal payload" not in response.read():
                raise ValueError("unrelated initialization failure")

    journal = directory / "events.jsonl"
    if journal.read_bytes() != complete:
        raise ValueError("tail removal damaged a complete line")

    checkpoint = directory / "run.json"
    pending = checkpoint.read_bytes()
    (directory / ".outputs" / DIGEST).write_bytes(PAYLOAD.encode())
    with running(launcher, root, home) as url:
        expected = verify(url)

    settled = journal.read_bytes()

    # A second crash can leave the recovery error durable before run.json.
    checkpoint.write_bytes(pending)
    with running(launcher, root, home) as url:
        if verify(url) != expected or journal.read_bytes() != settled:
            raise ValueError("a repeated recovery changed the event stream")

    if json.loads(checkpoint.read_bytes())["status"] != "interrupted":
        raise ValueError("the pending checkpoint did not settle")

    (home / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")
    with running(launcher, root, home) as url:
        if verify(url) != expected or journal.read_bytes() != settled:
            raise ValueError("restart changed recovered journal")


if __name__ == "__main__":
    run_cases(__doc__, replay)
