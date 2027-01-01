"""Verify a browser disconnect cancels an outstanding citation tool read."""

from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from time import monotonic
from urllib.parse import urlsplit

from .runtime_api import running
from .runtime_citations import OUTER, citation, fixture
from .runtime_fixture import PROJECT
from .runtime_session_cases import run_cases, until
from .runtime_startup import check_ports


def request_source(client):
    client.request(
        "GET", "/api/source?path=sample/lib.rs", headers={"X-Codeberg-Project": PROJECT}
    )


def replay(launcher, root, home, storage, owner):
    fixture(home)
    gate = home / "hold-source"
    gate.touch()
    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        check_ports(url, launcher, web_owner=owner)
        with closing(HTTPConnection(urlsplit(url).netloc, timeout=10)) as client:
            request_source(client)
            until((home / "reading").exists, 5)

        until((home / "cancelled").exists, 3)
        (home / "cancelled").unlink()

        with closing(HTTPConnection(urlsplit(url).netloc, timeout=22)) as client:
            started = monotonic()
            request_source(client)
            with client.getresponse() as response:
                response.read()
                elapsed = monotonic() - started
                if response.status != 504 or not 14 <= elapsed < 20:
                    raise ValueError(
                        f"unexpected timeout {response.status} after {elapsed:.2f}s"
                    )

        until((home / "cancelled").exists, 3)
        gate.unlink()
        if citation(url, "sample/lib.rs", 1)["content"] != OUTER:
            raise ValueError("follow-up citation failed after disconnect")

    return f"timeout after {elapsed:.2f}s"


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
