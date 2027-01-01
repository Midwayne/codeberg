"""Compare Rust offline journal recovery against live Node recovery on identical copies."""

import json
import shutil
import subprocess
from tempfile import TemporaryDirectory

from .runtime_api import events, read, request, running
from .runtime_matrix import sqlite_store
from .runtime_row_recovery import interrupted
from .runtime_run_payload import DIGEST, PAYLOAD, RUN, STREAM, seed_journal
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports


def recover_with_node(launcher, root, home, owner):
    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        info = read(url, RUN)

        with request(url, STREAM + "0") as response:
            recorded = list(events(response))

    return info, recorded


def replay(launcher, root, home, storage, owner):
    binary = root / "target/release/examples/journal_recover_compare"

    with TemporaryDirectory(dir=home) as left_dir, TemporaryDirectory(dir=home) as right_dir:
        node_home = home / left_dir
        rust_home = home / right_dir

        for target in (node_home, rust_home):
            (target / "config").write_bytes((home / "config").read_bytes())

        store = interrupted(node_home)
        if storage == "sqlite":
            sqlite_store(root, node_home, store)

        directory = store / ".runs" / "seed" / "run"
        seed_journal(root, directory)
        (directory / ".outputs" / DIGEST).write_bytes(PAYLOAD.encode())

        rust_store = rust_home / store.relative_to(node_home)
        shutil.copytree(store, rust_store)

        info, node_events = recover_with_node(launcher, root, node_home, owner)

        raw = subprocess.check_output(
            [binary, rust_store, "seed", "run", str(info["finishedAt"])],
            timeout=15,
        )
        rust_result = json.loads(raw)

        if not rust_result["modified"] or rust_result["status"] != "interrupted":
            raise ValueError(f"unexpected Rust recovery status: {rust_result}")

        if rust_result["chunks"] != node_events:
            raise ValueError("Rust recovered chunks diverged from Node")

        node_lines = [
            json.loads(line)
            for line in (store / ".runs" / "seed" / "run" / "events.jsonl").read_text().splitlines()
        ]
        rust_lines = [
            json.loads(line)
            for line in (rust_store / ".runs" / "seed" / "run" / "events.jsonl").read_text().splitlines()
        ]

        if rust_lines != node_lines:
            raise ValueError("Rust recovered events.jsonl entries diverged from Node")

        repeat = json.loads(
            subprocess.check_output(
                [binary, rust_store, "seed", "run", str(info["finishedAt"] + 1)],
                timeout=15,
            )
        )
        if repeat["modified"] or repeat["chunks"] != node_events:
            raise ValueError("second Rust recovery modified an already-settled journal")


if __name__ == "__main__":
    run_cases(__doc__, replay)
