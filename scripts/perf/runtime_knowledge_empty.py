"""Count Git subprocesses on fresh project startup through the first answer."""

import argparse
import json
import shlex
import shutil
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_bench import summarize
from .runtime_citation_first import trial
from .runtime_citation_stack import opt_in
from .runtime_fixture import PROJECT


def count_git(home):
    real = shutil.which("git")
    if real is None:
        raise RuntimeError("git is required")

    wrapper = home / "git"
    wrapper.write_text(f"""#!/bin/sh
if [ "$1" = rev-parse ]; then
  printf x >> "$HOME/version-count"
fi
exec {shlex.quote(real)} "$@"
""")
    wrapper.chmod(0o700)


def seed_reference(home):
    directory = home / "projects" / PROJECT / "learning" / "knowledge" / "flows"
    directory.mkdir(parents=True)
    timestamp = "2025-01-01T00:00:00Z"
    artifact = dict(
        id="fixture",
        title="Sample",
        category="flows",
        slug="sample",
        created_at=timestamp,
        updated_at=timestamp,
        last_verified_at=timestamp,
        repositories=["sample"],
        source_refs=[dict(repo=str(home / "sample"), path="lib.rs")],
        source_interactions=[],
        source_commits={},
        confidence="high",
        status="active",
    )
    (directory / "sample.md").write_text(
        f"---\n{json.dumps(artifact)}\n---\n\nSample.\n"
    )


def sample(launcher, root, build, pair, populated):
    with TemporaryDirectory() as tmp:
        home = Path(tmp)
        if populated:
            seed_reference(home)

        count_git(home)
        ms = trial(launcher, root, home, "private")
        record = home / "version-count"
        count = record.stat().st_size

    return dict(pair=pair, build=build, ms=ms, calls={"rev_parse": count})


def compare(launcher, roots, populated):
    rows = []
    for pair in range(5):
        for build in ("AB" if pair % 2 == 0 else "BA"):
            rows.append(sample(launcher, roots[build], build, pair, populated))

    return dict(samples=rows, ms=summarize(rows), calls=summarize(rows, "calls"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--a", type=Path, required=True)
    parser.add_argument("--b", type=Path, required=True)
    parser.add_argument("--populated", action="store_true")
    args = parser.parse_args()

    with TemporaryDirectory() as first, TemporaryDirectory() as second:
        roots = {"A": Path(first), "B": Path(second)}
        opt_in(args.a.resolve(), roots["A"])
        opt_in(args.b.resolve(), roots["B"])
        print(
            json.dumps(
                compare(args.launcher.resolve(), roots, args.populated), indent=2
            )
        )
