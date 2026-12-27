import json
import tempfile
import unittest
from pathlib import Path

from scripts.perf.runtime_matrix import prepare, verify_home


class MatrixTests(unittest.TestCase):
    def test_legacy_fixture_requires_a_completed_move(self):
        with tempfile.TemporaryDirectory() as directory:
            home = Path(directory)
            store = prepare("legacy", home, None, 3, 5)
            self.assertFalse(store.exists())
            self.assertEqual(len(list((home / "web-sessions").glob("*.json"))), 3)
            with self.assertRaises(ValueError):
                verify_home("legacy", home, store)

    def test_catalog_has_distinct_projects_and_preserves_default(self):
        with tempfile.TemporaryDirectory() as directory:
            home = Path(directory)
            prepare("catalog", home, None, 1, 1, projects=12)
            catalog = json.loads((home / "projects.json").read_text())

            self.assertEqual(len({p["directory"] for p in catalog["projects"]}), 12)
            self.assertEqual(len({p["id"] for p in catalog["projects"]}), 12)
            self.assertEqual(catalog["defaultId"], catalog["projects"][0]["id"])
