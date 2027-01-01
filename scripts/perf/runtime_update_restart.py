"""Compare browser restart behavior on a disposable authenticated control."""

import argparse
import json
import subprocess
from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

from .runtime_api import request
from .runtime_update_check import Control, FLAG as CHECK_FLAG
from .runtime_session_cases import until
from .runtime_update_listener import IDLE, bridge, configuration, daemon, listener
from .runtime_updates import RESTART

FLAG = "--update-restart-v1"


def post(url, payload, expected, **headers):
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=6)) as client:
        client.request(
            "POST", RESTART, payload, {"Content-Type": "application/json"} | headers
        )
        with client.getresponse() as response:
            if response.status != expected:
                raise ValueError(f"expected {expected}, received {response.status}")
            if expected == 403:
                return None
            if response.headers.get("Cache-Control") != "no-store":
                raise ValueError("cacheable restart reply")
            if expected == 415:
                return None

            return json.load(response)


def verify(server, url, api):
    server.reply = 500, b""
    with request(url, RESTART, status=405), request(
        api, RESTART, method="POST", status=404
    ):
        pass

    post(url, b"{}", 403, Origin="null")
    post(url, b"{}", 415, **{"Content-Type": "text/plain"})
    for invalid in (b"{", b"null", b"[]", b'{"version":null}', b'{"verison":"stale"}'):
        post(url, invalid, 400)

    selected = b'{"version":"shown"}'
    limit = selected.ljust(4096)
    post(url, limit + b" ", 413)
    if server.calls:
        raise ValueError("invalid restart reached launcher")

    ready = IDLE | dict(state="ready")
    server.reply = 202, json.dumps(ready | dict(private=server.token)).encode()
    for payload in (b"", b"{}", limit):
        if post(url, payload, 202) != ready:
            raise ValueError("unexpected accepted restart")

    server.reply = 409, b"Version changed\n"
    stale = b'{"version":"old"}'
    if post(url, stale, 409) != {"error": "Version changed"}:
        raise ValueError("stale version refusal lost")

    server.reply = 409, server.token.encode()
    if post(url, selected, 409) != {"error": "No update is ready yet."}:
        raise ValueError("unsafe refusal")

    server.reply = 500, b""
    post(url, selected, 503)
    expected = [b"", b"", selected, stale, selected, selected]
    if server.calls != [("/restart", data) for data in expected]:
        raise ValueError("unexpected version, path or repeated restart")


def compare_agent(binary, script):
    with bridge(Control) as server, TemporaryDirectory() as name:
        home = Path(name)
        command, env, api, url = configuration(binary, home, False)

        with daemon(command, env, home, api, None, (server.token,)):
            agent_env = dict(
                env,
                CODEBERG_WEB_PORT=command[3],
                CODEBERG_DAEMON_URL=api,
                CODEBERG_UPDATE_CONTROL_URL=f"http://127.0.0.1:{server.server_port}",
                CODEBERG_UPDATE_CONTROL_TOKEN=server.token,
            )
            args = ["node", script, *command[1:3], *command[4:]]
            with subprocess.Popen(
                args, env=agent_env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT
            ) as agent:
                try:
                    until(command[2].is_socket, 5)
                    verify(server, url, api)
                finally:
                    agent.terminate()
                    output, _ = agent.communicate(timeout=15)
                    if server.token.encode() in output:
                        raise ValueError("update credential reached agent output")


def replay(binary):
    with bridge(Control) as server, TemporaryDirectory() as name:
        home = Path(name)
        with listener(binary, home, server, True, CHECK_FLAG, FLAG) as (url, api):
            verify(server, url, api)

        server.calls.clear()
        with listener(binary, home, server, True, CHECK_FLAG) as (url, _):
            post(url, b"{}", 503)
        if server.calls:
            raise ValueError("dispatch after rollback")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("script", type=Path)
    args = parser.parse_args()
    compare_agent(args.binary, args.script)
    replay(args.binary)
    print("Restart selection, rejection, dispatch and rollback passed")
