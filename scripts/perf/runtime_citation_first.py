"""Measure one citation and the first saved demo answer after URL handoff."""

import json
import math
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter_ns

from .runtime_api import request, running
from .runtime_citation_answer import answer, follow_up
from .runtime_bench import summarize
from .runtime_citation_stack import opt_in
from .runtime_citation_admission import SOURCE
from .runtime_citations import OUTER, expected, fixture, seed_reference
from .runtime_session_cases import stack_parser
from .runtime_startup import check_ports


def first_source(url, owner):
    headers = {"X-Citation-Trial": "fixture"}
    with request(url, "/api/source?" + SOURCE, headers=headers) as response:
        marker = response.getheader("X-Citation-Probe")
        if marker != ("typescript" if owner == "simple" else None):
            raise ValueError("unexpected TypeScript trial marker")

        return json.load(response)


LEARNING_STEPS = {
    "settings",
    "layout",
    "queue",
    "jobs",
    "refresh_scan",
    "dreaming_schedule",
    "portable_schedule",
    "evaluation_refresh",
    "outage_recovery",
    "codebase_study",
    "withdraw",
    "worker",
    "watcher",
}


def setup_times(path, required):
    phases = json.loads(path.read_text())
    if set(phases) != required:
        raise ValueError("missing or unexpected setup phase")
    if not all(
        type(ms) in (float, int) and math.isfinite(ms) and ms >= 0
        for ms in phases.values()
    ):
        raise ValueError("invalid setup duration")
    return {name: round(ms, 2) for name, ms in phases.items()}


def observe_finding(home):
    directory = home / "sample" / "cited"
    directory.mkdir()
    (directory / "lib.rs").write_text(OUTER)
    record = seed_reference(home, "cited/lib.rs")
    original = record.read_bytes()

    def verify():
        marker = home / "citation-watch"
        if not marker.exists() or marker.read_text().splitlines() != ["open"]:
            raise ValueError("expected one live watch for the cited directory")
        if record.read_bytes() != original:
            raise ValueError("saved finding changed during replay")

    return verify


def trial(launcher, root, home, owner, *, trace=False, warm=False, populated=False):
    fixture(home)
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    verify = observe_finding(home) if populated else None
    observer = Path(__file__).with_name(
        "runtime_citation_watch.mjs" if populated else "runtime_citation_bench.mjs"
    )

    launch = perf_counter_ns()
    with running(launcher, root, home, preload=observer, delay_ms=0) as url:
        start = perf_counter_ns()
        source = first_source(url, owner)
        complete = perf_counter_ns()

        if source != expected("sample", "lib.rs", OUTER, 2):
            raise ValueError("first source body changed")
        if not (home / "citation-observer").exists():
            raise ValueError("agent observer did not start")
        if (home / "citation-fallback").exists() == (owner == "private"):
            raise ValueError("unexpected first citation owner")

        profile = home / "project-timing.jsonl"
        if trace and profile.exists() != (owner == "proxy"):
            raise ValueError("project setup occurred in the wrong request")

        submitted, first, saved = answer(url, home)
        repeat = follow_up(url, home) if warm else {}
        if verify:
            verify()

        check_ports(url, launcher, web_owner="codeberg-d")

    timings = dict(
        handoff=start - launch,
        citation=complete - start,
        submit_text=first - submitted,
        launch_text=first - launch,
        submit_saved=saved - submitted,
        **repeat,
    )
    result = {name: round(ns / 1e6, 2) for name, ns in timings.items()}
    if trace:
        result.update(setup_times(profile, {"construct", "runs", "learning"}))

    if trace == "learning":
        steps = setup_times(home / "learning-timing.jsonl", LEARNING_STEPS)
        if sum(steps.values()) > result["learning"] + 0.1:
            raise ValueError("learning intervals exceed project measurement")
        result.update(steps)

    return result


def compare(launcher, root, candidate, variant, *, trace, warm, populated):
    rows = []
    for pair in range(5):
        for build in ("AB" if pair % 2 == 0 else "BA"):
            owner = variant if build == "B" else "proxy"
            with TemporaryDirectory() as tmp:
                ms = trial(
                    launcher,
                    candidate if build == "B" else root,
                    Path(tmp),
                    owner,
                    trace=trace,
                    warm=warm,
                    populated=populated,
                )
            rows.append(dict(build=build, pair=pair, ms=ms))

    return dict(
        control=variant == "proxy",
        variant=variant,
        populated=populated,
        trace=trace,
        samples=rows,
        summary=summarize(rows),
    )


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--control", action="store_true")
    mode.add_argument("--simple-root", type=Path)
    trace = parser.add_mutually_exclusive_group()
    trace.add_argument(
        "--trace", action="store_true", help="require an instrumented agent"
    )
    trace.add_argument(
        "--trace-learning", dest="trace", action="store_const", const="learning"
    )
    parser.add_argument(
        "--warm", action="store_true", help="verify a second turn in the same chat"
    )
    parser.add_argument(
        "--populated",
        action="store_true",
        help="require a live watch for a saved finding",
    )
    args = parser.parse_args()

    with TemporaryDirectory() as package:
        root = args.root.resolve()
        if args.control:
            candidate, variant = root, "proxy"
        elif args.simple_root:
            candidate, variant = args.simple_root.resolve(), "simple"
        else:
            candidate, variant = Path(package), "private"
            opt_in(root, candidate)

        result = compare(
            args.launcher.resolve(),
            root,
            candidate,
            variant,
            trace=args.trace,
            warm=args.warm,
            populated=args.populated,
        )
        print(json.dumps(result, indent=2))
