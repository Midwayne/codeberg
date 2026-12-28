"""Recreate sidebar rows from isolated JSON and explicitly converted SQLite homes."""

import argparse
import json
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, running
from .runtime_fixture import ROOT, fixture
from .runtime_matrix import sqlite_store


def records(store):
    base = json.loads((store / "seed.json").read_text())
    for key, fields in [
        ("seed", {"updatedAt": 7, "readAt": 5, "respondedAt": 5}),
        ("z", {"updatedAt": 9, "pinned": True, "respondedAt": 8, "readAt": 7}),
        ("aa", {"updatedAt": 9, "archived": True, "parentId": "seed"}),
        ("B", {"updatedAt": 9, "respondedAt": 8}),
        ("chat-2", {"updatedAt": 6, "readAt": 9, "respondedAt": 8}),
    ]:
        item = base | {"id": key, "title": f"Résumé {key}"} | fields
        if key == "aa":
            item["messages"] = []
        (store / f"{key}.json").write_text(json.dumps(item))


def capture(binary, root, home, storage, reader):
    def compare():
        if reader is None:
            return None
        result = subprocess.check_output([reader, storage, store], timeout=30)
        return json.loads(result)

    store = fixture(home, 1, 5).parent
    records(store)
    if storage == "sqlite":
        sqlite_store(root, home, store)
    else:
        (store / "broken.json").write_text("{")
        sidecars = store / ".meta"
        sidecars.mkdir()
        (sidecars / "z.json").write_text(
            '{"version":"stale","meta":{"id":"z","title":"obsolete"}}'
        )
        (sidecars / "aa.json").write_text("{")

    before = compare()
    with running(binary, root, home) as url:
        rows = read(url, "/api/sessions")
        if read(url, "/api/sessions") != rows:
            raise ValueError("warm rows differ")

    with running(binary, root, home) as url:
        if read(url, "/api/sessions") != rows:
            raise ValueError("restart changed rows")

    if reader and (before != rows or compare() != rows):
        raise ValueError(f"{storage} reader differs from Node")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--reader", type=Path)
    args = parser.parse_args()

    results = []
    for storage in ("json", "sqlite"):
        with TemporaryDirectory() as home:
            results.append(
                capture(
                    args.launcher.resolve(),
                    args.root.resolve(),
                    Path(home),
                    storage,
                    args.reader,
                )
            )
    if results[0] != results[1] or len(results[0]) != 5:
        raise ValueError("sidebar rows diverged across stores")

    print(json.dumps(results[0], indent=2, ensure_ascii=False))


if __name__ == "__main__":
    main()
