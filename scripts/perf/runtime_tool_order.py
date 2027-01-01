"""Compare queued Tools reads with an independent snapshot during a held disable."""

import json
import subprocess
from concurrent.futures import ThreadPoolExecutor, wait
from functools import partial
from http.client import HTTPConnection
from pathlib import Path
from urllib.parse import urlsplit

from .runtime_api import read, running
from .runtime_search_contract import TOOLS
from .runtime_session_cases import run_matrix, stack_parser, until
from .runtime_startup import check_ports


def independent(reader, preferences):
    stored = preferences.read_text()
    worker = preferences.with_name("last-worker").read_text()
    reply = dict(code=200, body=worker)
    fixture = dict(stored=stored, managed=True, reply=reply)
    result = subprocess.run(
        [reader, "--tools"],
        input=json.dumps(fixture),
        env={},
        check=True,
        text=True,
        capture_output=True,
        timeout=2,
    )
    return json.loads(result.stdout)["body"]


def begin_disable(url, home, clients, dropped):
    change = {"webSearch": False}
    if not dropped:
        write = clients.submit(read, url, TOOLS, method="PUT", body=change)
        until((home / "disabling").exists, 2)
        return write

    client = HTTPConnection(urlsplit(url).netloc, timeout=5)
    try:
        client.request(
            "PUT", TOOLS, json.dumps(change), {"Content-Type": "application/json"}
        )
        until((home / "disabling").exists, 2)
    finally:
        client.close()

    return None


def overlap(url, home, preferences, reader, *, dropped=False):
    gate = home / "hold-disable"
    gate.touch()
    with ThreadPoolExecutor(max_workers=2) as clients:
        try:
            write = begin_disable(url, home, clients, dropped)
            stored = preferences.read_text()
            if json.loads(stored)["webSearch"] is not False:
                raise ValueError("disable not durable at the hold")

            inspect = clients.submit(read, url, TOOLS)
            until((home / "inspect-arrived").exists, 2)
            snapshot = independent(reader, preferences)
            pending = [inspect] if dropped else [write, inspect]
            if wait(pending, timeout=0.2).done:
                raise ValueError("queued operation completed before release")
        finally:
            gate.unlink()

        current = inspect.result()
        if write is not None and write.result() != current:
            raise ValueError("queued inspection differs from save response")
        if current["status"] != "disabled" or current["webSearch"]:
            raise ValueError("queued inspection differs from saved settings")

        if independent(reader, preferences) != current:
            raise ValueError("post-disable snapshot differs")

        return snapshot["status"], current["status"]


def replay(launcher, root, home, storage, owner, *, reader, strict):
    preferences = home / "tool-settings.json"
    preferences.write_text('{"webSearch":true}')
    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        check_ports(url, launcher, web_owner=owner)
        initial = read(url, TOOLS)
        if initial["status"] != "ready" or independent(reader, preferences) != initial:
            raise ValueError("fixture was not restored")

        observed = overlap(url, home, preferences, reader)

    log = (home / "search-operations").read_text().splitlines()
    calls = [json.loads(line) for line in log]
    if calls != [["PUT", True], ["GET", True], ["PUT", False], ["GET", False]]:
        raise ValueError("unexpected control dispatch")

    if strict and observed[0] != observed[1]:
        raise ValueError(f"independent {observed[0]}, queued {observed[1]}")
    return f"independent {observed[0]}, queued {observed[1]}"


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--reader", type=Path, required=True)
    parser.add_argument("--require-independent-parity", action="store_true")
    args = parser.parse_args()
    run_matrix(
        args,
        partial(
            replay, reader=args.reader.resolve(), strict=args.require_independent_parity
        ),
        ("json",),
    )
