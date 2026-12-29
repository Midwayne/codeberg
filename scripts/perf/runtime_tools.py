"""Verify the tool settings page observes managed search without changing it."""

import json
from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from urllib.parse import urlsplit

from .runtime_api import read, request, running
from .runtime_session_cases import run_cases, until
from .runtime_startup import check_ports


def replay(launcher, root, home, storage, owner):
    path = "/api/settings/tools"
    log = home / "search-operations"
    preferences = home / "tool-settings.json"
    preferences.write_text('{"webSearch":true}')
    before = preferences.read_bytes()

    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        check_ports(url, launcher, web_owner=owner)
        with request(
            url, path, headers={"Origin": "https://invalid.example"}, status=403
        ):
            pass

        for _ in range(3):
            settings = read(url, path)
            if settings["status"] != "ready" or settings["provider"] != "managed":
                raise ValueError(settings)

        if preferences.read_bytes() != before:
            raise ValueError("viewing tools rewrote preferences")

        gate = home / "hold-tools"
        gate.touch()
        with closing(HTTPConnection(urlsplit(url).netloc, timeout=10)) as client:
            client.request("GET", path)
            until((home / "reading").exists, 5)

        until((home / "cancelled").exists, 3)
        gate.unlink()

        stopped = read(url, path, method="PUT", body={"webSearch": False})
        if stopped["webSearch"] or stopped["status"] != "disabled":
            raise ValueError(stopped)
        read(url, path)

    operations = [json.loads(line) for line in log.read_text().splitlines()]
    expected = [["PUT", True]] + [["GET", True]] * 4 + [["PUT", False], ["GET", False]]
    if operations != expected:
        raise ValueError(f"unexpected control calls: {operations}")


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
