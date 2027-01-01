"""Exercise the isolated daemon Tools socket without running a live worker."""

import argparse
import json
import os
import socket
import subprocess
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import request
from .runtime_search_contract import TOOLS
from .runtime_update_listener import Fixture, bridge, configuration, daemon

FLAGS = ["--model-catalog-v1", "--model-writer-v1", "--tools-owner-v1"]


class Search(Fixture):
    def do_PUT(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if data != {"enabled": False}:
            self.send_error(400)
            return

        self.do_GET()

    def do_GET(self):
        if self.headers.get("Authorization") != f"Bearer {self.server.token}":
            self.send_error(401)
            return

        self.server.calls.append((self.command, self.path))
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"status":"disabled"}')


def call(home, action, **args):
    connection = HTTPConnection("localhost", timeout=5)
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
        client.settimeout(5)
        client.connect(os.fspath(home / "t.sock"))
        connection.sock = client
        connection.request(
            "POST",
            "/tools",
            json.dumps(dict(action=action, **args)),
            {"Content-Type": "application/json"},
        )
        with connection.getresponse() as response:
            return response.status, json.load(response)


def verify(home, api, url):
    # Delegating the writer alone still requires Node for public inspection.
    with request(url, TOOLS, status=503):
        pass

    for listener, status in [(api, 404), (url, 503)]:
        with request(
            listener,
            "/tools",
            method="POST",
            body={"action": "environment"},
            status=status,
        ) as response:
            if str(home).encode() in response.read():
                raise ValueError("private path on public listener")

    status, body = call(home, "update", change={"browserUse": True})
    if (
        status != 200
        or body.get("browserUse") is not True
        or str(home) in json.dumps(body)
    ):
        raise ValueError("unexpected update response")
    if call(home, "current") != (200, body):
        raise ValueError("inconsistent inspection")

    status, values = call(home, "environment")
    if status != 200 or values["CODEBERG_BROWSER_SETTINGS_PATH"] != str(
        home / "tool-settings.json"
    ):
        raise ValueError("missing private turn values")

    status, error = call(home, "update", change={"browserUse": False})
    if status != 503 or error["code"] != "browser_cleanup_unconfirmed":
        raise ValueError("missing callback treated as successful")


def pair(search, update):
    def entry(server):
        return dict(version=1, port=server.server_port, token=server.token)

    return dict(search=entry(search), update=entry(update))


def exercise(binary, home, search, update):
    command, env, api, url = configuration(binary, home, False)
    command.extend(FLAGS)
    handoff = pair(search, update)
    tokens = (search.token, update.token)
    with daemon(command, env, home, api, handoff, tokens):
        verify(home, api, url)
        if not (home / "m.sock").is_socket() or update.calls:
            raise ValueError("model writer missing or unexpected update dispatch")

    if search.calls != [("PUT", "/"), ("GET", "/"), ("PUT", "/")]:
        raise ValueError("unexpected search dispatch")


def reject(binary, home, search, update):
    command, env, _, _ = configuration(binary, home, False)
    valid = pair(search, update)
    for socket_name, flags, data in [
        ("w.sock", FLAGS, {}),
        ("w.sock", FLAGS + ["--update-status-v1"], valid),
        ("w.sock", FLAGS + ["--paired-updates-v1"], valid),
        ("w.sock", ["--paired-updates-v1"], valid),
        ("w.sock", ["--tools-owner-v1"], valid),
        ("w.sock", FLAGS + ["--tools-owner-v1"], valid),
        ("w.sock", FLAGS[:-1] + ["--tools-reader-v1"], valid),
        ("w.sock", FLAGS + ["--tools-reader-v1"] * 2, valid),
        ("w.sock", FLAGS + ["--tools-mutations-v1"], valid),
        ("w.sock", FLAGS + ["--tools-reader-v1"] + ["--tools-mutations-v1"] * 2, valid),
        ("t.sock", FLAGS, valid),
        ("c.sock", FLAGS, valid),
        ("m.sock", FLAGS[:-1], {}),
    ]:
        command[2] = home / socket_name
        result = subprocess.run(
            command + flags,
            env=env,
            input=json.dumps(data).encode(),
            capture_output=True,
            timeout=8,
        )
        output = result.stdout + result.stderr
        if result.returncode == 0 or any(
            s.token.encode() in output for s in (search, update)
        ):
            raise ValueError("unsafe control startup")
        if list(home.glob("*.sock")):
            raise ValueError("unexpected private listener")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()

    with TemporaryDirectory() as name, bridge(Search) as search, bridge() as update:
        reject(args.binary, Path(name), search, update)
        exercise(args.binary, Path(name), search, update)
    print("Private Tools socket, turn values and listener separation passed")
