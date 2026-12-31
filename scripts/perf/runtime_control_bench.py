"""Compare private control owners with alternating launches and scripted chat."""

import json
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter_ns

from .runtime_api import running
from .runtime_bench import summarize
from .runtime_citation_answer import answer
from .runtime_citation_bench import processes, usage
from .runtime_citations import fixture
from .runtime_session_cases import stack_parser
from .runtime_shell import paused_agent
from .runtime_startup import check_ports

READS = 100


@dataclass(frozen=True)
class Probe:
    status: Callable
    verify_owner: Callable
    independent: bool
    reads: int = READS


def batch(launcher, url, selected, expected, probe):
    children = processes(launcher)
    probe.verify_owner(children, selected)
    before = usage(children)
    start = perf_counter_ns()
    for _ in range(probe.reads):
        if probe.status(url) != expected:
            raise ValueError("status changed during replay")

    elapsed = perf_counter_ns() - start
    after = usage(children)
    if set(children) != set(processes(launcher)):
        raise ValueError("process list changed during status reads")

    costs = [
        dict(name=name, cpu_ms=round((cpu - old[1]) * 1000), rss_bytes=rss)
        for old, (name, cpu, rss) in zip(before, after, strict=True)
    ]
    return elapsed, costs


def trial(launcher, root, home, selected, expected, probe):
    fixture(home)
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    start = perf_counter_ns()
    with running(launcher, root, home, delay_ms=0) as url:
        handoff = perf_counter_ns()
        result = probe.status(url)
        opened = perf_counter_ns()
        if expected is not None and result != expected:
            raise ValueError("development status differs across launches")

        submitted, first, saved = answer(url, home)
        check_ports(url, launcher, web_owner="codeberg-d")
        elapsed, costs = batch(launcher, url, selected, result, probe)
        if selected and probe.independent:
            with paused_agent(processes(launcher)[0]):
                if probe.status(url) != result:
                    raise ValueError("status changed while Node was paused")

    timings = dict(
        handoff=handoff - start,
        status=opened - handoff,
        submit_text=first - submitted,
        launch_text=first - start,
        submit_saved=saved - submitted,
        batch=elapsed,
    )
    ms = {key: round(value / 1e6, 2) for key, value in timings.items()}
    return result, dict(ms=ms, processes=costs)


def compare(launcher, root, candidate, probe):
    rows = []
    expected = None
    for pair in range(5):
        for build in ("AB" if pair % 2 == 0 else "BA"):
            selected = build == "B" and candidate is not None
            binary = candidate if selected else launcher
            with TemporaryDirectory() as tmp:
                expected, sample = trial(
                    binary,
                    root,
                    Path(tmp),
                    selected,
                    expected,
                    probe,
                )
            rows.append(dict(build=build, pair=pair, **sample))

    return dict(
        control=candidate is None,
        reads=probe.reads,
        samples=rows,
        summary=summarize(rows),
    )


def benchmark(description, status, verify_owner, *, independent=False, reads=READS):
    parser = stack_parser(description)
    parser.add_argument("--candidate", type=Path)
    args = parser.parse_args()
    other = args.candidate.resolve() if args.candidate else None
    probe = Probe(status, verify_owner, independent, reads)
    result = compare(args.launcher.resolve(), args.root.resolve(), other, probe)
    print(json.dumps(result, indent=2))
