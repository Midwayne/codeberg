"""Benchmark scenarios. Each returns a flat `{metric: value}` dict.

Times are seconds unless a metric name says otherwise; RSS is MiB.
"""

import random
import re
import shutil
import statistics
import threading
import time
from pathlib import Path

FUNCTION = re.compile(r"\bfn\s+([a-z_][a-z0-9_]{5,})\s*\(")
SOURCE_SUFFIXES = {".rs", ".go", ".py", ".ts", ".js", ".java"}


def percentile(values, fraction):
    ordered = sorted(values)

    if not ordered:
        return float("nan")

    return ordered[min(len(ordered) - 1, int(fraction * len(ordered)))]


def latency_summary(prefix, samples):
    return {
        f"{prefix}_p50_ms": 1000 * statistics.median(samples),
        f"{prefix}_p99_ms": 1000 * percentile(samples, 0.99),
    }


class Corpus:
    """Deterministic query terms drawn from the benchmark repository."""

    def __init__(self, root, seed=7):
        self.root = Path(root)
        rng = random.Random(seed)

        files = sorted(
            path
            for path in self.root.rglob("*")
            if path.suffix in SOURCE_SUFFIXES
            and "target" not in path.parts
            and "node_modules" not in path.parts
            and path.is_file()
        )
        self.files = rng.sample(files, min(len(files), 400))
        self.all_files = files

        names = set()
        for path in self.files[:200]:
            names.update(FUNCTION.findall(path.read_text(errors="ignore")))

        self.names = sorted(names)
        rng.shuffle(self.names)

    def rust_files(self, count):
        """`count` Rust files: the sampled ones first, then any others."""
        rust = [p for p in self.files if p.suffix == ".rs"]
        sampled = set(rust)
        rest = [p for p in self.all_files if p.suffix == ".rs" and p not in sampled]

        return (rust + rest)[:count]

    def relative(self, path):
        return str(Path(path).relative_to(self.root))


def first_answer(daemon, name):
    _, result = daemon.call("find_symbol", name=name)
    return result is not None


def cold_start(daemon, corpus):
    probe = corpus.names[0]

    parsed = daemon.wait_for(lambda: first_answer(daemon, probe))
    ready = daemon.wait_for(daemon.ready)
    rss, cpu = daemon.usage()

    time.sleep(5)
    steady, _ = daemon.usage()

    return {
        "first_answer_s": parsed,
        "ready_s": ready,
        "cpu_to_ready_s": cpu,
        "peak_rss_mib": daemon.peak_rss / 1024,
        "steady_rss_mib": steady / 1024,
        "chunks": (daemon.health() or {}).get("chunks", 0),
    }


def tool_mix(daemon, corpus, rounds=40):
    """One representative call per tool, `rounds` times with varied terms."""
    samples = {}
    names = corpus.names

    for i in range(rounds):
        name = names[i % len(names)]
        other = names[(i * 7 + 3) % len(names)]
        path = corpus.relative(corpus.files[i % len(corpus.files)])

        calls = {
            "search": ("search", {"query": f"{name} {other}", "k": 10}),
            "hybrid": ("hybrid_search", {"query": name, "k": 8}),
            "find_symbol": ("find_symbol", {"name": name}),
            "file_outline": ("file_outline", {"repo": "repo", "path": path}),
            "trace_path": ("trace_path", {"name": name, "max_depth": 3}),
            "find_references": ("find_references", {"symbol": name}),
            "grep": ("grep", {"pattern": name, "literal": True, "limit": 20}),
        }

        for metric, (tool, args) in calls.items():
            seconds, result = daemon.call(tool, **args)
            samples.setdefault(metric, []).append(seconds)

            if tool == "search" and result:
                chunk = result[0]["id"]
                seconds, _ = daemon.call("get_chunk", repo="repo", id=chunk)
                samples.setdefault("get_chunk", []).append(seconds)

    metrics = {}
    for metric, values in samples.items():
        metrics.update(latency_summary(metric, values))

    repeated = [daemon.call("search", query=names[0])[0] for _ in range(20)]
    metrics.update(latency_summary("repeated_search", repeated[1:]))

    return metrics


def wait_indexed(daemon, marker):
    daemon.wait_for(lambda: bool(daemon.call("find_symbol", name=marker)[1]))
    parsed = time.monotonic()

    # Refresh may finish publishing vectors after the parse becomes visible.
    daemon.wait_for(daemon.ready)
    return parsed, time.monotonic()


def saves(daemon, corpus, count=5):
    parsed, searchable, cpu = [], [], []

    for n in range(count):
        marker = f"bench_probe_marker_{n}_{int(time.time() * 1000)}"
        path = corpus.root / f"bench_probe_{n}.rs"
        _, before = daemon.usage()

        written = time.monotonic()
        path.write_text(f"pub fn {marker}() -> usize {{\n    {n}\n}}\n")
        visible, done = wait_indexed(daemon, marker)

        time.sleep(1)
        _, after = daemon.usage()

        parsed.append(visible - written)
        searchable.append(done - written)
        cpu.append(after - before)

    for n in range(count):
        (corpus.root / f"bench_probe_{n}.rs").unlink(missing_ok=True)

    time.sleep(0.5)
    daemon.wait_for(daemon.ready)

    return {
        "save_to_parsed_ms": 1000 * statistics.median(parsed),
        "save_to_searchable_ms": 1000 * statistics.median(searchable),
        "cpu_per_save_s": statistics.median(cpu),
    }


def build_noise(daemon, files=3000):
    """Daemon CPU while a build writes into ignored directories."""
    root = daemon.repo
    folders = [root / "target" / "bench", root / "node_modules" / "bench"]
    _, before = daemon.usage()
    refreshes = 0

    for folder in folders:
        folder.mkdir(parents=True, exist_ok=True)

    for n in range(files):
        folder = folders[n % 2]
        (folder / f"generated_{n}.rs").write_text(f"fn generated_{n}() {{}}\n")

    deadline = time.monotonic() + 3

    while time.monotonic() < deadline:
        refreshes += bool((daemon.health() or {}).get("indexing"))
        time.sleep(0.05)

    _, after = daemon.usage()

    for folder in folders:
        shutil.rmtree(folder.parent)

    time.sleep(0.5)
    daemon.wait_for(daemon.ready)

    return {"build_noise_cpu_s": after - before, "build_noise_busy_polls": refreshes}


def rename_functions(paths, suffix):
    originals = {}

    for path in paths:
        text = path.read_text(errors="ignore")
        originals[path] = text
        path.write_text(FUNCTION.sub(lambda m: f"fn {m.group(1)}_{suffix}(", text))

    return originals


def busy_search(daemon, corpus, files=300):
    """Query latency while a large edit is being re-indexed."""
    edited = corpus.rust_files(files)
    marker_source = next(p for p in edited if FUNCTION.search(p.read_text(errors="ignore")))
    marker = FUNCTION.search(marker_source.read_text(errors="ignore")).group(1) + "_busy"

    samples = {"search": [], "find_symbol": []}
    stop = threading.Event()

    def query_loop():
        i = 0

        while not stop.is_set():
            name = corpus.names[i % len(corpus.names)]
            samples["search"].append(daemon.call("search", query=name)[0])
            samples["find_symbol"].append(daemon.call("find_symbol", name=name)[0])
            i += 1

    originals = rename_functions(edited, "busy")
    started = time.monotonic()
    worker = threading.Thread(target=query_loop)
    worker.start()

    try:
        _, done = wait_indexed(daemon, marker)
    finally:
        stop.set()
        worker.join()

    for path, text in originals.items():
        path.write_text(text)

    time.sleep(0.5)
    daemon.wait_for(daemon.ready)

    metrics = {"busy_reindex_s": done - started}
    metrics.update(latency_summary("busy_search", samples["search"]))
    metrics.update(latency_summary("busy_find_symbol", samples["find_symbol"]))

    return metrics


def idle_cpu(daemon, seconds=30):
    _, before = daemon.usage()
    time.sleep(seconds)
    rss, after = daemon.usage()

    return {"idle_cpu_s_per_min": (after - before) * 60 / seconds, "idle_rss_mib": rss / 1024}


def restart(make_daemon, corpus):
    with make_daemon() as daemon:
        probe = corpus.names[0]
        answer = daemon.wait_for(lambda: first_answer(daemon, probe))
        ready = daemon.wait_for(daemon.ready)

        return {
            "restart_first_answer_s": answer,
            "restart_ready_s": ready,
            "restart_peak_rss_mib": daemon.peak_rss / 1024,
        }
