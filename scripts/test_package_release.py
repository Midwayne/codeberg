"""Verify release packaging fails loudly when required ripgrep (rg) is absent."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

PACKAGE_SCRIPT = Path(__file__).resolve().parent / "package-release.sh"


class PackageReleaseTest(unittest.TestCase):
    def test_fails_nonzero_when_rg_is_missing_from_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            tools = root / "tools"
            tools.mkdir()

            for cmd in ("bash", "uname", "tr", "mkdir", "cp", "dirname", "pwd"):
                found = shutil.which(cmd)
                if found:
                    (tools / cmd).symlink_to(found)

            dist = root / "dist"
            dist.mkdir()
            output = root / "out"

            env = {
                **os.environ,
                "PATH": str(tools),
            }

            result = subprocess.run(
                [str(tools / "bash"), str(PACKAGE_SCRIPT), str(dist), str(output)],
                env=env,
                capture_output=True,
                text=True,
            )

            self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("Missing required ripgrep (rg) on PATH", result.stderr)
            self.assertFalse(list(output.glob("*.tar.gz")))


if __name__ == "__main__":
    unittest.main()
