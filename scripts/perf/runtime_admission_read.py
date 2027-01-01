"""Reconnect during admission on stopped-store fixtures with scripted answers."""

import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_admission import RUN, submit
from .runtime_api import events, request, running
from .runtime_contract import run_id
from .runtime_fixture import fixture
from .runtime_matrix import sqlite_store
from .runtime_session_cases import run_cases, until
from .runtime_startup import check_ports

STREAM = "/api/chat/race/stream?requestId=first"


def attempt(url, home, fail):
    hold = home / "hold-checkpoint"
    hold.touch()
    if fail:
        (home / "fail-checkpoint").touch()

    with ThreadPoolExecutor(max_workers=3) as pool:
        submission = pool.submit(submit, url, status=500 if fail else 200)
        try:
            until((home / "saving-checkpoint").exists)
            status = pool.submit(request, url, RUN, status=404 if fail else 200)
            stream = pool.submit(request, url, STREAM, status=204 if fail else 200)
            for action in ("run", "stream"):
                until((home / f"{action}-arrived").exists)
        finally:
            hold.unlink()

        with (
            submission.result() as original,
            status.result() as info,
            stream.result() as reader,
        ):
            if fail:
                if reader.read():
                    raise ValueError("discarded run emitted data")
                return

            identifier = run_id(original)
            if json.load(info)["id"] != identifier:
                raise ValueError("status returned a different run")
            expected = list(events(original))
            if run_id(reader) != identifier or list(events(reader)) != expected:
                raise ValueError("reconnect missed the admitted stream")
            if not expected or expected[-1]["type"] != "finish":
                raise ValueError("admitted stream did not finish")


def replay(launcher, root, home, storage, owner):
    for fail in (True, False):
        with TemporaryDirectory(dir=home) as name:
            case = Path(name)
            (case / "config").write_bytes((home / "config").read_bytes())
            store = fixture(case).parent
            if storage == "sqlite":
                sqlite_store(root, case, store)

            preload = Path(__file__).with_suffix(".mjs")
            with running(launcher, root, case, preload=preload) as url:
                check_ports(url, launcher, web_owner=owner)
                attempt(url, case, fail)

                if fail:
                    with submit(url) as retry:
                        if list(events(retry))[-1]["type"] != "finish":
                            raise ValueError("failed admission blocked a retry")


if __name__ == "__main__":
    run_cases(__doc__, replay)
