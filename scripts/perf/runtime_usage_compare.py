"""Compare offline Rust reports with the live Node accounting owner."""

import json
import os
import subprocess

from .runtime_session_cases import run_cases
from .runtime_session_rollback import contents
from .runtime_usage import WINDOW, replay


def check_locales(reader, directory, reports):
    records = reports["all", 1]["records"] + reports["all", 2]["records"]
    names = list(dict.fromkeys(record["model"] for record in records))
    sort = "JSON.stringify(JSON.parse(process.argv[1]).sort(new Intl.Collator(process.argv[2]).compare))"

    for locale in ("en-US", "sv-SE", "de-DE", "tr-TR"):
        ordered = subprocess.check_output(
            ["node", "-p", sort, json.dumps(names), locale], timeout=10
        )
        report = offline(reader, directory, "all", 1, locale)
        if [entry["model"] for entry in report["models"]] != json.loads(ordered):
            raise ValueError(f"model order mismatch for {locale}")


def offline(reader, directory, kind, page, locale):
    args = [reader, directory, WINDOW["start"], WINDOW["end"], kind, str(page), locale]
    return json.loads(subprocess.check_output(args, timeout=10))


def compare(launcher, root, home, storage, owner):
    expected = replay(launcher, root, home, storage, owner)
    reader = root / "target/release/examples/usage_compare"
    directory = home / "usage"
    before = contents(directory)

    # Resolve the same default locale as the packaged agent's isolated environment.
    locale = subprocess.check_output(
        ["node", "-p", "Intl.Collator().resolvedOptions().locale"],
        env={"PATH": os.environ["PATH"], "HOME": str(home)},
        text=True,
        timeout=10,
    ).strip()

    for (kind, page), report in expected.items():
        actual = offline(reader, directory, kind, page, locale)

        # The process-local write counter is not stored in the ledger.
        if actual != {
            key: value for key, value in report.items() if key != "failedWrites"
        }:
            raise ValueError(f"usage mismatch for {kind}, page {page}")

    check_locales(reader, directory, expected)

    if contents(directory) != before:
        raise ValueError("offline comparison changed the ledger")


if __name__ == "__main__":
    run_cases(__doc__, compare, stores=("json",))
