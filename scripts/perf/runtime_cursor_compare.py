"""Compare isolated Rust journal reads with recovered browser cursor responses."""

import json
import subprocess

from .runtime_admission import submit
from .runtime_api import events, running
from .runtime_contract import run_id
from .runtime_matrix import sqlite_store
from .runtime_row_recovery import interrupted
from .runtime_run_payload import DIGEST, PAYLOAD, seed_journal, verify
from .runtime_session_cases import run_cases
from .runtime_session_rollback import contents
from .runtime_startup import check_ports


def compare(reader, store, after, expected=None, *, chat="seed", run="run"):
    result = subprocess.run(
        [reader, store, chat, run, str(after)],
        capture_output=True,
        timeout=10,
    )

    if expected is None:
        if result.returncode != 1 or result.stdout:
            raise ValueError("expected the reader to decline without emitting chunks")
    elif result.returncode or json.loads(result.stdout) != expected:
        raise ValueError(f"Rust replay diverged at cursor {after}")


def replay(launcher, root, home, storage, owner):
    reader = root / "target/release/examples/run_compare"
    store = interrupted(home)
    if storage == "sqlite":
        sqlite_store(root, home, store)

    directory = store / ".runs" / "seed" / "run"
    seed_journal(root, directory)
    (directory / ".outputs" / DIGEST).write_bytes(PAYLOAD.encode())

    pending = contents(directory)
    compare(reader, store, 0)
    if contents(directory) != pending:
        raise ValueError("reader modified the pending journal")

    with running(launcher, root, home, delay_ms=2) as url:
        check_ports(url, launcher, web_owner=owner)
        expected = verify(url)

        with submit(url) as response:
            identifier = run_id(response)
            recorded = list(events(response))

    boundary = next(
        i
        for i, event in enumerate(recorded)
        if event["type"] == "tool-output-available"
    )
    for offset in (0, boundary, boundary + 1, len(recorded)):
        compare(reader, store, offset, recorded[offset:], chat="race", run=identifier)

    settled = contents(directory)
    for after in range(len(expected) + 1):
        compare(reader, store, after, expected[after:])
    compare(reader, store, len(expected) + 1)
    if contents(directory) != settled:
        raise ValueError("reader modified the settled journal")

    output = directory / ".outputs" / DIGEST
    output.write_text("{}")
    compare(reader, store, len(expected))
    compare(reader, store, 0)
    if output.read_text() != "{}":
        raise ValueError("reader changed the damaged output")


if __name__ == "__main__":
    run_cases(__doc__, replay)
