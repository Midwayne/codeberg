"""Compare full file citation responses with an isolated Rust reader."""

import json
import subprocess

from .runtime_citations import replay
from .runtime_session_cases import run_cases
from .runtime_session_rollback import contents


def snapshot(home):
    return (
        (home / "projects.json").read_bytes(),
        contents(home / "sample"),
        contents(home / "other"),
    )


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
    before = snapshot(home)

    for project, path, line, response in observed:
        for args, env in (
            ([], {"CODEBERG_ROOTS": roots[project]}),
            (["--project", home, project], {}),
        ):
            actual = subprocess.check_output(
                [reader, *args, path, str(line)], env=env, timeout=15
            )
            if json.loads(actual) != response:
                mode = "registry" if args else "keyed roots"
                raise ValueError(f"{mode} mismatch at {path} line {line}")

    if before != snapshot(home):
        raise ValueError("source comparison changed fixture files")


if __name__ == "__main__":
    run_cases(__doc__, compare, stores=("json",))
