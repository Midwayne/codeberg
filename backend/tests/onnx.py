"""Run the Jina model on a small real source tree, using the native Rust path."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.request

with tempfile.TemporaryDirectory() as tmp:
    repo = Path(tmp) / "repo"
    repo.mkdir()
    repo.joinpath("a.py").write_text(
        "def add(x, y):\n    return x + y\n\ndef uppercase(s):\n    return s.upper()\n"
    )
    env = dict(
        os.environ,
        CODEBERG_HOME=tmp,
        CODEBERG_ROOTS=f"repo\t{repo}",
        CODEBERG_HTTP_PORT="0",
        CODEBERG_VECTOR="true",
        CBERG_MODEL=sys.argv[2],
        CBERG_EMBED_BACKEND="onnx",
        CBERG_EMBED_IDLE_SECONDS="1",
        CBERG_INDEX_BACKEND="usearch",
        CBERG_INDEX_PATH=str(Path(tmp) / "index"),
    )
    proc = subprocess.Popen([sys.argv[1]], stderr=subprocess.PIPE, text=True, env=env)
    try:
        line = proc.stderr.readline()
        assert line.startswith("Listening on "), line
        address = line.strip().removeprefix("Listening on ")

        def get(path):
            with urllib.request.urlopen(f"http://{address}/{path}", timeout=30) as response:
                return json.load(response)

        for _ in range(200):
            health = get("health")
            if health["status"] == "error":
                raise RuntimeError(proc.stderr.readline())
            if health["ready"]:
                break
            time.sleep(0.1)
        assert health["chunks"] == 2, health
        for query, name in [("add+two+numbers", "add"), ("convert+to+uppercase", "uppercase")]:
            if name == "uppercase":
                time.sleep(2.2)  # Force a model reload after idle eviction.
            hits = get(f"search?q={query}&min_score=-1")["results"]
            assert hits[0]["symbol"] == name, hits
            assert hits[0]["score"] > hits[1]["score"], hits
            print(query, name, hits[0]["score"])
    finally:
        proc.terminate()
        proc.wait(timeout=10)
