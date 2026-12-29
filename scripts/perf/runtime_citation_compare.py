"""Compare full file citation responses with an isolated Rust reader."""

import json
import subprocess

from .runtime_citations import replay
from .runtime_session_cases import run_cases
from .runtime_session_rollback import contents


def compare(launcher, root, home, storage, owner):
    observed = replay(launcher, root, home, storage, owner)
    catalog = json.loads((home / "projects.json").read_text())
    roots = {
        project["id"]: "\n".join(
            f"{repo['key']}\t{repo['root']}" for repo in project["roots"]
        )
        for project in catalog["projects"]
    }
    reader = root / "target/release/examples/citation_compare"
    before = contents(home / "sample")

    for project, path, line, response in observed:
        actual = subprocess.check_output(
            [reader, path, str(line)],
            env={"CODEBERG_ROOTS": roots[project]},
            timeout=15,
        )
        if json.loads(actual) != response:
            raise ValueError(f"Rust citation mismatch at {path} line {line}")

    if contents(home / "sample") != before:
        raise ValueError("source comparison changed fixture files")


if __name__ == "__main__":
    run_cases(__doc__, compare, stores=("json",))
