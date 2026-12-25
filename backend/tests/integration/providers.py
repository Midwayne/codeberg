"""Exercise the Rust daemon against isolated Qdrant and pgvector services."""
import hashlib
import json
import urllib.error
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.request


def launch(binary, base, backend, url):
    root = base / "repo"
    root.mkdir(exist_ok=True)
    (root / "a.rs").write_text("fn needle() {}")
    (root / "b.rs").write_text("fn other() {}")
    env = dict(
        os.environ,
        CODEBERG_HOME=str(base / "home"),
        CODEBERG_ROOTS=f"repo\t{root}",
        CODEBERG_HTTP_PORT="0",
        CODEBERG_VECTOR="true",
        CBERG_EMBED_BACKEND="mlx",
        CBERG_EMBED_WORKER=str(Path(__file__).resolve().parents[1] / "fixtures/embed_worker_mock.py"),
        CBERG_MODEL="fixture",
        CBERG_INDEX_PATH=str(base / "index"),
        CBERG_INDEX_BACKEND=backend,
        CBERG_VECTORDB_URL=url if backend == "qdrant" else "",
        CBERG_VECTORDB_API_KEY="",
        CBERG_POSTGRES_URL=url if backend != "qdrant" else "",
    )
    proc = subprocess.Popen([binary], env=env, stderr=subprocess.PIPE, text=True)
    try:
        address = proc.stderr.readline().strip().removeprefix("Listening on ")

        def get(route):
            with urllib.request.urlopen(f"http://{address}/{route}", timeout=5) as response:
                return json.load(response)

        def wait_ready(expected):
            for _ in range(200):
                health = get("health")
                if health["status"] == "error":
                    raise RuntimeError("provider failed to initialize")
                if health["ready"] and health["chunks"] == expected and not health["indexing"]:
                    if health.get("index_backend") != backend:
                        raise AssertionError(f"wrong backend in {health}")
                    return
                time.sleep(0.05)
            raise TimeoutError(f"waiting for {expected} chunks")

        wait_ready(2)
        result = get("search?q=needle&path_glob=a.rs")["results"]
        assert [h["symbol"] for h in result] == ["needle"], result
        (root / "a.rs").unlink()
        wait_ready(1)
        result = get("search?q=needle")["results"]
        assert [h["symbol"] for h in result] == ["other"], result
        (root / "b.rs").unlink()
        wait_ready(0)
        assert not get("search?q=needle")["results"]
        if backend == "qdrant":
            # Collections are named after the project, not its roots.
            project = get("projects")["defaultId"]
            key = hashlib.sha256(os.fsencode(base / "home" / "projects" / project / "index"))
            collection = f"codeberg_rust_{key.hexdigest()[:16]}_3"
            with urllib.request.urlopen(f"{url}/collections/{collection}", timeout=5) as response:
                assert json.load(response)["result"]["points_count"] == 0
        (root / "a.rs").write_text("fn recreated() {}")
        wait_ready(1)
        project = get("projects")["defaultId"]
        remove = urllib.request.Request(
            f"http://{address}/projects/{project}", method="DELETE",
            data=b'{"mode":"index"}', headers={"Content-Type": "application/json"})
        with urllib.request.urlopen(remove, timeout=15) as response:
            assert not json.load(response)["projects"]
        assert not (base / "index.rust-v1").exists()
        if backend == "qdrant":
            try:
                urllib.request.urlopen(f"{url}/collections/{collection}", timeout=5)
            except urllib.error.HTTPError as error:
                assert error.code == 404
            else:
                raise AssertionError("project collection retained")
        print(f"{backend} passed")
    finally:
        proc.terminate()
        proc.wait(timeout=10)


if __name__ == "__main__":
    for backend, variable in [
        ("qdrant", "CBERG_TEST_QDRANT_URL"),
        ("pgvector", "CBERG_TEST_POSTGRES_URL"),
    ]:
        with tempfile.TemporaryDirectory() as tmp:
            launch(sys.argv[1], Path(tmp).resolve(), backend, os.environ[variable])
