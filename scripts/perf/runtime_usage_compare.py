"""Compare offline Rust reports with the live Node accounting owner."""

import json
import subprocess

from .runtime_session_cases import run_cases
from .runtime_session_rollback import contents
from .runtime_usage import WINDOW, replay


def compare(launcher, root, home, storage, owner):
    expected = replay(launcher, root, home, storage, owner)
    reader = root / "target/release/examples/usage_compare"
    directory = home / "usage"
    before = contents(directory)

    for (kind, page), report in expected.items():
        args = [reader, directory, WINDOW["start"], WINDOW["end"], kind, str(page)]
        actual = json.loads(subprocess.check_output(args, timeout=10))
        # The process-local write counter is not stored in the ledger.
        if actual != {
            key: value for key, value in report.items() if key != "failedWrites"
        }:
            raise ValueError(f"usage mismatch for {kind}, page {page}")

    if contents(directory) != before:
        raise ValueError("offline comparison changed the ledger")


if __name__ == "__main__":
    run_cases(__doc__, compare, stores=("json",))
