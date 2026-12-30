"""Compare the Rust proxy with a fixture-only registry build on Linux."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter_ns
from urllib.parse import urlencode

import psutil

from .runtime_api import request, running
from .runtime_bench import summarize
from .runtime_citation_stack import opt_in
from .runtime_citations import fixture, workload
from .runtime_projects import selected
from .runtime_startup import check_ports


def replay(url, queries, owner):
    size = 0
    for project, path, line, result in queries:
        route = "/api/source?" + urlencode({"path": path, "line": line})
        headers = selected(project) | {"X-Citation-Trial": "fixture"}
        with request(url, route, headers=headers) as response:
            marker = response.headers.get("x-citation-probe")
            if marker != owner:
                raise ValueError("unexpected citation owner")
            body = response.read()

        if json.loads(body) != result:
            raise ValueError("citation changed during measurement")
        size += len(body)

    return size


def processes(launcher):
    (parent,) = [p for p in psutil.Process().children() if p.exe() == str(launcher)]
    return [parent, *parent.children(recursive=True)]


def usage(children):
    result = []
    for process in children:
        cpu = process.cpu_times()
        result.append(
            (process.name(), cpu.system + cpu.user, process.memory_info().rss)
        )
    return result


def sample(launcher, root, home, build, pair, owner, rounds):
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    queries = list(workload(fixture(home)))
    private = owner == "private"
    preload = Path(__file__).with_suffix(".mjs") if private else None
    marker = None if private else owner

    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner="codeberg-d")
        replay(url, queries, marker)
        children = processes(launcher)
        before = usage(children)

        start = perf_counter_ns()
        size = sum(replay(url, queries, marker) for _ in range(rounds))
        elapsed = (perf_counter_ns() - start) / 1e6

        after = usage(children)
        if set(children) != set(processes(launcher)):
            raise ValueError("process list changed during replay")

    if private:
        if not (home / "citation-observer").exists():
            raise ValueError("missing private agent observer")
        if (home / "citation-fallback").exists():
            raise ValueError("Node performed a file read in the private trial")

    costs = [
        dict(name=name, cpu_ms=round((cpu - old[1]) * 1000), rss_bytes=rss)
        for old, (name, cpu, rss) in zip(before, after, strict=True)
    ]
    return dict(
        pair=pair,
        build=build,
        ms={"batch": round(elapsed, 2)},
        requests=len(queries) * rounds,
        response_bytes=size,
        processes=costs,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--a", type=Path, required=True)
    target = parser.add_mutually_exclusive_group(required=True)
    target.add_argument("--b", type=Path)
    target.add_argument("--control", action="store_true")
    parser.add_argument(
        "--simple", action="store_true", help="require the TypeScript probe on A"
    )
    parser.add_argument(
        "--private", action="store_true", help="use the integrated private reader on B"
    )
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("provide at least one round")

    if args.private and args.control:
        parser.error("--private requires --b")

    baseline = "typescript" if args.simple else None
    owners = {"A": baseline, "B": baseline if args.control else "registry"}
    roots = {"A": args.a.resolve(), "B": (args.b or args.a).resolve()}

    with TemporaryDirectory() as package:
        if args.private:
            owners["B"] = "private"
            opt_in(roots["B"], Path(package))
            roots["B"] = Path(package)

        compare(args, roots, owners)


def compare(args, roots, owners):
    rows = []
    for pair in range(5):
        for build in ("AB" if pair % 2 == 0 else "BA"):
            with TemporaryDirectory() as directory:
                rows.append(
                    sample(
                        args.launcher.resolve(),
                        roots[build],
                        Path(directory),
                        build,
                        pair,
                        owners[build],
                        args.rounds,
                    )
                )

    print(
        json.dumps(
            dict(
                control=args.control,
                owners=owners,
                samples=rows,
                summary=summarize(rows),
            ),
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
