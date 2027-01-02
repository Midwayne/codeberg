#!/usr/bin/env python3
"""Start a relocated pure-Rust release and verify zero Node binaries/processes."""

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


def check_no_node_binaries(dist):
    """Release tarballs must not bundle any Node.js executable."""
    matches = sorted(
        str(path.relative_to(dist))
        for path in dist.rglob("*")
        if path.is_file() and path.name.lower() in ("node", "node.exe")
    )
    if matches:
        raise RuntimeError(f"release must not bundle Node binaries: {', '.join(matches)}")


def check_single_web_build(dist):
    """Every entry bundle shipped must be the one index.html loads; a leftover
    from an earlier build doubles the web UI's size in the download."""
    web = dist / "libexec/web-ui/dist"
    loaded = set(re.findall(r'assets/(index-[^"]+)', (web / "index.html").read_text()))
    shipped = {path.name for path in (web / "assets").glob("index-*")}
    stale = sorted(shipped - loaded)
    if stale:
        raise RuntimeError(f"release ships web UI bundles from an earlier build: {', '.join(stale)}")


def descendant_processes(root_pid):
    """Return (pid, comm, args) tuples for root_pid and all descendants."""
    output = subprocess.check_output(["ps", "-eo", "pid=,ppid=,comm=,args="], text=True)
    children = {}
    info = {}
    for line in output.splitlines():
        parts = line.strip().split(None, 3)
        if len(parts) < 3:
            continue

        pid, ppid, comm = int(parts[0]), int(parts[1]), parts[2]
        args = parts[3] if len(parts) > 3 else ""
        children.setdefault(ppid, []).append(pid)
        info[pid] = (comm, args)

    seen = []
    stack = [root_pid]
    while stack:
        current = stack.pop()
        if current in info:
            comm, args = info[current]
            seen.append((current, comm, args))

        stack.extend(children.get(current, []))

    return seen


def check_zero_node_processes(root_pid):
    """Verify no Node child process was spawned by the running release."""
    node_pattern = re.compile(r"^node(js|\d+)?(\.exe)?$", re.IGNORECASE)
    found = [
        f"{pid}:{comm} ({args})"
        for pid, comm, args in descendant_processes(root_pid)
        if node_pattern.match(Path(comm).name)
    ]
    if found:
        raise RuntimeError(f"unexpected Node child processes running: {', '.join(found)}")


def check_project(root, port):
    source = root / "source"
    source.mkdir()
    (source / "lib.rs").write_text("pub fn demo() {}")

    def request(path, body=None):
        data = json.dumps(body).encode() if body else None
        req = urllib.request.Request(
            f"http://127.0.0.1:{port}/projects{path}",
            data,
            {"Content-Type": "application/json"},
        )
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
        if not path.exists() and binary == "cberg-index":
            continue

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
        check_no_node_binaries(dist)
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

        rg = dist / "libexec/bin/rg"
        if rg.exists():
            subprocess.run([rg, "--version"], env=env, check=True)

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

                check_zero_node_processes(process.pid)
                check_project(root, port)
                check_zero_node_processes(process.pid)
                print("Release smoke passed for zero Node, docs, project creation and symbol lookup")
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
