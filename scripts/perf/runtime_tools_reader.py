"""Check browser Tools reads and private writes with no Node process present."""

import argparse
import json
from concurrent.futures import ThreadPoolExecutor, wait
from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

from .runtime_api import read, request
from .runtime_paired_order import HeldSearch
from .runtime_search_contract import TOOLS, cases
from .runtime_session_cases import until
from .runtime_tools_listener import FLAGS, call, pair
from .runtime_update_listener import bridge, configuration, daemon

READER = "--tools-reader-v1"


class Search(HeldSearch):
    def do_GET(self):
        if self.server.reply is None:
            return super().do_GET()

        if self.headers.get("Authorization") != f"Bearer {self.server.token}":
            self.send_error(401)
            return

        code, body = self.server.reply
        self.send_response(code)
        self.end_headers()
        self.wfile.write(body.encode())


def compare(home, url, search, update):
    private = (
        f"http://127.0.0.1:{search.server_port}",
        f"http://127.0.0.1:{update.server_port}",
        search.token,
        update.token,
    )

    for enabled in (True, False):
        status, _ = call(
            home, "update", change={"webSearch": enabled, "browserUse": True}
        )
        if status != 200:
            raise ValueError("preference update failed")

        for code, body, expected in cases(enabled, private):
            search.reply = (code, body)
            public = read(url, TOOLS)
            if public["status"] != expected or call(home, "current") != (200, public):
                raise ValueError("browser and private inspection differ")
            if any(marker in json.dumps(public) for marker in private):
                raise ValueError("control value reached browser")


def ordering(home, url, search):
    gate = home / "hold-disable"
    gate.touch()
    client = HTTPConnection(urlsplit(url).netloc, timeout=5)
    with closing(client), ThreadPoolExecutor(max_workers=2) as callers:
        try:
            write = callers.submit(call, home, "update", change={"webSearch": False})
            until((home / "disabling").exists, 2)
            client.request("GET", TOOLS)
            inspect = callers.submit(client.getresponse)
            if wait([write, inspect], timeout=0.2).done:
                raise ValueError("browser read escaped the held save")
        finally:
            gate.unlink()

        status, saved = write.result()
        with inspect.result() as response:
            if response.status != 200 or json.load(response) != saved:
                raise ValueError(
                    "browser inspection differs from the committed disable"
                )

        if status != 200 or saved["status"] != "disabled":
            raise ValueError("disable failed")

    if search.calls[-2:] != [("PUT", False), ("GET", False)]:
        raise ValueError("incorrect service operation order")


def verify(home, url, api, search):
    with request(api, TOOLS, status=404):
        pass
    with request(url, TOOLS, method="PUT", body={"webSearch": True}, status=503):
        pass
    with request(
        url, TOOLS, headers={"Origin": "https://example.invalid"}, status=403
    ) as response:
        if response.headers.get("Cache-Control") != "no-store":
            raise ValueError("cacheable cross-origin rejection")
    if search.calls or (home / "tool-settings.json").exists():
        raise ValueError("unexpected control or write")

    status, saved = call(home, "update", change={"webSearch": True, "browserUse": True})
    if status != 200 or saved.get("status") != "ready":
        raise ValueError("worker did not start")
    for origin in (url, url.replace("http:", "https:")):
        with request(
            url, TOOLS + "?project=ignored", headers={"Origin": origin}
        ) as response:
            body = json.load(response)
            if response.headers.get("Cache-Control") != "no-store" or body != saved:
                raise ValueError("browser snapshot changed")
            if "127.0.0.1" in json.dumps(body) or str(home) in json.dumps(body):
                raise ValueError("private data reached browser")

    ordering(home, url, search)
    path = home / "tool-settings.json"
    previous = path.read_bytes()
    path.write_text("{")
    status, error = call(home, "current")
    if status != 503 or read(url, TOOLS, status=503) != {"error": error["message"]}:
        raise ValueError("invalid file response differs from the agent contract")
    path.write_bytes(previous)


def replay(binary):
    with TemporaryDirectory() as name, bridge(
        Search, concurrent=True
    ) as search, bridge() as update:
        home = Path(name)
        search.reply = None
        search.enabled = False
        search.home = home
        command, env, api, url = configuration(binary, home, False)
        command.extend([*FLAGS, READER])

        with daemon(
            command, env, home, api, pair(search, update), (search.token, update.token)
        ):
            verify(home, url, api, search)
            compare(home, url, search, update)
        if update.calls:
            raise ValueError("unexpected update dispatch")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    replay(parser.parse_args().binary)
    print("Browser Tools read, private write ordering, origin and error parity passed")
