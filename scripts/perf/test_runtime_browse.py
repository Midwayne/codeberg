"""Check cross-project isolation and the indexing evidence required for samples."""

import json
import tempfile
import unittest
from pathlib import Path

from scripts.perf.runtime_browse import prepare, validate_load


class BrowseTests(unittest.TestCase):
    def test_same_id_different_contents_and_independent_storage(self):
        with tempfile.TemporaryDirectory() as folder:
            home = Path(folder)
            first, other = prepare(home, 3, 5)
            self.assertEqual(first.name, other.name)
            self.assertNotEqual(first.read_bytes(), other.read_bytes())

            first.unlink()
            self.assertEqual(json.loads(other.read_text())["id"], "seed")

    def test_require_overlapping_search_and_continuous_index_samples(self):
        validate_load([True, True], [2, 3])
        for states, searches in [
            ([True, False, True], [1]),
            ([True], [1]),
            ([True, True], []),
        ]:
            with self.assertRaises(ValueError):
                validate_load(states, searches)
