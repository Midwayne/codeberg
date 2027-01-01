"""Replay a missing primary chat with a surviving journal in disposable homes."""

from http.client import RemoteDisconnected
from pathlib import Path

from .runtime_api import read, request, running
from .runtime_browse import OTHER
from .runtime_faults import inject
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM
from .runtime_projects import selected
from .runtime_row_recovery import first_list, interrupted
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports

SIBLING = "/api/sessions/sibling"


def verify_absent(url, other, sibling):
    if [row["id"] for row in read(url, "/api/sessions")] != ["sibling"]:
        raise ValueError("deleted session reappeared in the sidebar")

    with request(url, ITEM, status=404):
        pass
    if read(url, SIBLING) != sibling:
        raise ValueError("deletion changed a neighboring chat")
    if read(url, ITEM, headers=selected(OTHER)) != other:
        raise ValueError("deletion changed another project's chat")


def replay(launcher, root, home, storage, owner):
    store = interrupted(home)
    if storage == "sqlite":
        sqlite_store(root, home, store)

    journal = store / ".runs" / "seed" / "run" / "run.json"
    preload = Path(__file__).with_name("runtime_faults.mjs")

    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        first_list(url)
        other = read(url, ITEM, headers=selected(OTHER))
        read(url, SIBLING, method="PUT", body={"messages": []})
        sibling = read(url, SIBLING)

        with inject(home, "journal-left"):
            try:
                with request(url, ITEM, method="DELETE", status=503):
                    pass
            except RemoteDisconnected:
                pass

    if not journal.is_file():
        raise ValueError("journal did not survive the initial deletion")

    (home / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")
    with running(launcher, root, home) as url:
        verify_absent(url, other, sibling)

        with request(url, ITEM, method="DELETE", status=204):
            pass
        if journal.parent.parent.exists():
            raise ValueError("retry left the journal behind")

    with running(launcher, root, home) as url:
        verify_absent(url, other, sibling)


if __name__ == "__main__":
    run_cases(__doc__, replay)
