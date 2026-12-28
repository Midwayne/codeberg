"""Launch a session replay once per store and listener in isolated homes."""

import argparse
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_fixture import ROOT


def run_cases(description, replay, stores=("json", "sqlite")):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    for storage in stores:
        for listener, owner in (("node", "node"), ("rust", "codeberg-d")):
            with TemporaryDirectory() as temp:
                home = Path(temp)
                (home / "config").write_text(f"CODEBERG_WEB_RUNTIME={listener}\n")
                result = replay(
                    args.launcher.resolve(), args.root.resolve(), home, storage, owner
                )

            print(storage, listener, result or "passed")
