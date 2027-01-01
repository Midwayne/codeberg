"""Check opt-in browser updates against a disposable loopback service."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import request
from .runtime_update_listener import Fixture, IDLE, bridge, listener
from .runtime_updates import CHECK, RESTART

FLAG = "--update-check-v1"


class Control(Fixture):
    def do_POST(self):
        if self.headers.get("Authorization") != f"Bearer {self.server.token}":
            self.send_error(401)
            return

        data = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        self.server.calls.append((self.path, data))
        code, body = self.server.reply
        self.send_response(code)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def verify(url, api, server):
    for origin, media, status in [
        ("null", "application/json", 403),
        (url, "text/plain", 415),
    ]:
        headers = {"Origin": origin, "Content-Type": media}
        with request(url, CHECK, method="POST", headers=headers, status=status):
            pass

    with request(url, CHECK, status=405), request(
        api, CHECK, method="POST", status=404
    ):
        pass
    with request(url, RESTART, method="POST", status=503):
        pass
    if server.calls:
        raise ValueError("rejected request reached the control")

    ready = IDLE | dict(state="ready")
    token = server.token
    cases = [
        (202, json.dumps(ready | dict(internal=token)), 200, ready),
        (409, token, 409, {"error": "No update is ready yet."}),
        (200, json.dumps(ready | dict(message=token)), 503, None),
        (302, "", 503, None),
        (200, "x" * 65537, 503, None),
    ]
    for code, body, status, expected in cases:
        server.reply = code, body.encode()
        with request(
            url,
            CHECK + "?ignored",
            method="POST",
            body={"version": "ignored"},
            headers={"Origin": url},
            status=status,
        ) as response:
            result = json.load(response)
            if response.headers.get("Cache-Control") != "no-store":
                raise ValueError("cacheable check response")
            if token in str(result) or (expected is not None and result != expected):
                raise ValueError("unsafe or incorrect check projection")

    if server.calls != [("/check", b"")] * len(cases):
        raise ValueError("unexpected bridge request or retry")


def replay(binary):
    with bridge(Control) as server, TemporaryDirectory() as name:
        home = Path(name)
        with listener(binary, home, server, True, FLAG) as (url, api):
            verify(url, api, server)

        server.calls.clear()
        with listener(binary, home, server, True) as (url, _):
            with request(url, CHECK, method="POST", status=503):
                pass
        if server.calls:
            raise ValueError("status-only rollback still dispatched checks")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    replay(parser.parse_args().binary)
    print("Check isolation, dispatch, projection and rollback passed")
