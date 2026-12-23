"""A stalled embedding process must fail and recover without a daemon restart."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.request

with tempfile.TemporaryDirectory() as tmp:
    base = Path(tmp)
    root = base / "repo"
    root.mkdir()
    (root / "a.rs").write_text("fn this_is_a_test() {}")
    script = base / "worker.py"
    # A child inheriting stdout keeps the protocol pipe open even after its
    # parent is killed. The deadline must stop the whole worker process group.
    script.write_text(
        "import subprocess, sys, time\n"
        "subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(9)'])\n"
        "time.sleep(30)\n"
    )
    env = dict(os.environ, CODEBERG_HOME=tmp, CODEBERG_ROOTS=f"repo\t{root}",
               CODEBERG_HTTP_PORT="0", CODEBERG_VECTOR="true", CBERG_MODEL="fixture",
               CBERG_EMBED_BACKEND="mlx", CBERG_EMBED_WORKER=str(script),
               CBERG_INDEX_BACKEND="usearch", CBERG_EMBED_TIMEOUT_MS="500",
               CBERG_INDEX_PATH=str(base / "cache"))
    proc = subprocess.Popen([sys.argv[1]], env=env, stderr=subprocess.PIPE, text=True)
    try:
        address = proc.stderr.readline().strip().removeprefix("Listening on ")

        def wait_for(condition):
            for _ in range(100):
                with urllib.request.urlopen(f"http://{address}/health", timeout=2) as response:
                    state = json.load(response)
                if condition(state):
                    return
                time.sleep(0.05)
            raise TimeoutError(state)

        wait_for(lambda state: state["status"] == "error")
        script.write_bytes((Path(__file__).resolve().parents[1] / "fixtures/embed_worker_mock.py").read_bytes())
        wait_for(lambda state: state["ready"] and state["status"] == "ok")
        print("Stalled worker recovered")
    finally:
        proc.terminate()
        proc.wait(timeout=5)
