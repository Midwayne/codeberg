"""Keep a second answer from masking a replay or damaged first turn."""

import unittest

from scripts.perf.runtime_citation_answer import check_follow_up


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
