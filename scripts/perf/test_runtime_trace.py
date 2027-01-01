"""Validate the worker counter against actual child starts."""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


class TraceTest(unittest.TestCase):
    def test_worker_starts_are_counted_once_without_private_arguments(self):
        preload = Path(__file__).with_name("runtime_trace.mjs").resolve()
        with tempfile.TemporaryDirectory() as temp:
            home = Path(temp)
            (home / "codeberg-d").symlink_to(shutil.which("true"))
            subprocess.run(
                [
                    "node",
                    "--import",
                    preload.as_uri(),
                    "-e",
                    """
                    const { spawn } = require('node:child_process');
                    for (const flag of ['--capabilities', '--agent-worker', '--other']) {
                      spawn('./codeberg-d', [flag, 'private']);
                    }
                    spawn('true', ['--agent-worker']);
                    """,
                ],
                check=True,
                cwd=home,
                env={"HOME": temp, "PATH": os.environ["PATH"]},
            )

            self.assertCountEqual(
                (home / "node.trace").read_text().splitlines(),
                [
                    "node → codeberg-d --capabilities",
                    "node → codeberg-d --agent-worker",
                ],
            )
