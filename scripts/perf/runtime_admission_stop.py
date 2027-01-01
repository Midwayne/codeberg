"""Honor Stop during initial publication on stopped-store fixtures."""

import re
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_admission import RUN, submit
from .runtime_api import events, read, request, running
from .runtime_contract import STREAM, check_headers
from .runtime_fixture import fixture
from .runtime_matrix import sqlite_store
from .runtime_session_cases import run_cases, until
from .runtime_startup import check_ports

STOP = "/api/chat/race/stop"
STREAM_PATH = "/api/chat/race/stream?requestId=first"
STOPPED_STREAM = STREAM | {"x-codeberg-status": "stopped"}
ABORT = [{"type": "abort", "reason": "Stopped by user"}]
PRELOAD = Path(__file__).with_name("runtime_admission_read.mjs")


def stopped_run_id(response):
    check_headers(response.headers, STOPPED_STREAM)
    value = response.headers.get("x-codeberg-run", "")

    if not re.fullmatch("[a-f0-9]{32}", value):
        raise ValueError("invalid run id")

    return value


def stop_request(url):
    return request(url, STOP, method="POST", body={"requestId": "first"}, status=200)


def verify_stopped(url, identifier):
    info = read(url, RUN)

    if (
        info["id"] != identifier
        or info["status"] != "stopped"
        or info["eventCount"] != len(ABORT)
        or info["tools"]
    ):
        raise ValueError(f"unexpected stopped run status: {info}")

    with request(url, STREAM_PATH, status=200) as reader:
        if stopped_run_id(reader) != identifier or list(events(reader)) != ABORT:
            raise ValueError("stream did not replay the recorded abort")

    with submit(url, status=200) as retry:
        if stopped_run_id(retry) != identifier or list(events(retry)) != ABORT:
            raise ValueError("retry did not replay the recorded abort")

    return info


def attempt(url, home, fail):
    hold = home / "hold-checkpoint"
    hold.touch()

    if fail:
        (home / "fail-checkpoint").touch()

    with ThreadPoolExecutor(max_workers=2) as pool:
        submission = pool.submit(submit, url, status=500 if fail else 200)

        try:
            until((home / "saving-checkpoint").exists)
            stopping = pool.submit(stop_request, url)
            until((home / "stop-arrived").exists)
        finally:
            hold.unlink()

        with submission.result() as original, stopping.result():
            if fail:
                with request(url, RUN, status=404):
                    pass
                with submit(url, status=409):
                    pass
                return None

            identifier = stopped_run_id(original)
            recorded = list(events(original))

            if recorded != ABORT:
                raise ValueError(f"stopped admission emitted unexpected events: {recorded}")

            return identifier


def replay(launcher, root, home, storage, owner):
    for fail in (True, False):
        with TemporaryDirectory(dir=home) as name:
            case = Path(name)
            (case / "config").write_bytes((home / "config").read_bytes())
            store = fixture(case).parent

            if storage == "sqlite":
                sqlite_store(root, case, store)

            with running(launcher, root, case, preload=PRELOAD) as url:
                check_ports(url, launcher, web_owner=owner)
                identifier = attempt(url, case, fail)

                if fail:
                    continue

                info = verify_stopped(url, identifier)

            (case / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")
            with running(launcher, root, case, preload=PRELOAD) as url:
                if verify_stopped(url, identifier) != info:
                    raise ValueError("restart changed the stopped run record")


if __name__ == "__main__":
    run_cases(__doc__, replay)
