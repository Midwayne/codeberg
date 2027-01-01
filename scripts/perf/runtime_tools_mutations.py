"""Compare proxied and direct Tools mutations in independent temporary homes."""

import argparse
import json
from functools import partial
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

from .runtime_api import read
from .runtime_search_contract import TOOLS
from .runtime_tools_listener import Search
from .runtime_tools_reader import READER
from .runtime_tools_stack import exercise
from .runtime_update_listener import bridge

MUTATIONS = "--tools-mutations-v1"
JSON = "application/json"


def cases():
    payload = b'{"browserUse":true}'
    yield "PUT", payload, JSON, "null", 403
    yield "POST", payload, JSON, None, 405
    yield "PUT", payload, None, None, 415
    yield "PUT", payload, "text/plain", None, 415
    yield "PUT", b"{", JSON, None, 400
    yield "PUT", b"", JSON, None, 400
    yield "PUT", b"[]", JSON, None, 400
    yield "PUT", b'{"browserUse":null}', JSON, None, 400
    yield "PUT", payload.ljust(4097), JSON, None, 413
    yield "PUT", payload.ljust(4096), JSON + "; charset=utf-8", None, 200
    yield "PUT", b'{"browserVision":true,"action":"environment"}', JSON, None, 200
    yield "PUT", b'{"proactive":true}', JSON, None, 200
    yield "PUT", b'{"browserUse":false}', JSON, None, 200


def replay(home, url, search, *, direct):
    path = home / "tool-settings.json"
    if direct:
        # No PUT can succeed by silently proxying back through the agent.
        (home / "t.sock").rename(home / "unreachable.sock")

    results = []
    for method, body, content, origin, status in cases():
        before = path.read_bytes() if path.exists() else None
        calls = len(search.calls)
        headers = {}
        if content:
            headers["Content-Type"] = content
        if origin:
            headers["Origin"] = origin

        connection = HTTPConnection(urlsplit(url).netloc, timeout=5)
        try:
            connection.request(method, TOOLS, body, headers)
            with connection.getresponse() as response:
                if (
                    response.status != status
                    or response.getheader("Cache-Control") != "no-store"
                ):
                    raise ValueError(f"unexpected response in case {len(results)}")
                kind = response.getheader("Content-Type")
                data = response.read()
        finally:
            connection.close()

        after = path.read_bytes() if path.exists() else None
        if status != 200 and (after != before or calls != len(search.calls)):
            raise ValueError("rejected command changed state")
        if status == 200 and (not after or len(search.calls) != calls + 1):
            raise ValueError("expected one configure operation")
        results.append(
            (kind, json.loads(data) if kind.startswith(JSON) else data, after)
        )

    read(url, TOOLS, method="PUT", body={"browserUse": True})
    (home / "c.sock").rename(home / "missing-callback.sock")
    calls = len(search.calls)
    error = read(url, TOOLS, method="PUT", body={"browserUse": False}, status=503)
    if json.loads(path.read_text())["browserUse"] or len(search.calls) != calls:
        raise ValueError("unexpected effects after losing cancellation")

    return [*results, (JSON, error, path.read_bytes())]


def run(args, direct):
    with TemporaryDirectory() as name, bridge(Search) as search, bridge() as update:
        flags = [READER, MUTATIONS] if direct else []
        return exercise(
            args.binary,
            args.script,
            Path(name),
            search,
            update,
            partial(replay, direct=direct),
            daemon_flags=flags,
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("script", type=Path)
    args = parser.parse_args()
    expected = run(args, False)
    if run(args, True) != expected:
        raise ValueError("different mutation response or settings bytes")
    print(len(expected), "matched mutation responses, effects and settings bytes")
