"""Isolate a command read before versus after two turns on one proxy build."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter_ns

from .runtime_api import running
from .runtime_bench import summarize
from .runtime_citation_answer import answer, follow_up
from .runtime_citation_bench import processes, usage
from .runtime_citation_first import LEARNING_STEPS, observe_finding, setup_times
from .runtime_citations import fixture
from .runtime_command_bench import commands, verify
from .runtime_commands import built_commands
from .runtime_session_cases import stack_parser
from .runtime_startup import check_ports


def trial(launcher, root, home, expected, late, populated):
    fixture(home)
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    check_finding = observe_finding(home) if populated else None
    preload = (
        Path(__file__).with_name("runtime_citation_watch.mjs") if populated else None
    )

    start = perf_counter_ns()
    with running(launcher, root, home, delay_ms=0, preload=preload) as url:
        opened = perf_counter_ns()
        if not late and commands(url) != expected:
            raise ValueError("unexpected initial command catalog")

        observed = {}
        if check_finding:
            observed["watch_before_submit"] = (home / "citation-watch").exists()

        submitted, first, saved = answer(url, home)
        repeat = follow_up(url, home)
        if late and commands(url) != expected:
            raise ValueError("unexpected deferred command catalog")

        if check_finding:
            check_finding()

        check_ports(url, launcher, web_owner="codeberg-d")
        children = processes(launcher)
        verify(children, False)
        costs = [
            dict(name=name, cpu_ms=round(cpu * 1000), rss_bytes=rss)
            for name, cpu, rss in usage(children)
        ]

    times = dict(
        handoff=opened - start,
        submit_text=first - submitted,
        submit_saved=saved - submitted,
        launch_text=first - start,
        launch_saved=saved - start,
        **repeat,
    )
    return dict(
        ms={k: round(v / 1e6, 2) for k, v in times.items()}, processes=costs, **observed
    )


def compare(args):
    launcher = args.launcher.resolve()
    root = args.root.resolve()
    expected = built_commands(root)
    rows = []
    for pair in range(5):
        for build in ("AB" if pair % 2 == 0 else "BA"):
            late = args.defer and build == "B"
            with TemporaryDirectory() as name:
                sample = trial(
                    launcher, root, Path(name), expected, late, args.populated
                )
                if args.trace_learning:
                    timing = Path(name) / "learning-timing.jsonl"
                    sample["steps"] = setup_times(timing, LEARNING_STEPS)

            rows.append(dict(build=build, pair=pair, deferred=late, **sample))

    return dict(control=not args.defer, samples=rows, summary=summarize(rows))


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--trace-learning", action="store_true")
    parser.add_argument("--populated", action="store_true")
    parser.add_argument("--defer", action="store_true")
    print(json.dumps(compare(parser.parse_args()), indent=2))
