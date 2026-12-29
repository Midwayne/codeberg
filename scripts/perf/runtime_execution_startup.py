"""Probe startup and shutdown failures with disposable Node scripts."""

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import psutil

PRELUDE = """
import { writeFileSync } from 'node:fs';

writeFileSync(new URL('./pid', import.meta.url), String(process.pid));
console.error('private fixture diagnostic');
if (process.env.PROBE_SENTINEL || process.env.HOME !== process.cwd()) process.exit(2);
"""
READY = 'console.log(JSON.stringify({version: 1, type: "ready"}));'
HANG = "setInterval(() => {}, 1000);"


def check(probe, node, bundle, success):
    completed = subprocess.run(
        [probe, node, bundle],
        capture_output=True,
        env=dict(os.environ, PROBE_SENTINEL="private"),
        timeout=12,
    )

    assert completed.returncode == (0 if success else 1), completed.returncode
    assert b"private" not in completed.stdout + completed.stderr


def replay(probe, node, bundle):
    check(probe, node, bundle, True)

    for script, expected in [
        (READY + "process.stdin.resume();", True),
        ("process.exit(1);", False),
        ("console.log('private malformed reply');", False),
        (READY.replace("version: 1", "version: 2"), False),
        ("process.stdout.write('x'.repeat(65537));" + HANG, False),
        (HANG, False),
        (READY + HANG, False),
        (READY + "console.log('private extra frame');", False),
        (READY + "process.exitCode = 1;", False),
    ]:
        with tempfile.TemporaryDirectory() as directory:
            fixture = Path(directory) / "worker.mjs"
            fixture.write_text(PRELUDE + script)

            check(probe, node, fixture, expected)
            pid = int((fixture.parent / "pid").read_text())
            assert not psutil.pid_exists(pid), "unreaped child"


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("enable assertions")

    replay(
        Path(sys.argv[1]).resolve(), shutil.which("node"), Path(sys.argv[2]).resolve()
    )
    print("startup replay passed")
