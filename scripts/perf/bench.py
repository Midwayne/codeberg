#!/usr/bin/env python3
"""Performance baseline harness for `codeberg-d` (performance plan P0-2).

Runs a fresh daemon per trial against one repository and prints the median
of every metric as JSON. The embedding worker is a deterministic fake
(`fake_embedder.py`), so numbers measure the daemon rather than a model.

    python3 scripts/perf/bench.py --repo /path/to/copy --trials 3

Point `--repo` at a disposable copy: the save, busy and noise scenarios
write files into it and restore them afterwards.
"""

import argparse
import json
import shutil
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

import scenarios
from daemon import Daemon

ROOT = Path(__file__).resolve().parents[2]
ALL = ["cold", "tools", "saves", "noise", "busy", "idle", "restart"]


def arguments():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])

    parser.add_argument("--repo", required=True, type=Path)
    parser.add_argument("--binary", default=ROOT / "target/release/codeberg-d")
    parser.add_argument("--trials", type=int, default=3)
    parser.add_argument("--scenarios", default=",".join(ALL))
    parser.add_argument("--embed-ms", type=float, default=0.0)
    parser.add_argument("--idle-seconds", type=int, default=30)
    parser.add_argument("--rounds", type=int, default=40)
    parser.add_argument("--busy-files", type=int, default=300)
    parser.add_argument("--label", default="")
    parser.add_argument("--out", type=Path)

    return parser.parse_args()


def commit():
    return subprocess.run(
        ["git", "rev-parse", "--short", "HEAD"], capture_output=True, text=True, cwd=ROOT
    ).stdout.strip()


def trial(args, corpus, selected):
    home = Path(tempfile.mkdtemp(prefix="codeberg-bench-"))

    def make_daemon():
        return Daemon(str(args.binary), args.repo, home, embed_ms=args.embed_ms)

    metrics = {}

    try:
        with make_daemon() as daemon:
            metrics.update(scenarios.cold_start(daemon, corpus))

            if "tools" in selected:
                metrics.update(scenarios.tool_mix(daemon, corpus, args.rounds))
            if "saves" in selected:
                metrics.update(scenarios.saves(daemon, corpus))
            if "noise" in selected:
                metrics.update(scenarios.build_noise(daemon))
            if "busy" in selected:
                metrics.update(scenarios.busy_search(daemon, corpus, args.busy_files))
            if "idle" in selected:
                metrics.update(scenarios.idle_cpu(daemon, args.idle_seconds))

        if "restart" in selected:
            metrics.update(scenarios.restart(make_daemon, corpus))
    finally:
        shutil.rmtree(home, ignore_errors=True)

    return metrics


def main():
    args = arguments()
    selected = set(args.scenarios.split(","))
    corpus = scenarios.Corpus(args.repo)
    trials = []

    for n in range(args.trials):
        print(f"trial {n + 1}/{args.trials}", file=sys.stderr)
        trials.append(trial(args, corpus, selected))

    medians = {
        metric: round(statistics.median(t[metric] for t in trials), 3)
        for metric in trials[0]
    }
    report = {
        "label": args.label,
        "commit": commit(),
        "repo": str(args.repo),
        "embed_ms": args.embed_ms,
        "medians": medians,
        "trials": trials,
    }

    text = json.dumps(report, indent=2)
    print(text)

    if args.out:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(text + "\n")


if __name__ == "__main__":
    main()
