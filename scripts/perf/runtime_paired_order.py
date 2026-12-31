"""Hold a paired Tools save against a concurrent fake search service."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read
from .runtime_search_contract import TOOLS
from .runtime_session_cases import until
from .runtime_tool_order import overlap
from .runtime_tools_stack import exercise
from .runtime_update_listener import Fixture, bridge


class HeldSearch(Fixture):
    def do_GET(self):
        self.respond(self.server.enabled)

    def do_PUT(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.respond(data["enabled"])

    def respond(self, enabled):
        if self.headers.get("Authorization") != f"Bearer {self.server.token}":
            self.send_error(401)
            return

        home = self.server.home
        self.server.calls.append((self.command, enabled))
        gate = home / "hold-disable"
        if self.command == "PUT" and not enabled and gate.exists():
            (home / "disabling").touch()
            until(lambda: not gate.exists(), 4)

        self.server.enabled = enabled
        worker = (
            dict(status="ready", url="http://127.0.0.1:1")
            if enabled
            else dict(status="disabled")
        )
        data = json.dumps(worker).encode()
        (home / "last-worker").write_bytes(data)
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def verify(home, url, search):
    preferences = home / "tool-settings.json"
    if read(url, TOOLS)["status"] != "ready":
        raise ValueError("paired restore did not enable the worker")

    result = overlap(url, home, preferences, search.reader, dropped=search.disconnect)
    if result != ("error", "disabled"):
        raise ValueError("independent or serialized observation changed")
    if search.calls != [("PUT", True), ("GET", True), ("PUT", False), ("GET", False)]:
        raise ValueError("unexpected paired dispatch")


def replay(args, dropped):
    with TemporaryDirectory() as name, bridge(
        HeldSearch, concurrent=True
    ) as search, bridge() as update:
        home = Path(name)
        search.home = home
        search.enabled = False
        search.reader = args.reader
        search.disconnect = dropped
        (home / "tool-settings.json").write_text('{"webSearch":true}')

        marker = Path(__file__).with_name("runtime_tool_arrival.mjs")
        exercise(args.binary, args.script, home, search, update, verify, marker)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("script", type=Path)
    parser.add_argument("reader", type=Path)
    args = parser.parse_args()

    for dropped in (False, True):
        replay(args, dropped)
        print(
            "disconnected" if dropped else "connected",
            "independent error, queued disabled",
        )
