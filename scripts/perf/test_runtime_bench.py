"""Invariants for launch fixtures and paired measurements."""

import json
import tempfile
import unittest
from pathlib import Path

from scripts.perf.runtime_fixture import fixture
from scripts.perf.runtime_bench import summarize


class RuntimeBench(unittest.TestCase):
    def test_seed_is_newest_and_all_chats_have_requested_history(self):
        with tempfile.TemporaryDirectory() as directory:
            seed = fixture(Path(directory), chats=3, inputs=5)
            chats = [
                json.loads(path.read_text()) for path in seed.parent.glob("*.json")
            ]

        self.assertEqual(len(chats), 3)
        self.assertEqual(max(chats, key=lambda chat: chat["updatedAt"])["id"], "seed")
        for chat in chats:
            self.assertEqual(len(chat["messages"]), 5)
            self.assertEqual(len({message["id"] for message in chat["messages"]}), 5)

    def test_noise_uses_matched_pairs_regardless_of_execution_order(self):
        rows = [
            {"pair": pair, "build": label, "ms": {"row": value}}
            for pair, label, value in [
                (1, "A", 100),
                (1, "B", 105),
                (2, "B", 200),
                (2, "A", 230),
                (3, "A", 150),
                (3, "B", 160),
            ]
        ]

        row = summarize(rows)["row"]
        self.assertEqual(row["delta_median"], 5)
        self.assertEqual(row["absolute_delta_median"], 10)
        self.assertEqual(row["absolute_delta_max"], 30)

        with self.assertRaises(ValueError):
            summarize(rows[:-1])
