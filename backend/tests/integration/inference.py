"""Exercise native Jina or an external embedding worker, including idle reload."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.request

backend = sys.argv[3] if len(sys.argv) > 3 else "onnx"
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
        CBERG_EMBED_BACKEND=backend,
        CBERG_EMBED_WORKER=str(Path(__file__).resolve().parents[3] / "scripts/embedding_worker.py"),
        CBERG_EMBED_PYTHON=os.environ.get("CBERG_EMBED_PYTHON", sys.executable),
        CBERG_EMBED_IDLE_SECONDS="1",
        CBERG_INDEX_BACKEND="usearch",
        CBERG_INDEX_PATH=str(Path(tmp) / "index"),
    )
    log = Path(tmp) / "inference.log"
    with log.open("w") as output:
        proc = subprocess.Popen([sys.argv[1]], stderr=output, env=env)
    try:
        for _ in range(100):
            if log.stat().st_size or proc.poll() is not None:
                break
            time.sleep(0.1)
        line = log.read_text().splitlines()[0]
        assert line.startswith("Listening on "), line
        address = line.strip().removeprefix("Listening on ")

        def get(path):
            with urllib.request.urlopen(f"http://{address}/{path}", timeout=180) as response:
                return json.load(response)

        for _ in range(1800):
            health = get("health")
            if health["status"] == "error":
                raise RuntimeError("model failed to initialize")
            if health["ready"]:
                break
            time.sleep(0.1)
        assert health["ready"] and health["chunks"] == 2, health
        for query, name in [("add+two+numbers", "add"), ("convert+to+uppercase", "uppercase")]:
            if name == "uppercase":
                time.sleep(2.2)  # Force a model reload after idle eviction.
            hits = get(f"search?q={query}&min_score=-1")["results"]
            assert hits[0]["symbol"] == name, hits
            assert hits[0]["score"] > hits[1]["score"], hits
            print(query, name, hits[0]["score"])
    except Exception:
        print(log.read_text()[-4000:], file=sys.stderr)
        raise
    finally:
        proc.terminate()
        proc.wait(timeout=10)
