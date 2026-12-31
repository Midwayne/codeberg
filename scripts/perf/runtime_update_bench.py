"""Time read-only status on development launchers using disposable Linux homes."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter_ns

from .runtime_api import request, running
from .runtime_bench import summarize
from .runtime_citation_answer import answer
from .runtime_citation_bench import processes, usage
from .runtime_citations import fixture
from .runtime_session_cases import stack_parser
from .runtime_shell import paused_agent
from .runtime_startup import check_ports
from .runtime_update_listener import FLAG, STATUS

READS = 100


def status(url):
    with request(url, STATUS) as response:
        if response.headers.get("Cache-Control") != "no-store":
            raise ValueError("unexpected status caching")
        data = json.load(response)

    if data.get("state") != "unsupported" or data.get("current") != "dev":
        raise ValueError("this trial requires a development launcher")

    return data


def verify_owner(launcher, selected):
    children = processes(launcher)
    (daemon,) = [child for child in children[1:] if child.name() == "codeberg-d"]
    if (FLAG in daemon.cmdline()) != selected:
        raise ValueError("unexpected update owner")
    return children


def batch(launcher, url, selected, expected):
    children = verify_owner(launcher, selected)
    before = usage(children)
    start = perf_counter_ns()
    for _ in range(READS):
        if status(url) != expected:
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


def trial(launcher, root, home, selected, expected):
    fixture(home)
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    start = perf_counter_ns()
    with running(launcher, root, home, delay_ms=0) as url:
        handoff = perf_counter_ns()
        result = status(url)
        opened = perf_counter_ns()
        if expected is not None and result != expected:
            raise ValueError("development status differs across launches")

        submitted, first, saved = answer(url, home)
        check_ports(url, launcher, web_owner="codeberg-d")
        elapsed, costs = batch(launcher, url, selected, result)
        if selected:
            with paused_agent(processes(launcher)[0]):
                if status(url) != result:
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


def compare(launcher, root, candidate):
    rows = []
    expected = None
    for pair in range(5):
        for build in ("AB" if pair % 2 == 0 else "BA"):
            selected = build == "B" and candidate is not None
            binary = candidate if selected else launcher
            with TemporaryDirectory() as tmp:
                expected, sample = trial(binary, root, Path(tmp), selected, expected)
            rows.append(dict(build=build, pair=pair, **sample))

    return dict(
        control=candidate is None, reads=READS, samples=rows, summary=summarize(rows)
    )


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--candidate", type=Path)
    args = parser.parse_args()
    other = args.candidate.resolve() if args.candidate else None
    print(
        json.dumps(
            compare(args.launcher.resolve(), args.root.resolve(), other), indent=2
        )
    )
