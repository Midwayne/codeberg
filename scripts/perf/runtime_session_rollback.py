"""Check a tagged JSON reader against copies of edited synthetic chat stores."""

import argparse
import json
import os
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import running
from .runtime_fixture import ROOT
from .runtime_matrix import convert_store
from .runtime_session_mutations import exercise, prepare_store


def legacy_read(reader, home, store):
    script = Path(__file__).with_name("runtime_legacy_store.mjs")
    output = subprocess.check_output(
        ["node", script, reader, store],
        env={"PATH": os.environ["PATH"], "HOME": str(home)},
        timeout=30,
    )
    return json.loads(output)


def contents(store):
    return {
        path.relative_to(store): path.read_bytes()
        for path in store.rglob("*")
        if path.is_file()
    }


def replay(launcher, root, reader, home, storage):
    store = prepare_store(root, home, storage)
    with running(launcher, root, home) as url:
        record, _, rows = exercise(url)

    before = contents(store)
    copied = shutil.copytree(store, home / "copied")
    expected = {"chat": record, "branch": None, "rows": rows}
    if storage == "sqlite":
        exported = home / "exported"
        convert_store(root, home, "json", copied, exported)
        copied = exported

    if legacy_read(reader, home, copied) != expected:
        raise ValueError(f"tagged reader could not reopen {storage} copy")

    if contents(store) != before:
        raise ValueError("source chat store changed during rollback")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--reader", type=Path, required=True)
    args = parser.parse_args()

    for storage in ("json", "sqlite"):
        with TemporaryDirectory() as directory:
            replay(
                args.launcher.resolve(),
                args.root.resolve(),
                args.reader.resolve(),
                Path(directory),
                storage,
            )
        print(storage, "edited chat reopened in tagged JSON reader")


if __name__ == "__main__":
    main()
