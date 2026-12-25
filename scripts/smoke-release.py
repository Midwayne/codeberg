#!/usr/bin/env python3
"""Start a relocated release with no system Node and no configured project/model."""

from pathlib import Path
import json
import os
import re
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return str(sock.getsockname()[1])


def check_single_web_build(dist):
    """Every entry bundle shipped must be the one index.html loads; a leftover
    from an earlier build doubles the web UI's size in the download."""
    web = dist / "libexec/agent/web-ui/dist"
    loaded = set(re.findall(r'assets/(index-[^"]+)', (web / "index.html").read_text()))
    shipped = {path.name for path in (web / "assets").glob("index-*")}
    stale = sorted(shipped - loaded)
    if stale:
        raise RuntimeError(f"release ships web UI bundles from an earlier build: {', '.join(stale)}")


def check_project(root, port):
    source = root / "source"
    source.mkdir()
    (source / "lib.rs").write_text("pub fn demo() {}")

    def request(path, body=None):
        data = json.dumps(body).encode() if body else None
        req = urllib.request.Request(f"http://127.0.0.1:{port}/projects{path}",
                                     data, {"Content-Type": "application/json"})
        with urllib.request.urlopen(req, timeout=5) as response:
            return json.load(response)

    project = request("", {"root": str(source)})
    prefix = "/" + project["id"]
    for _ in range(100):
        if request(prefix + "/health")["ready"]:
            break
        time.sleep(0.1)
    else:
        raise TimeoutError("project indexing timed out")
    hits = request(prefix + "/tools/call", {"name": "find_symbol", "args": {"name": "demo"}})
    assert hits["result"][0]["symbol"] == "demo", hits


def check_bundled_onnx(dist, env):
    """The probe loads ONNX Runtime, so a broken bundled library fails here."""
    libraries = sorted((dist / "libexec/lib").glob("libonnxruntime.*"))
    assert libraries, "release is missing the bundled ONNX Runtime"

    for binary in ("codeberg-d", "cberg-index"):
        path = dist / "libexec/core/build/bin" / binary
        probe = lambda library: json.loads(subprocess.check_output(
            [path, "--capabilities"], env={**env, "ORT_DYLIB_PATH": str(library)}))

        caps = probe(libraries[0])
        assert caps["backend"] == "rust" and caps["onnx"], caps
        assert not probe(dist / "missing-onnxruntime")["onnx"], "probe ignores a missing runtime"


def smoke(archive):
    with tempfile.TemporaryDirectory(prefix="codeberg smoke ") as work:
        root = Path(work)
        dist = root / "relocated"
        dist.mkdir()
        subprocess.run(["tar", "-xzf", archive, "-C", str(dist)], check=True)
        check_single_web_build(dist)
        env = {key: value for key, value in os.environ.items()
               if not key.startswith(("CODEBERG_", "CBERG_", "ONNXRUNTIME", "DYLD_", "LD_"))}
        tools = root / "tools"
        tools.mkdir()
        for tool in ("open", "xdg-open"):
            path = tools / tool
            path.write_text("#!/bin/sh\nexit 0\n")
            path.chmod(0o755)

        env.update(HOME=str(root), PATH=f"{tools}:/usr/bin:/bin",
                   CODEBERG_WEB_USE="false", CODEBERG_MCP_USE="false")
        command = tools / "codeberg"
        command.symlink_to(dist / "bin/codeberg")
        node = dist / "libexec/runtime/bin/node"
        subprocess.run([node, "-e", "if (!AbortSignal.any) process.exit(1)"], env=env, check=True)
        subprocess.run([dist / "libexec/runtime/bin/rg", "--version"], env=env, check=True)
        check_bundled_onnx(dist, env)
        port, web_port = free_port(), free_port()
        with (root / "startup.log").open("w+") as log:
            process = subprocess.Popen([
                command, "--no-vector", "--home", str(root / "data"),
                "--port", port, "--web-port", web_port,
            ], env=env, stdout=log, stderr=log)
            try:
                for _ in range(120):
                    if process.poll() is not None:
                        raise RuntimeError("launcher exited during startup")

                    try:
                        with urllib.request.urlopen(f"http://127.0.0.1:{web_port}/docs", timeout=1) as response:
                            assert response.status == 200
                            assert b"<html" in response.read().lower()
                        break
                    except (urllib.error.URLError, TimeoutError):
                        time.sleep(0.5)

                else:
                    raise RuntimeError("web UI startup timed out")
                check_project(root, port)
                print("Release smoke passed for docs, project creation and symbol lookup")
            except Exception:
                log.seek(0)
                print(log.read(), file=sys.stderr)
                raise
            finally:
                if process.poll() is None:
                    process.send_signal(signal.SIGTERM)
                    try:
                        process.wait(timeout=15)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()


if __name__ == "__main__":
    smoke(str(Path(sys.argv[1]).resolve()))
