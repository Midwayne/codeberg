"""Exercise project cleanup with a stream, disconnect and overlapping requests."""

import argparse
import json
import time
from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

from .runtime_api import events, read, request, running, submission
from .runtime_browse import OTHER, prepare
from .runtime_contract import run_id
from .runtime_fixture import PROJECT, ROOT
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM
from .runtime_projects import selected
from .runtime_startup import check_ports

CLEANUP = "/api/settings/cleanup"
POLICY = {"categories": ["chats"], "olderThanDays": 30}


def blocked(url):
    with request(url, CLEANUP, method="POST", body=POLICY, status=409):
        pass


def streaming(url):
    body = submission("active", "think")
    with request(url, "/api/chat", method="POST", body=body) as response:
        identifier = run_id(response)
        next(events(response))
        blocked(url)

    if read(url, "/api/chat/active/run")["status"] != "running":
        raise ValueError("disconnect failed to leave the run active")

    blocked(url)
    with request(url, "/api/sessions/active", method="DELETE", status=409):
        pass

    read(url, "/api/chat/active/stop", method="POST", body={"runId": identifier})
    if read(url, "/api/chat/active/run")["status"] != "stopped":
        raise ValueError("run did not stop")


def wait_for_gate(url):
    # A rejected empty patch cannot change the chat before the gate engages.
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=10)) as probe:
        for _ in range(100):
            probe.request(
                "PATCH",
                ITEM,
                b"{}",
                selected(PROJECT) | {"Content-Type": "application/json"},
            )
            with probe.getresponse() as response:
                response.read()
                if response.status == 409:
                    return
                if response.status != 400:
                    raise ValueError("unexpected empty patch status")
            time.sleep(0.02)

    raise TimeoutError("cleanup did not reserve the write gate")


def overlap(url):
    # Send the last byte only after observing the other client's refusal.
    data = json.dumps(POLICY).encode()
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=10)) as client:
        client.putrequest("POST", CLEANUP)
        client.putheader("Content-Type", "application/json")
        client.putheader("X-Codeberg-Project", PROJECT)
        client.putheader("Content-Length", str(len(data)))
        client.endheaders(data[:-1])

        wait_for_gate(url)
        blocked(url)
        with request(url, ITEM, method="PATCH", body={"pinned": True}, status=409):
            pass
        read(url, ITEM, method="PATCH", body={"pinned": True}, headers=selected(OTHER))

        client.send(data[-1:])
        with client.getresponse() as response:
            if response.status != 200:
                raise ValueError(f"cleanup returned {response.status}")
            return json.load(response)


def verify(url, expected):
    rows = read(url, "/api/sessions")
    ids = {row["id"] for row in rows}
    pins = {row["id"] for row in rows if row["pinned"]}
    if ids != expected or pins != {"chat-1"}:
        raise ValueError("unexpected chat selection or pin update")

    if not read(url, ITEM, headers=selected(OTHER))["pinned"]:
        raise ValueError("cleanup affected unexpected records")


def clean(url, storage):
    preview = read(url, CLEANUP + "?olderThanDays=30")["categories"]
    chats = next(entry for entry in preview if entry["category"] == "chats")
    result = overlap(url)

    # The current cleanup catalog only enumerates JSON files. A migration
    # must not silently expand the set of records that can be deleted.
    targets = ["seed"] if storage == "json" else []
    if chats["count"] != len(targets) or result["deletedChatIds"] != targets:
        raise ValueError(f"{storage} preview or deletion scope changed")

    if result["failed"] or result["deleted"] != len(targets):
        raise ValueError("unexpected cleanup outcome")
    if result["bytesFreed"] != chats["bytes"]:
        raise ValueError("cleanup byte count disagrees with preview")

    return {"chat-1", "active", "seed"} - set(targets)


def replay(launcher, root, home, storage, listener):
    path, _ = prepare(home, 2, 1)
    if storage == "sqlite":
        sqlite_store(root, home, path.parent)

    (home / "config").write_text(f"CODEBERG_WEB_RUNTIME={listener}\n")
    with running(launcher, root, home, delay_ms=500) as url:
        check_ports(
            url, launcher, web_owner="node" if listener == "node" else "codeberg-d"
        )
        read(url, "/api/sessions/chat-1", method="PATCH", body={"pinned": True})
        streaming(url)

        expected = clean(url, storage)
        verify(url, expected)
        read(url, "/api/sessions/chat-1", method="PATCH", body={"archived": True})

    with running(launcher, root, home) as url:
        verify(url, expected)
        if not read(url, "/api/sessions/chat-1")["archived"]:
            raise ValueError("write gate did not release")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    for storage in ("json", "sqlite"):
        for listener in ("node", "rust"):
            with TemporaryDirectory() as directory:
                replay(
                    args.launcher.resolve(),
                    args.root.resolve(),
                    Path(directory),
                    storage,
                    listener,
                )
            print(storage, listener, "cleanup checks passed")


if __name__ == "__main__":
    main()
