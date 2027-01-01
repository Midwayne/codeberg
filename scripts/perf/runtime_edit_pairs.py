"""Compare acknowledged edits in alternating release stacks with offline rollback."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic_ns

from .runtime_api import read, request, running
from .runtime_fixture import fixture, message
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM
from .runtime_startup import check_ports

REMOVED = "/api/sessions/chat-1"
MESSAGES = [message(index) for index in range(52)]


def verify(url):
    saved = read(url, ITEM)
    expected = {
        "title": "Manual",
        "titleEdited": True,
        "messages": MESSAGES,
        "pinned": True,
        "archived": True,
    }
    if any(saved.get(key) != value for key, value in expected.items()):
        raise ValueError("acknowledged edit missing")

    with request(url, REMOVED, status=404):
        pass
    rows = read(url, "/api/sessions")
    ids = {row["id"] for row in rows}
    if len(rows) != 89 or ids != {"seed"} | {f"chat-{i}" for i in range(2, 90)}:
        raise ValueError("unexpected sidebar after deletion")
    return saved, rows


def measure(url):
    operations = [
        ("rename", ITEM, "PATCH", {"title": "Manual"}),
        ("pin", ITEM, "PATCH", {"pinned": True}),
        ("archive", ITEM, "PATCH", {"archived": True}),
        ("replace", ITEM, "PUT", {"title": "Derived", "messages": MESSAGES}),
        ("delete", REMOVED, "DELETE", None),
    ]
    elapsed = {}
    sent = received = 0

    for name, path, method, body in operations:
        status = 204 if method == "DELETE" else 200
        start = monotonic_ns()
        with request(url, path, method=method, body=body, status=status) as response:
            data = response.read()
        elapsed[name] = (monotonic_ns() - start) / 1_000_000
        received += len(data)
        if body is not None:
            sent += len(json.dumps(body).encode())
            if json.loads(data) != {"ok": True}:
                raise ValueError("unexpected edit response")

    return {
        "total_ms": sum(elapsed.values()),
        "ms": elapsed,
        "sent": sent,
        "received": received,
    }


def sample(home, storage, stack, rollback):
    binary, root = stack
    store = fixture(home, 90, 51).parent
    if storage == "sqlite":
        sqlite_store(root, home, store)

    config = home / "config"
    config.write_text("CODEBERG_WEB_RUNTIME=rust\n")
    with running(binary, root, home) as url:
        check_ports(url, binary, web_owner="codeberg-d")
        if len(read(url, "/api/sessions")) != 90:
            raise ValueError("missing initial sidebar rows")
        result = measure(url)
        expected = verify(url)

    config.write_text("CODEBERG_WEB_RUNTIME=node\n")
    with running(*rollback, home) as url:
        check_ports(url, rollback[0])
        if verify(url) != expected:
            raise ValueError("rollback changed the saved record or sidebar")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("parent", "candidate", "rollback"):
        parser.add_argument(
            "--" + name, type=Path, nargs=2, required=True, metavar=("LAUNCHER", "ROOT")
        )
    args = parser.parse_args()
    stacks = {
        name: tuple(path.resolve() for path in paths)
        for name, paths in vars(args).items()
    }
    rollback = stacks.pop("rollback")

    for storage in ("json", "sqlite"):
        variants = list(stacks.items())
        for pair in range(1, 6):
            for variant, stack in variants:
                with TemporaryDirectory() as temp:
                    result = sample(Path(temp), storage, stack, rollback)
                print(
                    json.dumps(
                        dict(storage=storage, pair=pair, variant=variant, **result)
                    ),
                    flush=True,
                )
            variants.reverse()


if __name__ == "__main__":
    main()
