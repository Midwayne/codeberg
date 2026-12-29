"""Reopen a recovered legacy chat on the previous stack and preserve its edit."""

from functools import partial
from pathlib import Path

from .runtime_api import read, running
from .runtime_fixture import message
from .runtime_matrix import sqlite_store
from .runtime_pages import ITEM
from .runtime_recovery_compare import PENDING, observe
from .runtime_row_recovery import first_list, interrupted
from .runtime_session_cases import run_matrix, stack_parser


def replay(launcher, root, home, storage, owner, previous):
    store = interrupted(home)
    if storage == "sqlite":
        sqlite_store(root, home, store)

    reads, record, _ = observe(launcher, root, home, owner)
    if reads != PENDING or record["messages"] != [message(i) for i in range(3)]:
        raise ValueError("initial recovery failed")

    config = home / "config"
    original = config.read_bytes()
    config.write_text("CODEBERG_WEB_RUNTIME=node\n")
    binary, checkout = previous
    edit = {"pinned": not record["pinned"]}
    with running(binary, checkout, home) as url:
        first_list(url)
        if read(url, ITEM) != record:
            raise ValueError("previous reader changed the recovered record")

        read(url, ITEM, method="PATCH", body=edit)

    config.write_bytes(original)
    _, current, _ = observe(launcher, root, home, owner)
    if current != record | edit:
        raise ValueError("rollback edit lost or transcript and timestamps changed")


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--previous", type=Path, nargs=2, required=True)
    args = parser.parse_args()
    previous = tuple(path.resolve() for path in args.previous)
    run_matrix(args, partial(replay, previous=previous))
