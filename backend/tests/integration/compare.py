"""Run both daemons on an isolated fixture. Numeric IDs are local to a run."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request


def capture(binary, home, root, mode):
    home.mkdir()
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = dict(
        os.environ,
        CODEBERG_HOME=str(home),
        CODEBERG_VECTOR="false" if mode=="off" else "true",
        CBERG_MODEL=str(Path(__file__).resolve().parents[1] / "fixtures/embed_worker_mock.py"),
        CBERG_EMBED_WORKER=str(Path(__file__).resolve().parents[1] / "fixtures/embed_worker_mock.py"),
        CBERG_EMBED_BACKEND="mlx",
        CBERG_INDEX_BACKEND="usearch",
        CBERG_INDEX_QUANT="i8" if mode=="off" else mode,
        CODEBERG_HTTP_PORT=str(port),
        CODEBERG_ROOTS=f"repo\t{root}",
        CBERG_INDEX_BIN=str(Path(sys.argv[3]).resolve()),
        CBERG_SOCKET=str(home / "socket"),
        CBERG_INDEX_PATH=str(home / "idx"),
    )

    def request(route, data=None):
        body = json.dumps(data).encode() if data else None
        with urllib.request.urlopen(
            f"http://127.0.0.1:{port}/{route}", body, timeout=5
        ) as response:
            return json.load(response)

    def tool(tool_name, **args):
        return request("tools/call", {"name": tool_name, "args": args})["result"]

    proc = subprocess.Popen([binary], env=env)
    try:
        for _ in range(150):
            if proc.poll() is not None:
                raise RuntimeError("daemon exited during bootstrap")
            try:
                health = request("health")
                if health.get("ready") and not health.get("indexing"):
                    break
            except OSError:
                pass
            time.sleep(0.1)
        else:
            raise TimeoutError("indexing timed out")

        project = request("projects")["defaultId"]
        result = {"project": project, "health": request(f"projects/{project}/health")["repos"]}
        for file in ("example.go", "example.py", "README.md"):
            result[file] = tool("file_outline", path=file, repo="repo")
        for command in [
            "cat README.md | sed -n '1,2{s/#/X/g;p;}'",
            "rg -l 'func Add' | sort -ru",
            "grep -in main example.go | cut -d: -f1",
            "cat example.go | head -n2 | tail -1",
            "cat example.go | grep absent | wc -l",
            "sort -nr -k 2,2 README.md | uniq -c",
        ]:
            result[command] = tool("pipe", command=command)
        result["sed"] = tool("sed", path="README.md", script="1,2{y/HI/hi/;p;}", quiet=True)
        result["lookup"] = tool("find_symbol", name="add")
        result["chunk"] = tool("get_chunk", repo="repo", id=result["lookup"][0]["id"])
        result["graph"] = tool("search_graph", name="Add")
        result["file"] = tool("search_graph", name="example.go")
        result["calls"] = tool("trace_path", name="Main", direction="out")
        result["members"] = tool("trace_path", name="Thing", edge_kind="contains")
        result["definitions"] = tool("trace_path", name="example.go", edge_kind="defines")
        result["refs"] = tool("find_references", symbol="Add")
        if mode == "off":
            result["inheritance"] = tool("trace_path", name="Derived", edge_kind="inherits")
            result["callback"] = tool("trace_path", name="Register", edge_kind="references")
        if mode != "off":
            result["semantic"] = request("search?q=Add&kind=function&k=2")
            result["hybrid"] = tool("hybrid_search", query="Add", k=2)
        return result
    finally:
        proc.terminate()
        proc.wait(timeout=10)


def normalize(value):
    if isinstance(value, dict):
        return {k: normalize(v) for k, v in value.items() if k not in ("id", "src", "dst")}
    if isinstance(value, list):
        return [normalize(item) for item in value]
    return round(value, 5) if isinstance(value, float) else value


def main():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "repo"
        root.mkdir()
        (root / "example.go").write_text(
            "package app\nfunc Add(a,b int) int { return a+b }\nfunc Main(){ Add(1,2) }\n"
        )
        (root / "example.py").write_text("class Thing:\n    def method(self):\n        return 0\n")
        (root / "README.md").write_text("# Intro\n## Install\nHello\n")
        for mode in ("i8", "f32", "off"):
            if mode == "off":
                (root / "base.py").write_text("class Base: pass\nclass Derived(Base): pass\n")
                (root / "callback.go").write_text(
                    "package app\nfunc Handler() {}\nfunc Register() { use(Handler) }\n"
                )
            legacy = normalize(capture(sys.argv[1], Path(tmp) / f"legacy-{mode}", root, mode))
            rust = normalize(capture(sys.argv[2], Path(tmp) / f"rust-{mode}", root, mode))
            for key, expected in legacy.items():
                if rust[key] != expected:
                    raise AssertionError(f"{key}: {rust[key]} != {expected}")
            print(f"{mode} passed {len(legacy)} comparisons")


if __name__ == "__main__":
    main()
