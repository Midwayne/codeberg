"""Check private update status without Node, real controls or a live installation."""

import argparse
import json
import os
import secrets
import subprocess
import time
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread

from .runtime_api import request
from .runtime_fixture import ports

FLAG = "--update-status-v1"
STATUS = "/api/update"
IDLE = dict(state="idle", current="fixture", automatic=False)


class Fixture(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.calls.append(self.path)
        token = self.server.token
        if self.headers.get("Authorization") != f"Bearer {token}":
            self.send_error(401)
            return

        body = json.dumps(IDLE | dict(diagnostic=token)).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


@contextmanager
def bridge(handler=Fixture, *, concurrent=False):
    server_type = ThreadingHTTPServer if concurrent else HTTPServer
    with server_type(("127.0.0.1", 0), handler) as server:
        server.calls = []
        server.token = secrets.token_hex(32)
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield server
        finally:
            server.shutdown()
            thread.join()


def configuration(binary, home, selected):
    search, web = ports()
    env = dict(
        HOME=str(home),
        CODEBERG_HOME=str(home),
        CODEBERG_HTTP_PORT=search,
        PATH=os.environ["PATH"],
    )
    command = [
        binary,
        "--web-socket-v1",
        home / "missing.sock",
        web,
        "--local-projects-v1",
    ]
    if selected:
        command.append(FLAG)

    api = "http://127.0.0.1:" + search
    url = "http://127.0.0.1:" + web
    return command, env, api, url


def reject_handoff(binary, home, server, stalled):
    command, env, _, _ = configuration(binary, home, True)
    with subprocess.Popen(
        command,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    ) as process:
        try:
            invalid = dict(version=2, port=server.server_port, token=server.token)
            process.stdin.write(json.dumps(invalid).encode())
            process.stdin.flush()
            if not stalled:
                process.stdin.close()

            code = process.wait(timeout=8)
            output = process.stdout.read()
        finally:
            if process.poll() is None:
                process.kill()

    expected = b"update handoff timed out" if stalled else b"invalid update handoff"
    if not code or expected not in output or server.token.encode() in output:
        raise ValueError("unsafe or missing startup refusal")


@contextmanager
def listener(binary, home, server, selected, *flags):
    command, env, api, url = configuration(binary, home, selected)
    command.extend(flags)
    data = (
        dict(version=1, port=server.server_port, token=server.token)
        if selected
        else None
    )
    with daemon(command, env, home, api, data, (server.token,)):
        yield url, api


@contextmanager
def daemon(command, env, home, api, data, tokens):
    log = home / "log"
    with log.open("wb") as output:
        process = subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=output, stderr=output, env=env
        )
        try:
            if data is not None:
                process.stdin.write(json.dumps(data).encode())
            process.stdin.close()

            for _ in range(200):
                if process.poll() is not None:
                    raise RuntimeError("listener exited before readiness")
                try:
                    with request(api, "/health"):
                        break
                except OSError:
                    time.sleep(0.05)
            else:
                raise TimeoutError("listener did not become ready")

            yield
        finally:
            process.terminate()
            process.wait(timeout=15)
            if any(token.encode() in log.read_bytes() for token in tokens):
                raise ValueError("control setting reached the log")


def verify(url, api):
    with request(api, STATUS, status=404):
        pass
    with request(
        url, STATUS, headers={"Origin": "https://example.invalid"}, status=403
    ):
        pass
    with request(url, STATUS, method="POST", body={}, status=405):
        pass
    for path in ("/check", "/restart"):
        with request(url, STATUS + path, method="POST", body={}, status=503):
            pass

    for origin in (None, url, url.replace("http:", "https:")):
        headers = {"Origin": origin} if origin else None
        with request(url, STATUS + "?project=ignored", headers=headers) as response:
            if (
                json.load(response) != IDLE
                or response.headers.get("Cache-Control") != "no-store"
            ):
                raise ValueError("unexpected update status")


def replay(binary):
    with bridge() as server:
        for stalled in (False, True):
            with TemporaryDirectory() as temp:
                reject_handoff(binary, Path(temp), server, stalled)

        for selected in (False, True, False):
            with TemporaryDirectory() as temp:
                with listener(binary, Path(temp), server, selected) as (url, api):
                    if selected:
                        verify(url, api)
                    else:
                        with request(url, STATUS, status=503):
                            pass

        if server.calls != ["/"] * 3:
            raise ValueError("unexpected bridge call count or path")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    replay(args.binary.resolve())
    print("private status, origin, listener isolation and rollback passed")
