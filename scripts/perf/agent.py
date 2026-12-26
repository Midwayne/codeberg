"""Run the TS client against an isolated release daemon with deterministic embeddings."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

from daemon import Daemon

ROOT = Path(__file__).resolve().parents[2]


def replay(env):
    result = subprocess.run(["npx", "vitest", "run", "replay-load.test", "--reporter", "verbose"],
                            env=env, cwd=ROOT / "agent", stdout=subprocess.PIPE, text=True, check=True)
    rows = [json.loads(line.split("LOAD ", 1)[1]) for line in result.stdout.splitlines() if "LOAD {" in line]
    assert len(rows) == 15, result.stdout
    return rows


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--load", type=Path, help="write Linux load replay JSON to this path")
    parser.add_argument("--journal", action="store_true", help="include durable web journal writes in --load")
    args = parser.parse_args()
    if args.journal and not args.load:
        parser.error("--journal requires --load")
    binary = ROOT / "target" / "release" / "codeberg-d"
    with tempfile.TemporaryDirectory() as folder:
        repo = Path(folder) / "repo"
        repo.mkdir()
        for i in range(16):
            (repo / f"file{i}.rs").write_text(f"fn needle_{i}() {{}}\n")
        (repo / "large.txt").write_text("large payload for read_file\n" * 2000)

        with Daemon(binary, repo, Path(folder) / "home", embed_ms=2 if args.load else 0) as daemon:
            daemon.wait_for(lambda: (daemon.health() or {}).get("ready"), timeout=60)
            env = dict(os.environ, CODEBERG_HOME=str(daemon.home),
                       CODEBERG_AGENT_WORKER=str(binary),
                       AGENT_REPLAY_URL=f"http://127.0.0.1:{daemon.port}")
            if args.load:
                env.update(AGENT_LOAD_JOURNAL=str(int(args.journal)),
                           AGENT_LOAD_URL=env["AGENT_REPLAY_URL"], AGENT_LOAD_PID=str(daemon.process.pid))
                idle = replay(env)
                for i in range(500):
                    (repo / f"load{i}.rs").write_text("".join(
                        f"fn loaded_{i}_{j}() {{}}\n" for j in range(10)))
                daemon.wait_for(lambda: (daemon.health() or {}).get("indexing"), timeout=30)
                busy = replay(env)
                if any(row["indexing"] != 4 for row in busy) or any(row["indexing"] for row in idle):
                    raise RuntimeError("Indexing did not match the intended workload throughout the replay")
                args.load.write_text(json.dumps(dict(idle=idle, busy=busy), indent=2) + "\n")
                return
            subprocess.run(["npx", "vitest", "run", "replay-daemon.test",
                            "--reporter", "verbose"], env=env, cwd=ROOT / "agent", check=True)


if __name__ == "__main__":
    main()
