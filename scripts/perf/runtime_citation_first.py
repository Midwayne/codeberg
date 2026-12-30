"""Measure one citation and the first saved demo answer after URL handoff."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter_ns

from .runtime_api import events, request, running, submission
from .runtime_bench import summarize
from .runtime_citation_stack import opt_in
from .runtime_citations import OUTER, citation, expected, fixture
from .runtime_contract import run_id
from .runtime_fixture import PROJECT
from .runtime_journey import verify_reply
from .runtime_session_cases import stack_parser
from .runtime_startup import check_ports


def answer(url, home):
    first = None
    deltas = []
    submitted = perf_counter_ns()
    with request(
        url, "/api/chat", method="POST", body=submission("chat", "plain")
    ) as response:
        identifier = run_id(response)
        for event in events(response):
            if event["type"] == "text-delta" and event["delta"]:
                if first is None:
                    first = perf_counter_ns()
                deltas.append(event["delta"])

    chat = home / "projects" / PROJECT / "web-sessions" / "chat.json"
    text = verify_reply(chat, identifier, 2)
    if first is None or "".join(deltas) != text:
        raise ValueError("stream and saved demo answer differ")

    return submitted, first, perf_counter_ns()


def trial(launcher, root, home, private):
    fixture(home)
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    observer = Path(__file__).with_name("runtime_citation_bench.mjs")

    launch = perf_counter_ns()
    with running(launcher, root, home, preload=observer, delay_ms=0) as url:
        start = perf_counter_ns()
        source = citation(url, "sample/lib.rs", 1)
        complete = perf_counter_ns()

        if source != expected("sample", "lib.rs", OUTER, 2):
            raise ValueError("first source body changed")
        if not (home / "citation-observer").exists():
            raise ValueError("agent observer did not start")
        if (home / "citation-fallback").exists() == private:
            raise ValueError("unexpected first citation owner")

        submitted, first, saved = answer(url, home)
        check_ports(url, launcher, web_owner="codeberg-d")

    timings = dict(
        handoff=start - launch,
        citation=complete - start,
        submit_text=first - submitted,
        launch_text=first - launch,
        submit_saved=saved - submitted,
    )
    return {name: round(ns / 1e6, 2) for name, ns in timings.items()}


def compare(launcher, root, candidate):
    rows = []
    for pair in range(5):
        for build in ("AB" if pair % 2 == 0 else "BA"):
            private = build == "B" and candidate is not None
            with TemporaryDirectory() as tmp:
                ms = trial(launcher, candidate if private else root, Path(tmp), private)
            rows.append(dict(build=build, pair=pair, ms=ms))

    return dict(control=candidate is None, samples=rows, summary=summarize(rows))


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--control", action="store_true")
    args = parser.parse_args()

    with TemporaryDirectory() as package:
        root = args.root.resolve()
        candidate = None if args.control else Path(package)
        if candidate is not None:
            opt_in(root, candidate)
        print(json.dumps(compare(args.launcher.resolve(), root, candidate), indent=2))
