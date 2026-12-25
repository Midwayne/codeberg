"""Measure how fast codeberg-d picks up edits. Compare two builds on one corpus.

    python3 backend/tests/integration/bench_update.py OLD_BINARY NEW_BINARY CORPUS [TRIALS]

Each binary indexes a private copy of CORPUS with the logging test worker, which
adds CBERG_TEST_EMBED_DELAY_MS (default 5) per embedding call to stand in for
model overhead. Reported per binary, as medians over TRIALS (default 5):

- cold: start to the first complete index
- edit: one changed file until its new symbol is indexed and vectors published
- bulk: 200 changed files, as after a branch switch
- churn: daemon CPU seconds spent on 400 writes inside node_modules
- calls/texts: embedding requests and bodies sent for one edit and for the bulk change
"""

import json
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

WORKER = Path(__file__).resolve().parents[1] / "fixtures/embed_log_worker.py"


class Daemon:
    def __init__(self, binary, work):
        self.root = work / "repo"
        self.calls = work / "calls"
        self.calls.touch()
        env = dict(
            os.environ,
            CODEBERG_HOME=str(work / "home"),
            CODEBERG_ROOTS=f"repo\t{self.root}",
            CODEBERG_HTTP_PORT="0",
            CODEBERG_VECTOR="true",
            CBERG_MODEL="fixture",
            CBERG_EMBED_BACKEND="mlx",
            CBERG_EMBED_WORKER=str(WORKER),
            CBERG_INDEX_PATH=str(work / "index"),
            CBERG_TEST_EMBED_LOG=os.devnull,
            CBERG_TEST_EMBED_CALLS=str(self.calls),
            CBERG_TEST_EMBED_DELAY_MS=os.environ.get("CBERG_TEST_EMBED_DELAY_MS", "5"),
        )
        self.started = time.perf_counter()
        self.proc = subprocess.Popen([binary], env=env, stderr=subprocess.PIPE, text=True)
        self.address = self.proc.stderr.readline().strip().removeprefix("Listening on ")

    def get(self, route):
        with urllib.request.urlopen(f"http://{self.address}{route}", timeout=30) as response:
            return json.load(response)

    def call(self, name, args):
        body = json.dumps({"name": name, "args": args}).encode()
        request = urllib.request.Request(f"http://{self.address}/tools/call", data=body,
                                         headers={"Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                return json.load(response)["result"]
        except urllib.error.HTTPError:
            return None

    def idle(self):
        health = self.get("/health")
        return health["ready"] and not health["indexing"]

    def wait(self, done, timeout=600):
        deadline = time.perf_counter() + timeout
        while time.perf_counter() < deadline:
            if done():
                return
            time.sleep(0.01)
        raise TimeoutError("daemon did not finish")

    def indexed(self, symbol):
        return lambda: bool(self.call("find_symbol", {"name": symbol})) and self.idle()

    def usage(self):
        lines = self.calls.read_text().split("\n")
        rows = [line.split() for line in lines if line]
        return len(rows), sum(int(row[0]) for row in rows)

    def cpu(self):
        text = subprocess.check_output(["ps", "-o", "time=", "-p", str(self.proc.pid)], text=True)
        parts = [float(p) for p in text.strip().replace("-", ":").split(":")]
        return sum(value * 60 ** i for i, value in enumerate(reversed(parts)))

    def stop(self):
        self.proc.terminate()
        self.proc.wait(timeout=10)


def sources(root):
    return sorted(p for p in root.rglob("*") if p.suffix in (".ts", ".tsx", ".rs", ".go"))


def edit(daemon, files, tag):
    before = daemon.usage()
    started = time.perf_counter()

    for i, path in enumerate(files):
        with path.open("a") as handle:
            handle.write(f"\nfunction bench_{tag}_{i}() {{ return {i}; }}\n" if path.suffix in (".ts", ".tsx")
                         else f"\nfn bench_{tag}_{i}() {{}}\n" if path.suffix == ".rs"
                         else f"\nfunc Bench_{tag}_{i}() {{}}\n")

    last = len(files) - 1
    name = f"bench_{tag}_{last}" if files[last].suffix != ".go" else f"Bench_{tag}_{last}"
    daemon.wait(daemon.indexed(name))

    after = daemon.usage()
    return time.perf_counter() - started, after[0] - before[0], after[1] - before[1]


def churn(daemon):
    modules = daemon.root / "node_modules/pkg"
    modules.mkdir(parents=True, exist_ok=True)
    before = daemon.cpu()

    for i in range(400):
        (modules / f"f{i % 40}.js").write_text(f"module.exports = {i};\n")
        time.sleep(0.005)

    time.sleep(2)
    return daemon.cpu() - before


def trial(binary, corpus, number):
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp).resolve()
        shutil.copytree(corpus, work / "repo")
        daemon = Daemon(binary, work)
        try:
            daemon.wait(daemon.idle)
            cold = time.perf_counter() - daemon.started
            files = sources(daemon.root)
            one = edit(daemon, files[number : number + 1], f"one{number}")
            bulk = edit(daemon, files[200:400], f"bulk{number}")
            return {"cold": cold, "edit": one[0], "edit_calls": one[1], "edit_texts": one[2],
                    "bulk": bulk[0], "bulk_calls": bulk[1], "bulk_texts": bulk[2],
                    "churn_cpu": churn(daemon)}
        finally:
            daemon.stop()


def main():
    old, new, corpus = sys.argv[1:4]
    trials = int(sys.argv[4]) if len(sys.argv) > 4 else 5
    results = {}

    for label, binary in (("old", old), ("new", new)):
        runs = [trial(binary, Path(corpus), n) for n in range(trials)]
        results[label] = {key: statistics.median(run[key] for run in runs) for key in runs[0]}
        print(label, json.dumps(results[label]), flush=True)

    print(f"{'metric':<12}{'old':>12}{'new':>12}")
    for key in results["old"]:
        print(f"{key:<12}{results['old'][key]:>12.3f}{results['new'][key]:>12.3f}")


if __name__ == "__main__":
    main()
