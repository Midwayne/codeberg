"""Test the graph switch separately so parallel tests do not share the environment."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

with tempfile.TemporaryDirectory() as tmp:
    repo = Path(tmp) / "repo"
    repo.mkdir()
    (repo / "lib.rs").write_text("fn example() {}")
    env = dict(os.environ, CODEBERG_HOME=tmp, CODEBERG_ROOTS=f"repo\t{repo}",
               CODEBERG_HTTP_PORT="0", CODEBERG_VECTOR="false", CBERG_GRAPH="off")
    proc = subprocess.Popen([sys.argv[1]], env=env, stderr=subprocess.PIPE, text=True)
    try:
        address = proc.stderr.readline().strip().removeprefix("Listening on ")
        base = f"http://{address}"
        for _ in range(100):
            with urllib.request.urlopen(base + "/health", timeout=2) as response:
                if json.load(response)["ready"]:
                    break
            time.sleep(0.05)

        def call(name):
            payload = json.dumps({"name": name, "args": {"name": "example"}}).encode()
            with urllib.request.urlopen(base + "/tools/call", data=payload, timeout=2) as response:
                return json.load(response)["result"]

        assert call("find_symbol")[0]["symbol"] == "example"
        for tool in ["trace_path", "search_graph"]:
            try:
                call(tool)
            except urllib.error.HTTPError as error:
                assert error.code == 501
            else:
                raise AssertionError(f"graph setting ignored by {tool}")
    finally:
        proc.terminate()
        proc.wait(timeout=5)
