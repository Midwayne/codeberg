"""Exercise private status cancellation with a manually driven loopback bridge."""

import argparse
import json
import secrets
from contextlib import closing, contextmanager
from http.client import HTTPConnection, parse_headers
from http.server import HTTPServer
from pathlib import Path
from select import select
from tempfile import TemporaryDirectory
from time import monotonic
from urllib.parse import urlsplit

from .runtime_update_listener import Fixture, IDLE, STATUS, listener


@contextmanager
def pending(server, url):
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=8)) as browser:
        browser.request("GET", STATUS)
        socket, _ = server.get_request()
        with socket:
            socket.settimeout(2)
            with socket.makefile("rb") as stream:
                if stream.readline() != b"GET / HTTP/1.1\r\n":
                    raise ValueError("unexpected control request")

                headers = parse_headers(stream)
                if headers.get("Authorization") != f"Bearer {server.token}":
                    raise ValueError("missing authorization")

            socket.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 32\r\n\r\n{")
            yield browser, socket


def healthy(server, url):
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=2)) as browser:
        browser.request("GET", STATUS)
        server.handle_request()
        with browser.getresponse() as response:
            if response.status != 200 or json.load(response) != IDLE:
                raise ValueError("independent status failed")


def closed(socket):
    if socket.recv(1):
        raise ValueError("unexpected data after GET")


def replay(binary):
    with HTTPServer(("127.0.0.1", 0), Fixture) as server, TemporaryDirectory() as temp:
        server.token = secrets.token_hex(32)
        server.calls = []
        server.socket.settimeout(2)
        with listener(binary, Path(temp), server, True) as (url, _):
            with pending(server, url) as (browser, upstream):
                healthy(server, url)
                if select([upstream], [], [], 0)[0]:
                    raise ValueError("pending read ended before disconnect")

                start = monotonic()
                browser.close()
                closed(upstream)
                cancelled = monotonic() - start

            start = monotonic()
            with pending(server, url) as (browser, upstream):
                with browser.getresponse() as response:
                    if (
                        response.status != 503
                        or response.headers.get("Cache-Control") != "no-store"
                    ):
                        raise ValueError("incorrect timeout response")
                    body = json.load(response)
                    if not body.get("error") or server.token in str(body):
                        raise ValueError("unsafe timeout error")

                closed(upstream)
                elapsed = monotonic() - start
                if not 4.5 <= elapsed <= 7:
                    raise ValueError("unexpected status deadline")

            healthy(server, url)
            if server.calls != ["/", "/"] or select([server], [], [], 0.2)[0]:
                raise ValueError("unexpected retry")

            print(f"disconnect {cancelled:.4f}s, deadline {elapsed:.4f}s")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    replay(parser.parse_args().binary.resolve())
