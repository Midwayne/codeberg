"""Run synthetic failure checks against the application without modifying user data."""

import argparse
import json
import tempfile
import time
from contextlib import contextmanager
from http.client import HTTPConnection
from pathlib import Path
from urllib.parse import urlsplit

import psutil

from .runtime_api import events, read, request, running, submission
from .runtime_fixture import PROJECT, ROOT, fixture
from .runtime_matrix import add_attachment, sqlite_store
from .runtime_pages import ITEM


@contextmanager
def inject(home, name):
    marker = home / name
    marker.touch()
    start = time.monotonic()
    try:
        yield
    finally:
        marker.unlink()

    calls = (home / "observations").read_text().splitlines().count(name)
    if calls != 1 or time.monotonic() - start > 5:
        raise ValueError(f"{name} did not complete with a single bounded attempt")


def storage(url, home, seed):
    path = "/api/sessions/seed"
    original = seed.read_bytes()
    read(url, path)

    with inject(home, "disk-full"):
        with request(
            url, path, method="PATCH", body={"title": "attempt"}, status=500
        ) as response:
            if b"No space left" not in response.read():
                raise ValueError("missing disk error")

    if seed.read_bytes() != original:
        raise ValueError("failed write changed the original")

    with inject(home, "slow-read"):
        if read(url, path) != json.loads(original):
            raise ValueError("slow read returned wrong state")

    with inject(home, "slow-catalog"):
        if read(url, "/api/projects")["defaultId"] != PROJECT:
            raise ValueError("cached catalog unavailable")


def verify_recovery(full, prefix, suffix, runs):
    if not prefix or not suffix or prefix + suffix != full or len(runs) != 1:
        raise ValueError("lost or duplicated events or admission")


def disconnect(url):
    conn = HTTPConnection(urlsplit(url).netloc, timeout=5)
    try:
        conn.putrequest("POST", "/api/chat")
        conn.putheader("Content-Type", "application/json")
        conn.putheader("Content-Length", "100")
        conn.endheaders(b'{"id":"partial"')
    finally:
        conn.close()

    body = submission("replay", "plain")
    with request(url, "/api/chat", method="POST", body=body) as stream:
        prefix = []
        for event in events(stream):
            prefix.append(event)
            if event["type"] == "text-delta":
                break

    with request(url, f"/api/chat/replay/stream?after={len(prefix)}") as stream:
        suffix = list(events(stream))
    return prefix, suffix


def replay(binary, root, home):
    seed = fixture(home)
    with running(
        binary, root, home, preload=Path(__file__).with_suffix(".mjs"), delay_ms=4
    ) as url:
        storage(url, home, seed)
        prefix, suffix = disconnect(url)

    with running(binary, root, home) as url:
        with request(url, "/api/chat/replay/stream") as stream:
            full = list(events(stream))
        info = read(url, "/api/chat/replay/run?requestId=first")
        if info["status"] != "completed" or info["eventCount"] != len(full):
            raise ValueError("restarted journal mismatch")

    runs = list((seed.parent / ".runs").glob("*/*/run.json"))
    verify_recovery(full, prefix, suffix, runs)
    return {
        "events": len(full),
        "cursor": len(prefix),
        "resumed": len(suffix),
        "runs": len(runs),
        "faults": (home / "observations").read_text().splitlines(),
    }


def refused_delete(binary, root, home):
    store = fixture(home, 1, 1).parent
    add_attachment(store)
    (blob,) = (store / ".blobs" / "seed").glob("*.txt")
    attachment = blob.read_bytes()

    with running(binary, root, home, preload=Path(__file__).with_suffix(".mjs")) as url:
        original = read(url, ITEM)
        with inject(home, "delete-denied"):
            with request(url, ITEM, method="DELETE", status=500):
                pass

    with running(binary, root, home) as url:
        if read(url, ITEM) != original or blob.read_bytes() != attachment:
            raise ValueError("failed deletion lost chat content on restart")

        with request(url, ITEM, method="DELETE", status=204):
            pass
        with request(url, ITEM, status=404):
            pass

    if blob.exists():
        raise ValueError("retry left an orphaned attachment")

    return "failed delete preserved the attachment and retry completed"


def lose_worker(binary, root, home):
    store = fixture(home).parent
    sqlite_store(root, home, store)
    with running(binary, root, home) as url:
        expected = read(url, "/api/sessions")
        children = psutil.Process().children(recursive=True)
        (worker,) = [
            proc
            for proc in children
            if proc.is_running()
            and proc.status() != psutil.STATUS_ZOMBIE
            and "--agent-worker" in proc.cmdline()
            and proc.cwd() == str(store)
        ]
        worker.kill()
        worker.wait(timeout=5)
        if read(url, "/api/sessions") != expected or any(store.glob("*.json")):
            raise ValueError("worker recovery changed store")
    return "sqlite reopened after worker exit"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()
    results = {}
    for check in (replay, refused_delete, lose_worker):
        with tempfile.TemporaryDirectory() as directory:
            results[check.__name__] = check(
                args.binary.resolve(), args.root.resolve(), Path(directory)
            )
    print(json.dumps(results, indent=2))
