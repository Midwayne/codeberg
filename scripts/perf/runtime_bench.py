"""Compare two release stacks on the same synthetic browser journey."""

import argparse
import json
import shutil
import statistics
import tempfile
from pathlib import Path

from playwright.sync_api import sync_playwright

from .runtime_browse import browse
from .runtime_journey import trial
from .runtime_load import EMBED_MS
from .runtime_matrix import SCENARIOS, history


def summarize(rows, field="ms"):
    pairs = {}
    for row in rows:
        pair = pairs.setdefault(row["pair"], {})
        if row["build"] in pair:
            raise ValueError("duplicate sample")
        pair[row["build"]] = row[field]

    if not pairs or any(pair.keys() != {"A", "B"} for pair in pairs.values()):
        raise ValueError("incomplete comparison")

    metrics = rows[0][field].keys()
    if any(row[field].keys() != metrics for row in rows):
        raise ValueError("inconsistent measurements")

    return {key: differences(pairs.values(), key) for key in metrics}


def differences(pairs, key):
    a = [pair["A"][key] for pair in pairs]
    b = [pair["B"][key] for pair in pairs]
    deltas = [right - left for left, right in zip(a, b)]
    absolute = list(map(abs, deltas))

    return {
        "A_median": statistics.median(a),
        "B_median": statistics.median(b),
        "delta_median": round(statistics.median(deltas), 2),
        "absolute_delta_median": round(statistics.median(absolute), 2),
        "absolute_delta_max": round(max(absolute), 2),
    }


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    for label in ("a", "b"):
        parser.add_argument(
            f"--{label}",
            nargs=2,
            type=Path,
            required=True,
            metavar=("LAUNCHER", "CHECKOUT"),
        )

    parser.add_argument(
        "--journey", choices=("launch", "browse", "history"), default="launch"
    )
    parser.add_argument("--peak-rss", action="store_true")
    parser.add_argument("--scenario", choices=SCENARIOS)
    parser.add_argument("--pairs", type=int, default=5)
    parser.add_argument("--chats", type=int, default=90)
    parser.add_argument("--inputs", type=int, default=51)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()

    if min(args.pairs, args.chats) < 1 or args.inputs < 0:
        parser.error("provide positive pairs and chats, and nonnegative inputs")

    if (args.journey == "history") != bool(args.scenario):
        parser.error("--scenario is required exclusively for history")

    if args.peak_rss and args.journey != "history":
        parser.error("--peak-rss requires the history journey")

    if args.scenario == "attachment" and args.inputs == 0:
        parser.error("an attachment requires an input")

    if args.journey == "browse" and args.inputs < 4:
        parser.error("browse requires at least four messages to verify paging")

    for launcher, root in (args.a, args.b):
        for path in (
            launcher,
            root / "target/release/codeberg-d",
            root / "agent/dist/web.js",
            root / "agent/web-ui/dist/index.html",
        ):
            if not path.is_file():
                parser.error(f"missing build artifact: {path.name}")

    return args


def run(browser, args):
    rows = []
    args.out.mkdir(parents=True, exist_ok=False)

    with (args.out / "samples.jsonl").open("x") as output:
        for pair in range(1, args.pairs + 1):
            for label in ("AB" if pair % 2 else "BA"):
                binary, root = args.a if label == "A" else args.b
                row = {"pair": pair, "build": label}
                try:
                    with tempfile.TemporaryDirectory() as home:
                        fixture = (root.resolve(), Path(home), args.chats, args.inputs)
                        if args.journey == "browse":
                            row.update(browse(browser, *fixture))
                        elif args.journey == "history":
                            row["ms"] = history(
                                browser,
                                binary.resolve(),
                                *fixture,
                                args.scenario,
                                memory=(
                                    row.setdefault("bytes", {})
                                    if args.peak_rss
                                    else None
                                ),
                            )
                        else:
                            row["ms"] = trial(browser, binary.resolve(), *fixture)
                except Exception as error:
                    row["failure"] = type(error).__name__
                    print(json.dumps(row), file=output, flush=True)
                    raise

                rows.append(row)
                print(json.dumps(row), file=output, flush=True)

    report = {
        "chats": args.chats,
        "inputs": args.inputs,
        "pairs": args.pairs,
        "journey": args.journey,
        "ms": summarize(rows),
    }
    if args.peak_rss:
        report["bytes"] = summarize(rows, "bytes")
    if args.journey == "launch":
        report["demo_delay_ms"] = 0
    elif args.journey == "history":
        report["scenario"] = args.scenario
        if args.scenario == "empty":
            report.update(chats=0, inputs=0)
    else:
        report["embedding_delay_ms"] = EMBED_MS

    (args.out / "summary.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    args = arguments()
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=shutil.which("chromium"))
        run(browser, args)
        browser.close()
