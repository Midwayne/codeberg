"""Probe startup and shutdown failures with disposable Node scripts."""

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import psutil

PRELUDE = """
import { appendFileSync, readFileSync } from 'node:fs';

appendFileSync(new URL('./pid', import.meta.url), String(process.pid) + "\\n");
console.error('private fixture diagnostic');
if (process.env.PROBE_SENTINEL || process.env.HOME !== process.cwd()) process.exit(2);
"""
READY = 'console.log(JSON.stringify({version: 1, type: "ready"}));'
HANG = "setInterval(() => {}, 1000);"


def check(probe, node, bundle, success, *flags):
    completed = subprocess.run(
        [probe, node, bundle, *flags],
        capture_output=True,
        env=dict(os.environ, PROBE_SENTINEL="private"),
        timeout=22,
    )

    assert completed.returncode == (0 if success else 1), completed.returncode
    assert b"private" not in completed.stdout + completed.stderr


def replay(probe, node, bundle):
    check(probe, node, bundle, True)
    check(probe, node, bundle, True, "--race")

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
            check_starts(fixture, 1)

    for fail_first, expected in [
        ("", True),
        (
            "if (readFileSync(new URL('./pid', import.meta.url), 'utf8').trim().split('\\n').length === 1) process.exit(1);",
            True,
        ),
        ("process.exit(1);", False),
    ]:
        with tempfile.TemporaryDirectory() as directory:
            fixture = Path(directory) / "worker.mjs"
            fixture.write_text(PRELUDE + fail_first + READY + "process.stdin.resume();")

            check(probe, node, fixture, expected, "--race")
            check_starts(fixture, 2 if fail_first else 1)


def check_starts(fixture, count):
    pids = (fixture.parent / "pid").read_text().splitlines()
    assert len(pids) == count, "incorrect number of child launches"
    assert not any(psutil.pid_exists(int(pid)) for pid in pids), "unreaped child"


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("enable assertions")

    replay(
        Path(sys.argv[1]).resolve(), shutil.which("node"), Path(sys.argv[2]).resolve()
    )
    print("startup replay passed")
