"""Check R0-1 against the dispatchers and the sanitized browser capture."""

import os
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
INVENTORY = ROOT / "docs/daemon-runtime-inventory.md"
TRACE = ROOT / "docs/benchmarks/daemon-runtime/R0-1/demo/trace.txt"


def registered_paths():
    # Dynamic suffixes and nested learning handlers still need human review.
    for source in (ROOT / "agent/src/web").rglob("*.ts"):
        if ".test." not in source.name:
            yield from re.findall(r"""['"](/api/[\w/-]+)['"]""", source.read_text())

    for directory in ("api", "web"):
        for source in (ROOT / "backend/src" / directory).rglob("*.rs"):
            if source.name.endswith("_test.rs"):
                continue

            contents = source.read_text()
            yield from re.findall(r'\.route\(\s*"([^"]+)"', contents)
            if directory == "web":
                yield from re.findall(r'"(/api/[\w/-]+)"', contents)


class RuntimeInventory(unittest.TestCase):
    def test_inventory_covers_literal_paths(self):
        documented = set(re.findall(r"`(/[^\s`]+)`", INVENTORY.read_text()))

        missing = {
            path for path in registered_paths() if not path.endswith("/")
        } - documented
        self.assertFalse(missing, sorted(missing))

    def test_browser_journey(self):
        events = Path(os.environ.get("CODEBERG_TRACE", TRACE)).read_text().splitlines()
        milestones = iter(events)

        for expected in (
            "launch",
            "web-ready",
            "GET / 200",
            "GET /api/projects 200",
            "GET /api/sessions 200",
            "row-visible",
            "chat-open",
            "POST /api/chat 200",
            "answer-visible",
            "shutdown",
            "exit 0",
            "answer-persisted",
        ):
            self.assertIn(expected, milestones)

        self.assertIn("node → daemon GET /projects", events)
        self.assertIn("node → daemon POST /resources/clients", events)
        self.assertIn("node → daemon POST /projects/:id/tools/call", events)

        inventory = INVENTORY.read_text()
        for event in events:
            if " /api/" in event:
                _, path, status = event.split()
                self.assertIn(f"`{path}`", inventory)
                self.assertLess(int(status), 400, event)
