import unittest

from scripts.perf.runtime_processes import summarize
from scripts.perf.runtime_busy import overlap


class ProcessTests(unittest.TestCase):
    def test_totals_include_exited_helpers_but_exclude_browser(self):
        samples = [
            {"launcher": (2, 100, 3), "browser": (4, 300, 9)},
            {"launcher": (4, 110, 6), "browser": (5, 290, 10), "helper1": (1, 50, 2)},
            {"launcher": (5, 90, 9), "browser": (6, 310, 12)},
        ]

        data = summarize(samples)
        self.assertEqual(data["app"]["cpu_s"], 4)
        self.assertEqual(data["app"]["peak_rss"], 160)
        self.assertEqual(data["app"]["final_rss"], 90)
        self.assertEqual(data["app"]["peak_children"], 1)
        self.assertEqual(data["browser"]["cpu_s"], 2)

    def test_job_due_during_concurrent_streams_can_be_admitted_late(self):
        def run(a, b):
            return {"createdAt": a, "finishedAt": b, "status": "completed"}

        records = [run(1, 6), run(2, 10), dict(run(12, 15), requestId="scheduled-0")]
        self.assertEqual(overlap(records, 4), (4, 8))

        with self.assertRaises(ValueError):
            overlap(records, 7)
        with self.assertRaises(ValueError):
            overlap(records[:2], 4)
