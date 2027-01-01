import unittest

from scripts.perf.runtime_contract import check_headers
from scripts.perf.runtime_protocol import check_worker


class ContractTests(unittest.TestCase):
    def test_headers_allow_extra_fields_but_require_contract_values(self):
        check_headers(
            {"cache-control": "no-store", "date": "varies"},
            {"cache-control": "no-store"},
        )
        for actual in ({}, {"cache-control": "public"}):
            with self.assertRaises(ValueError):
                check_headers(actual, {"cache-control": "no-store"})

    def test_worker_protocol_rejects_boolean_and_unknown_versions(self):
        for value in (None, True, 0, 2, "1"):
            with self.assertRaises(ValueError):
                check_worker({"backend": "rust", "agent_worker": value})
