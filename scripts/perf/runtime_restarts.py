"""Time the first recovered chat open and a restart of the same store."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_bench import summarize
from .runtime_fixture import TITLE, message
from .runtime_matrix import sqlite_store
from .runtime_recovery_compare import PENDING, observe
from .runtime_row_recovery import interrupted
from .runtime_session_cases import stack_parser


def measure(launcher, root, home, storage, listener):
    (home / "config").write_text(f"CODEBERG_WEB_RUNTIME={listener}\n")
    owner = "node" if listener == "node" else "codeberg-d"
    store = interrupted(home)
    if storage == "sqlite":
        sqlite_store(root, home, store)

    reads, recovered, legacy = observe(launcher, root, home, owner)
    if reads != PENDING or recovered["messages"] != [message(i) for i in range(3)]:
        raise ValueError("legacy recovery missed checkpoint or changed transcript")
    if recovered["id"] != "seed" or recovered["title"] != TITLE:
        raise ValueError("wrong recovered chat")

    repeat, current, warm = observe(launcher, root, home, owner)
    expected = PENDING if storage == "sqlite" else []
    if repeat != expected or current != recovered:
        raise ValueError("restart changed checkpoint selection or saved record")

    return {
        "ms": {"legacy": legacy, "warm": warm},
        "reads": {"legacy": len(reads), "warm": len(repeat)},
    }


def samples(launcher, root, storage):
    arms = (("A", "node"), ("B", "rust"))
    for pair in range(5):
        for build, listener in arms if pair % 2 == 0 else reversed(arms):
            with TemporaryDirectory() as temp:
                result = measure(launcher, root, Path(temp), storage, listener)

            yield {"store": storage, "pair": pair, "build": build, **result}


def main():
    args = stack_parser(__doc__).parse_args()
    for storage in ("json", "sqlite"):
        rows = []
        for row in samples(args.launcher.resolve(), args.root.resolve(), storage):
            print(json.dumps(row), flush=True)
            rows.append(row)

        print(json.dumps({"store": storage, "summary": summarize(rows)}), flush=True)


if __name__ == "__main__":
    main()
