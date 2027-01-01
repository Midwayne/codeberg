#!/usr/bin/env python3
"""Compare native in-process execution vs legacy Node worker in demo mode."""

import argparse
import http.client
import json
import os
import shutil
import signal
import socket
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


def wait_ready(port: int, timeout_s: float = 15.0) -> None:
    deadline = time.monotonic() + timeout_s
    while time.monotonic() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.25):
                return
        except OSError:
            time.sleep(0.03)
    raise RuntimeError(f"codeberg-d did not listen on port {port} within {timeout_s}s")


def read_proc_tree(root_pid: int) -> tuple[list[int], int]:
    """Returns (node_descendant_pids, total_rss_kib) using /proc on Linux."""
    children: dict[int, list[int]] = {}
    rss_by_pid: dict[int, int] = {}
    names: dict[int, str] = {}

    proc = Path("/proc")
    if not proc.is_dir():
        return ([], 0)

    for entry in proc.iterdir():
        if not entry.name.isdigit():
            continue
        pid = int(entry.name)
        try:
            status = (entry / "status").read_text(encoding="utf-8", errors="ignore")
        except OSError:
            continue

        name = ""
        ppid = 0
        rss = 0
        zombie = False
        for line in status.splitlines():
            if line.startswith("Name:"):
                name = line.split(":", 1)[1].strip()
            elif line.startswith("State:"):
                zombie = line.split(":", 1)[1].strip().startswith("Z")
            elif line.startswith("PPid:"):
                ppid = int(line.split(":", 1)[1].strip())
            elif line.startswith("VmRSS:"):
                rss = int(line.split(":", 1)[1].strip().split()[0])

        if zombie:
            continue

        children.setdefault(ppid, []).append(pid)
        rss_by_pid[pid] = rss
        names[pid] = name.lower()

    stack = [root_pid]
    seen = {root_pid}
    node_pids: list[int] = []
    total_rss = rss_by_pid.get(root_pid, 0)

    while stack:
        cur = stack.pop()
        for child in children.get(cur, []):
            if child in seen:
                continue
            seen.add(child)
            total_rss += rss_by_pid.get(child, 0)
            name = names.get(child, "")
            if name in ("node", "nodejs") or name.startswith("node"):
                node_pids.append(child)
            stack.append(child)

    return (sorted(node_pids), total_rss)


def post_json(port: int, path: str, payload: dict) -> tuple[int, str]:
    body = json.dumps(payload).encode("utf-8")
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    try:
        conn.request(
            "POST",
            path,
            body=body,
            headers={
                "Host": f"127.0.0.1:{port}",
                "Origin": f"http://127.0.0.1:{port}",
                "Content-Type": "application/json",
            },
        )
        resp = conn.getresponse()
        text = resp.read().decode("utf-8", errors="replace")
        return resp.status, text
    finally:
        conn.close()


def get_json(port: int, path: str) -> dict:
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=15)
    try:
        conn.request("GET", path, headers={"Host": f"127.0.0.1:{port}"})
        resp = conn.getresponse()
        return json.loads(resp.read().decode("utf-8"))
    finally:
        conn.close()


def run_trial(binary: Path, bundle: Path, engine: str) -> dict:
    with tempfile.TemporaryDirectory(prefix=f"codeberg-bench-{engine}-") as tmp:
        root = Path(tmp)
        repo = root / "repo"
        home = root / "home"
        repo.mkdir()
        (repo / "sample.rs").write_text(
            'pub fn bench_needle_symbol() -> &\'static str { "bench-hit" }\n',
            encoding="utf-8",
        )

        port = free_port()
        env = os.environ.copy()
        env.update(
            {
                "CODEBERG_HOME": str(home),
                "CODEBERG_ROOTS": f"repo\t{repo}",
                "CODEBERG_HTTP_PORT": "0",
                "CODEBERG_VECTOR": "OFF",
                "CODEBERG_DEMO_AGENT": "1",
                "CODEBERG_DEMO_DELAY_MS": "0",
                "CODEBERG_EXECUTION_ENGINE": engine,
            }
        )
        if engine == "node":
            node_bin = shutil.which("node")
            if not node_bin:
                raise RuntimeError("node binary not found on PATH")
            env["CODEBERG_NODE_BIN"] = node_bin
            env["CODEBERG_EXECUTION_SCRIPT"] = str(bundle)
        else:
            env.pop("CODEBERG_EXECUTION_SCRIPT", None)
            env.pop("CODEBERG_NODE_BIN", None)

        proc = subprocess.Popen(
            [str(binary), "--web-standalone-v1", str(port)],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        try:
            wait_ready(port)
            peak_rss_kib = 0
            max_nodes = 0

            def sample() -> None:
                nonlocal peak_rss_kib, max_nodes
                nodes, rss = read_proc_tree(proc.pid)
                max_nodes = max(max_nodes, len(nodes))
                peak_rss_kib = max(peak_rss_kib, rss)

            # 1. Cold first chat turn (plain).
            t0 = time.perf_counter()
            status, body = post_json(
                port,
                "/api/chat",
                {
                    "id": "bench-plain",
                    "requestId": "cold-1",
                    "messages": [
                        {
                            "id": "u1",
                            "role": "user",
                            "parts": [{"type": "text", "text": "plain cold start check"}],
                        }
                    ],
                },
            )
            cold_ms = (time.perf_counter() - t0) * 1000.0
            if status != 200 or "data: [DONE]" not in body:
                raise RuntimeError(f"{engine} cold turn failed ({status})")
            sample()

            # 2. Warm follow-up turn.
            saved = get_json(port, "/api/sessions/bench-plain")
            follow_up = list(saved["messages"])
            follow_up.append(
                {
                    "id": "u2",
                    "role": "user",
                    "parts": [{"type": "text", "text": "plain warm follow up"}],
                }
            )
            t1 = time.perf_counter()
            status, body = post_json(
                port,
                "/api/chat",
                {
                    "id": "bench-plain",
                    "requestId": "warm-2",
                    "messages": follow_up,
                },
            )
            warm_ms = (time.perf_counter() - t1) * 1000.0
            if status != 200 or "data: [DONE]" not in body:
                raise RuntimeError(f"{engine} warm turn failed ({status})")
            sample()

            # 3. Tool-call turn (grep against indexed temp repo).
            t2 = time.perf_counter()
            status, body = post_json(
                port,
                "/api/chat",
                {
                    "id": "bench-tool",
                    "requestId": "tool-3",
                    "messages": [
                        {
                            "id": "u3",
                            "role": "user",
                            "parts": [{"type": "text", "text": "find bench_needle_symbol"}],
                        }
                    ],
                },
            )
            tool_ms = (time.perf_counter() - t2) * 1000.0
            if status != 200 or "data: [DONE]" not in body:
                raise RuntimeError(f"{engine} tool turn failed ({status})")
            sample()

            return {
                "cold_ms": round(cold_ms, 2),
                "warm_ms": round(warm_ms, 2),
                "tool_ms": round(tool_ms, 2),
                "peak_rss_mib": round(peak_rss_kib / 1024.0, 2),
                "node_children": max_nodes,
            }
        finally:
            proc.send_signal(signal.SIGTERM)
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=5)


def summarize(rows: list[dict]) -> dict:
    keys = ["cold_ms", "warm_ms", "tool_ms", "peak_rss_mib", "node_children"]
    summary = {}
    for key in keys:
        vals = [row[key] for row in rows]
        summary[key] = {
            "median": round(statistics.median(vals), 2),
            "min": round(min(vals), 2),
            "max": round(max(vals), 2),
        }
    return summary


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default="target/release/codeberg-d")
    parser.add_argument("--bundle", default="agent/dist/execution.js")
    parser.add_argument("--trials", type=int, default=5)
    args = parser.parse_args()

    binary = Path(args.binary).resolve()
    bundle = Path(args.bundle).resolve()

    if not binary.is_file():
        raise FileNotFoundError(f"release binary not found: {binary}")
    if not bundle.is_file():
        raise FileNotFoundError(f"Node execution bundle not found: {bundle}")

    results: dict[str, list[dict]] = {"native": [], "node": []}

    for idx in range(args.trials):
        order = ("native", "node") if idx % 2 == 0 else ("node", "native")
        for engine in order:
            row = run_trial(binary, bundle, engine)
            results[engine].append(row)

    report = {
        "trials": args.trials,
        "native": {"summary": summarize(results["native"]), "runs": results["native"]},
        "node": {"summary": summarize(results["node"]), "runs": results["node"]},
    }
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
