"""Check that reports wait for shared appends and retain failure accounting."""

import csv
from concurrent.futures import ThreadPoolExecutor
from io import StringIO
from pathlib import Path
from time import sleep

from .runtime_admission import submit
from .runtime_api import events, read, request, running, submission
from .runtime_browse import OTHER, prepare
from .runtime_projects import selected
from .runtime_session_cases import run_cases
from .runtime_session_cleanup import CLEANUP, POLICY
from .runtime_startup import check_ports
from .runtime_usage import ROUTE


def answer(url, name):
    with submit(url, submission(name, "chunk")) as response:
        list(events(response))


def pending(url, home):
    gate = home / "hold-usage"
    gate.touch()
    with ThreadPoolExecutor(max_workers=2) as pool:
        chat = pool.submit(answer, url, "initial")
        try:
            for _ in range(400):
                if (home / "waiting").exists():
                    break
                sleep(0.01)
            else:
                raise TimeoutError("usage append never reached")

            report = pool.submit(read, url, ROUTE, headers=selected(OTHER))
            sleep(0.2)
            if report.done():
                raise ValueError("report returned during a pending append")
        finally:
            gate.unlink()

        chat.result()
        if report.result()["totals"]["requests"] != 1:
            raise ValueError("cross-project read missed the pending append")


def replay(launcher, root, home, storage, owner):
    prepare(home, 1, 1)
    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        check_ports(url, launcher, web_owner=owner)
        read(url, ROUTE, headers=selected(OTHER))
        pending(url, home)

        answer(url, "second")
        saved = read(url, ROUTE)
        if saved["failedWrites"] != 1 or saved["totals"]["requests"] != 3:
            raise ValueError("expected one failed write and three durable calls")

        cleanup = read(url, CLEANUP, method="POST", body=POLICY)
        if cleanup["deleted"] != 1 or read(url, ROUTE) != saved:
            raise ValueError("cleanup changed spend or failed to remove the old chat")

        with request(url, ROUTE + "?format=csv") as response:
            lines = list(csv.reader(StringIO(response.read().decode())))
            if len(lines) != 4:
                raise ValueError("export does not reflect durable calls")

    with running(launcher, root, home) as url:
        if read(url, ROUTE) != dict(saved, failedWrites=0):
            raise ValueError("restart changed spend or retained a process failure")


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
