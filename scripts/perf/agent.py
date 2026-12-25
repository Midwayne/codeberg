"""Run the TS client against an isolated release daemon with deterministic embeddings."""
import os
from pathlib import Path
import subprocess
import tempfile

from daemon import Daemon

ROOT = Path(__file__).resolve().parents[2]


def main():
    binary = ROOT / "target" / "release" / "codeberg-d"
    with tempfile.TemporaryDirectory() as folder:
        repo = Path(folder) / "repo"
        repo.mkdir()
        for i in range(16):
            (repo / f"file{i}.rs").write_text(f"fn needle_{i}() {{}}\n")
        (repo / "large.txt").write_text("large payload for read_file\n" * 2000)

        with Daemon(binary, repo, Path(folder) / "home") as daemon:
            daemon.wait_for(lambda: (daemon.health() or {}).get("ready"), timeout=60)
            env = dict(os.environ, CODEBERG_HOME=str(daemon.home),
                       CODEBERG_AGENT_WORKER=str(binary),
                       AGENT_REPLAY_URL=f"http://127.0.0.1:{daemon.port}")
            subprocess.run(["npx", "vitest", "run", "replay-daemon.test",
                            "--reporter", "verbose"], env=env, cwd=ROOT / "agent", check=True)


if __name__ == "__main__":
    main()
