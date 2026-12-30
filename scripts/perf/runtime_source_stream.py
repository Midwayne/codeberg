"""Disconnect a citation request while the daemon is reading a fixture FIFO."""

import errno
import json
import os
from contextlib import closing, contextmanager
from http.client import HTTPConnection
from time import monotonic, sleep
from urllib.parse import urlsplit

from .runtime_api import running
from .runtime_citations import OUTER, citation, fixture
from .runtime_fixture import PROJECT
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports


@contextmanager
def writer(path):
    deadline = monotonic() + 5
    while True:
        try:
            descriptor = os.open(path, os.O_WRONLY | os.O_NONBLOCK)
            break
        except OSError as error:
            if error.errno != errno.ENXIO or monotonic() >= deadline:
                raise
            sleep(0.01)

    with os.fdopen(descriptor, "wb", buffering=0) as stream:
        yield stream


@contextmanager
def pending(url, path):
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=5)) as client:
        client.request(
            "GET",
            "/api/source?path=sample/stream.txt",
            headers={"X-Codeberg-Project": PROJECT},
        )
        with writer(path) as stream:
            yield client, stream


def control(url, path):
    with pending(url, path) as (client, stream):
        stream.write(b"first\n")
        stream.write(b"next\n")
        stream.close()

        with client.getresponse() as response:
            if (
                response.status != 200
                or json.load(response)["content"] != "first\nnext\n"
            ):
                raise ValueError("citation did not consume the fixture")


def disconnect(url, path):
    with pending(url, path) as (client, stream):
        stream.write(b"first\n")
        client.close()

        # A blocking read already in progress may need one more chunk.
        deadline = monotonic() + 3
        while monotonic() < deadline:
            try:
                stream.write(b"next\n")
            except BrokenPipeError:
                return
            sleep(0.02)

        raise RuntimeError("source read continued after disconnect")


def replay(launcher, root, home, storage, owner):
    fixture(home)

    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        path = home / "sample" / "stream.txt"
        os.mkfifo(path)
        control(url, path)
        disconnect(url, path)
        if citation(url, "sample/lib.rs", 1)["content"] != OUTER:
            raise ValueError("follow-up citation failed")


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
