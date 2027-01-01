"""Exercise a built-in command catalog without a running Node listener."""

import argparse
import hashlib
import json
import socket
import subprocess
from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

from .runtime_api import request
from .runtime_browse import OTHER, prepare
from .runtime_commands import COMMANDS, built_commands
from .runtime_fixture import PROJECT
from .runtime_projects import selected
from .runtime_update_listener import configuration, daemon


def verify(url, api, expected):
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=4)) as client:
        client.request("GET", COMMANDS)
        with client.getresponse() as response:
            if response.status != 200 or response.read() != expected:
                raise ValueError("default project catalog mismatch")

    for project in (PROJECT, OTHER):
        with request(url, COMMANDS + "?ignored", headers=selected(project)) as response:
            if (
                response.read() != expected
                or response.headers.get("Cache-Control") != "no-store"
                or response.headers.get("Content-Type")
                != "application/json; charset=utf-8"
            ):
                raise ValueError("selected project catalog mismatch")

    with request(api, COMMANDS, status=404):
        pass
    with request(url, COMMANDS, method="POST", status=503):
        pass
    with request(url, COMMANDS, headers=selected("p-ffffffffffffffff"), status=503):
        pass


def during_deletion(url, address):
    client = HTTPConnection(urlsplit(url).netloc, timeout=4)
    with closing(client), socket.socket(socket.AF_UNIX) as listener:
        listener.settimeout(3)
        listener.bind(str(address))
        listener.listen()
        client.request("DELETE", f"/api/projects/{PROJECT}")

        pending, _ = listener.accept()
        with pending:
            pending.settimeout(3)
            with pending.makefile("rb") as stream:
                if not stream.readline().startswith(b"DELETE "):
                    raise ValueError("missing deletion")
                while stream.readline() not in (b"", b"\r\n"):
                    pass

            listener.close()
            with request(url, COMMANDS, status=503):
                pass

            pending.sendall(b"HTTP/1.1 409 Conflict\r\nContent-Length: 0\r\n\r\n")

        with client.getresponse() as response:
            if response.status != 409:
                raise ValueError("deletion proxy did not preserve refusal")


def run(binary, data, digest, *, direct=False, link=False):
    with TemporaryDirectory() as name:
        home = Path(name)
        prepare(home, 1, 1)
        command, env, api, url = configuration(binary, home, False)
        snapshot = home / "commands-v1.json"
        if data is not None:
            if link:
                target = home / "other.json"
                target.write_bytes(data)
                snapshot.symlink_to(target)
            else:
                snapshot.write_bytes(data)

        if digest is not None:
            command.extend(["--command-catalog-v1", digest])

        with daemon(command, env, home, api, None, ()):
            if direct:
                snapshot.write_text("[]")
                verify(url, api, data)
                during_deletion(url, command[2])
                verify(url, api, data)
            else:
                with request(url, COMMANDS, status=503):
                    pass


def invalid_options(binary, digest):
    with TemporaryDirectory() as name:
        command, env, _, _ = configuration(binary, Path(name), False)
        flag = "--command-catalog-v1"
        for options in ([flag], [flag, digest[:-1]], [flag, digest, flag, digest]):
            result = subprocess.run(
                command + options, env=env, capture_output=True, timeout=4
            )
            if result.returncode == 0:
                raise ValueError("invalid command options accepted")


def replay(binary, root):
    commands = built_commands(root)
    data = (root / "agent/dist/web.commands.json").read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    invalid_options(binary, digest)
    run(binary, data, digest, direct=True)
    run(binary, None, digest)
    run(binary, data + b" ", digest)
    run(binary, data, digest, link=True)
    for invalid in (
        b"{",
        b"[]",
        json.dumps(commands * 2).encode(),
        json.dumps([commands[0] | dict(private=True)]).encode(),
    ):
        run(binary, invalid, hashlib.sha256(invalid).hexdigest())
    run(binary, data, None)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--root", type=Path, default=Path.cwd())
    args = parser.parse_args()
    replay(args.binary, args.root)
    print(
        "Default and selected commands, isolation, invalid snapshots and rollback passed"
    )
