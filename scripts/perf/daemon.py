"""Start, observe and stop one `codeberg-d` for a benchmark run."""

import json
import os
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def cpu_seconds(text):
    """Parse `ps -o time=` output such as `1:02.50` or `1-02:03:04`."""
    days, _, clock = text.strip().rpartition("-")
    seconds = 0.0

    for part in clock.split(":"):
        seconds = seconds * 60 + float(part)

    return seconds + int(days or 0) * 86_400


class Daemon:
    def __init__(self, binary, repo, home, embed_ms=0.0, env=None, base_env=None):
        self.binary = binary
        self.repo = Path(repo)
        self.home = Path(home)
        self.port = free_port()
        self.embed_ms = embed_ms
        self.base_env = base_env
        self.extra_env = env or {}
        self.process = None
        self.peak_rss = 0

    def environment(self):
        env = dict(os.environ if self.base_env is None else self.base_env)

        env.update(
            {
                "CODEBERG_HOME": str(self.home),
                "CODEBERG_HTTP_PORT": str(self.port),
                "CODEBERG_ROOTS": f"repo\t{self.repo}",
                "CBERG_MODEL": "bench",
                "CBERG_EMBED_BACKEND": "mlx",
                "CBERG_EMBED_PYTHON": sys.executable,
                "CBERG_EMBED_WORKER": str(HERE / "fake_embedder.py"),
                "CBERG_BENCH_EMBED_MS": str(self.embed_ms),
                "CBERG_INDEX_PATH": str(self.home / "cache" / "codeberg.usearch"),
            }
        )
        env.update(self.extra_env)

        return env

    def start(self):
        self.home.mkdir(parents=True, exist_ok=True)
        log = open(self.home / "daemon.log", "ab")

        self.started = time.monotonic()
        self.process = subprocess.Popen(
            [self.binary], env=self.environment(), stdout=log, stderr=log
        )

        self.wait_for(lambda: self.health() is not None, timeout=60)
        return self

    def stop(self):
        if self.process is None:
            return

        self.process.terminate()

        try:
            self.process.wait(timeout=30)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()

        self.process = None

    def __enter__(self):
        return self.start()

    def __exit__(self, *_):
        self.stop()

    def request(self, path, body=None, timeout=120):
        url = f"http://127.0.0.1:{self.port}{path}"
        data = None if body is None else json.dumps(body).encode()
        headers = {"Content-Type": "application/json"}

        with urllib.request.urlopen(
            urllib.request.Request(url, data=data, headers=headers), timeout=timeout
        ) as response:
            return json.loads(response.read())

    def health(self):
        try:
            return self.request("/health", timeout=5)
        except (OSError, urllib.error.URLError, ValueError):
            return None

    def call(self, tool, /, **args):
        """Run a tool; returns `(seconds, result or None on an API error)`."""
        started = time.perf_counter()

        try:
            result = self.request("/tools/call", {"name": tool, "args": args})["result"]
        except urllib.error.HTTPError:
            result = None

        return time.perf_counter() - started, result

    def usage(self):
        """Daemon-only `(rss_kib, cpu_seconds)`; the embedder child is excluded."""
        output = subprocess.run(
            ["ps", "-o", "rss=,time=", "-p", str(self.process.pid)],
            capture_output=True,
            text=True,
        ).stdout.split()

        if len(output) != 2:
            return 0, 0.0

        rss = int(output[0])
        self.peak_rss = max(self.peak_rss, rss)

        return rss, cpu_seconds(output[1])

    def wait_for(self, condition, timeout=1800, interval=0.02):
        deadline = time.monotonic() + timeout

        while time.monotonic() < deadline:
            self.usage() if self.process else None

            if condition():
                return time.monotonic() - self.started

            if self.process and self.process.poll() is not None:
                raise RuntimeError(f"daemon exited; see {self.home / 'daemon.log'}")

            time.sleep(interval)

        raise TimeoutError("condition not met before the timeout")

    def ready(self):
        health = self.health() or {}
        return bool(health.get("ready")) and not health.get("indexing")
