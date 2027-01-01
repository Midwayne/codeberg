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

    def test_private_socket_routes_have_distinct_inventory_entries(self):
        rust = ROOT / "backend/src"
        agent = ROOT / "agent/src/web"
        methods = set()
        for source in (rust / "web/writer.rs", rust / "tool_settings/protocol.rs"):
            methods.update(
                (verb.upper(), path)
                for path, verb in re.findall(
                    r'\.route\(\s*"([^"]+)",\s*(\w+)\(', source.read_text()
                )
            )

        callback = (rust / "tool_settings/controls.rs").read_text()
        methods.update(
            (verb.upper(), path)
            for verb, path in re.findall(r'Request::(\w+)\("([^"]+)"\)', callback)
        )

        clients = (
            agent / "model-selection/writer.ts",
            agent / "tools/private-settings.ts",
            agent / "tools/browser-cancellation.ts",
        )
        peer_methods = set()
        for client in clients:
            source = client.read_text()
            (path,) = re.findall(r"(?:path:|request.url !==)\s*'(/[^']+)'", source)
            (verb,) = re.findall(r"(?:method:|request.method !==)\s*'([A-Z]+)'", source)
            peer_methods.add((verb, path))

        self.assertEqual(peer_methods, methods)

        audit = INVENTORY.read_text().split("## Launch through shutdown")[0]
        entries = set(re.findall(r"(\w+) `(/[^\s`]+)`", audit))
        self.assertFalse(methods - entries, sorted(methods - entries))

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
