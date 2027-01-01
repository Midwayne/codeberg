"""Run the browser API against the real indexer with deterministic embeddings."""

import os
import subprocess
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path
from threading import Event

from .daemon import Daemon, free_port

EMBED_MS = 2


def io_counts(process):
    counters = Path(f"/proc/{process.pid}/io").read_text().splitlines()
    return {
        key.rstrip(":"): int(value)
        for key, value in map(str.split, counters)
        if key in {"read_bytes:", "rchar:", "syscr:"}
    }


@contextmanager
def stack(root, home):
    binary = root / "target/release/codeberg-d"
    daemon = Daemon(
        binary,
        home / "sample",
        home,
        embed_ms=EMBED_MS,
        env={"CODEBERG_ROOTS": ""},
        base_env={"HOME": str(home), "PATH": os.environ["PATH"]},
    )
    try:
        daemon.start()
        web_port = free_port()
        daemon.wait_for(daemon.ready, timeout=45)
        env = {
            "HOME": str(home),
            "PATH": os.environ["PATH"],
            "CODEBERG_HOME": str(home),
            "CODEBERG_AGENT_WORKER": str(binary),
            "CODEBERG_DAEMON_URL": f"http://127.0.0.1:{daemon.port}",
            "CODEBERG_WEB_PORT": str(web_port),
            "CODEBERG_MODEL": "demo:agent",
            "CODEBERG_DEMO_AGENT": "1",
        }
        with (home / "web.log").open("wb") as log:
            web = subprocess.Popen(
                ["node", root / "agent/dist/web.js"],
                cwd=root,
                env=env,
                stdout=log,
                stderr=log,
            )
            try:
                daemon.wait_for(
                    lambda: web.poll() is not None
                    or b"listening on" in (home / "web.log").read_bytes(),
                    timeout=20,
                )
                if web.poll() is not None:
                    raise RuntimeError("browser API exited during startup")
                yield daemon, web, f"http://127.0.0.1:{web_port}"
            finally:
                web.terminate()
                web.wait(timeout=20)
    finally:
        daemon.stop()


def start_indexing(daemon):
    for i in range(300):
        path = daemon.repo / f"load{i}.rs"
        path.write_text("".join(f"fn loaded_{i}_{j}() {{}}\n" for j in range(10)))

    daemon.wait_for(lambda: (daemon.health() or {}).get("indexing"), timeout=30)


def query_loop(daemon, stop):
    observations = []
    while not stop.is_set():
        start = time.monotonic_ns()
        result = daemon.request("/search?q=chunk&k=1", timeout=10)
        end = time.monotonic_ns()
        if not result["results"]:
            raise ValueError("empty concurrent search")
        observations.append((start, end))
        stop.wait(0.01)
    return observations


@contextmanager
def concurrent_search(daemon, durations):
    stop = Event()
    with ThreadPoolExecutor(max_workers=1) as pool:
        future = pool.submit(query_loop, daemon, stop)
        start = time.monotonic_ns()
        try:
            yield
        finally:
            end = time.monotonic_ns()
            stop.set()
            durations.extend(
                round((b - a) / 1e6, 3)
                for a, b in future.result()
                if a < end and b > start
            )
