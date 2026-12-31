"""Keep a second answer from masking a replay or damaged first turn."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from scripts.perf.runtime_citation_answer import check_follow_up
from scripts.perf.runtime_citation_first import observe_finding
from scripts.perf.runtime_citations import fixture


class FollowUpTest(unittest.TestCase):
    def test_rejects_a_reused_run_or_rewritten_history_with_four_messages(self):
        history = [{"id": "input"}, {"id": "answer"}]
        before = {"serverRunId": "first", "messages": history}
        after = {
            "serverRunId": "second",
            "messages": history + [{"id": "question"}, {"id": "reply"}],
        }
        check_follow_up(before, after)

        with self.assertRaises(ValueError):
            check_follow_up(before, after | {"serverRunId": "first"})

        replaced = [{"id": "replacement"}, *after["messages"][1:]]
        with self.assertRaises(ValueError):
            check_follow_up(before, after | {"messages": replaced})


class FindingTest(unittest.TestCase):
    def test_rejects_missing_or_closed_watches_and_changed_findings(self):
        with TemporaryDirectory() as tmp:
            home = Path(tmp)
            fixture(home)
            verify = observe_finding(home)
            marker = home / "citation-watch"

            with self.assertRaises(ValueError):
                verify()

            marker.write_text("open\nclose\n")
            with self.assertRaises(ValueError):
                verify()

            marker.write_text("open\n")
            verify()

            record = next(home.glob("projects/*/learning/knowledge/flows/sample.md"))
            record.write_text("changed")
            with self.assertRaises(ValueError):
                verify()
