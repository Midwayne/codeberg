import unittest

from scripts.perf.runtime_faults import verify_recovery


class RecoveryTests(unittest.TestCase):
    def test_replayed_suffix_must_match_and_only_one_run_may_exist(self):
        events = [{"type": "start"}, {"type": "finish"}]
        verify_recovery(events, events[:1], events[1:], ["one"])

        for suffix, runs in [
            ([], ["one"]),
            (events, ["one"]),
            (events[1:], ["one", "two"]),
        ]:
            with self.assertRaises(ValueError):
                verify_recovery(events, events[:1], suffix, runs)
