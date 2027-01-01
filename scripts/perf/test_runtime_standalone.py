import io
import json
import os
import subprocess
import sys
import time
import unittest

from scripts.perf.runtime_standalone import (
    ProcessInfo,
    assert_rollback_parity,
    assert_single_execution_worker,
    assert_zero_node_processes,
    build_store_report,
    collect_descendants,
    collect_stack_descendants,
    find_daemon_process,
    is_execution_worker,
    is_node_process,
    measure_turn_stream,
    summarize_suite,
    summarize_timings,
    validate_completed_stream,
    validate_stopped_stream,
)


class FakeStreamResponse:
    def __init__(self, headers, lines):
        self.headers = headers
        self._stream = io.BytesIO(b"".join(lines))

    def __iter__(self):
        return iter(self._stream)


class ProcessDetectionTests(unittest.TestCase):
    def test_node_process_detection_distinguishes_node_and_execution_workers(self):
        node_cases = [
            ProcessInfo(10, 2, "node", "/usr/bin/node", ("node", "agent/dist/execution.js")),
            ProcessInfo(11, 2, "nodejs", "/usr/bin/nodejs", ("nodejs", "/opt/execution.js")),
            ProcessInfo(12, 2, "node22", "/usr/local/bin/node22", ("node22", "agent/dist/web.js")),
        ]
        non_node_cases = [
            ProcessInfo(2, 1, "codeberg-d", "/opt/bin/codeberg-d", ("codeberg-d",)),
            ProcessInfo(3, 1, "nodectl", "/usr/bin/nodectl", ("nodectl", "execution.js")),
            ProcessInfo(4, 2, "python3", "/usr/bin/python3", ("python3", "execution.js")),
        ]

        for proc in node_cases:
            self.assertTrue(is_node_process(proc), f"expected node process: {proc}")

        for proc in non_node_cases:
            self.assertFalse(is_node_process(proc), f"unexpected node match: {proc}")
            self.assertFalse(is_execution_worker(proc))

        self.assertTrue(is_execution_worker(node_cases[0]))
        self.assertTrue(is_execution_worker(node_cases[1]))
        self.assertFalse(is_execution_worker(node_cases[2]))

    def test_zero_node_and_single_worker_assertions_enforce_process_tree_boundaries(self):
        daemon = ProcessInfo(200, 100, "codeberg-d", "/bin/codeberg-d", ("codeberg-d",))
        exec_worker = ProcessInfo(
            300,
            200,
            "node",
            "/usr/bin/node",
            ("/usr/bin/node", "/repo/agent/dist/execution.js"),
        )
        web_worker = ProcessInfo(
            301,
            100,
            "node",
            "/usr/bin/node",
            ("/usr/bin/node", "/repo/agent/dist/web.js"),
        )
        grandchild_worker = ProcessInfo(
            302,
            250,
            "node",
            "/usr/bin/node",
            ("/usr/bin/node", "/repo/agent/dist/execution.js"),
        )
        helper = ProcessInfo(250, 200, "helper", "/bin/helper", ("helper",))

        assert_zero_node_processes([daemon, helper], "GET /api/sessions")

        with self.assertRaisesRegex(AssertionError, "GET /api/sessions.*300"):
            assert_zero_node_processes([daemon, exec_worker], "GET /api/sessions")

        found = assert_single_execution_worker([daemon, exec_worker], 200, "after cold turn")
        self.assertEqual(found.pid, 300)

        nested = assert_single_execution_worker(
            [daemon, helper, grandchild_worker], 200, "nested execution worker"
        )
        self.assertEqual(nested.pid, 302)

        for invalid_tree in (
            [daemon],
            [daemon, web_worker],
            [daemon, exec_worker, web_worker],
            [
                daemon,
                ProcessInfo(
                    303,
                    100,
                    "node",
                    "/usr/bin/node",
                    ("/usr/bin/node", "/repo/agent/dist/execution.js"),
                ),
            ],
        ):
            with self.assertRaises(AssertionError):
                assert_single_execution_worker(invalid_tree, 200, "check")

    def test_find_daemon_process_requires_unique_codeberg_d(self):
        first = ProcessInfo(200, 100, "codeberg-d", "/bin/codeberg-d", ("codeberg-d",))
        second = ProcessInfo(201, 100, "codeberg-d", "/bin/codeberg-d", ("codeberg-d",))

        self.assertEqual(find_daemon_process([first]).pid, 200)

        with self.assertRaises(ValueError):
            find_daemon_process([])

        with self.assertRaises(ValueError):
            find_daemon_process([first, second])

    def test_live_descendant_collection_tracks_spawned_child_tree(self):
        code = "import sys; print('ready', flush=True); sys.stdin.read()"
        with subprocess.Popen(
            [sys.executable, "-u", "-c", code],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
        ) as child:
            self.assertEqual(child.stdout.readline(), b"ready\n")

            descendants = collect_descendants(os.getpid())
            combined = collect_stack_descendants(os.getpid(), child.pid)
            pids = {proc.pid for proc in descendants}

            self.assertIn(child.pid, pids)
            self.assertEqual(len(combined), len({proc.pid for proc in combined}))
            assert_zero_node_processes(
                [proc for proc in combined if proc.pid == child.pid],
                "python child only",
            )


class StreamAndSummaryTests(unittest.TestCase):
    def test_stream_measurement_and_validation_enforce_sse_contract(self):
        headers = {
            "content-type": "text/event-stream",
            "cache-control": "no-cache",
            "x-vercel-ai-ui-message-stream": "v1",
            "x-accel-buffering": "no",
            "x-codeberg-run": "a" * 32,
            "x-codeberg-status": "running",
        }
        chunks = [
            {"type": "start", "messageId": "m-1"},
            {"type": "start-step"},
            {"type": "text-start", "id": "t-1"},
            {"type": "text-delta", "id": "t-1", "delta": "hello"},
            {"type": "text-end", "id": "t-1"},
            {"type": "finish-step"},
            {"type": "finish"},
        ]
        lines = [f"data: {json.dumps(chunk)}\n\n".encode() for chunk in chunks]
        lines.append(b"data: [DONE]\n\n")

        response = FakeStreamResponse(headers, lines)
        started = time.monotonic() - 0.01
        identifier, recorded, timings = measure_turn_stream(response, started)

        self.assertEqual(identifier, "a" * 32)
        self.assertEqual(recorded, chunks)
        self.assertGreaterEqual(timings["first_token_ms"], 0.0)
        self.assertGreaterEqual(timings["total_ms"], timings["first_token_ms"])

        validate_completed_stream(recorded)
        validate_stopped_stream([{"type": "start"}, {"type": "abort", "reason": "Stopped"}])

        with self.assertRaises(ValueError):
            validate_completed_stream([{"type": "start"}])

        with self.assertRaises(ValueError):
            validate_stopped_stream([{"type": "start"}, {"type": "finish"}])

    def test_timing_and_suite_summary_aggregation(self):
        rounded = summarize_timings({"first_token_ms": 12.3456, "total_ms": 45.6789})
        self.assertEqual(rounded, {"first_token_ms": 12.35, "total_ms": 45.68})

        with self.assertRaises(ValueError):
            summarize_timings({"first_token_ms": -1.0})

        json_report = build_store_report(
            storage="json",
            phase1_ops=["GET /", "GET /api/sessions"],
            cold_turn={"first_token_ms": 120.4, "total_ms": 210.8},
            warm_turn={"first_token_ms": 18.2, "total_ms": 42.6},
            post_idle_turn={"first_token_ms": 115.6, "total_ms": 205.2},
            worker_pids={"cold": 1001, "warm": 1001, "post_idle": 1002},
            idle_reclaim_ms=1620.4,
        )
        sqlite_report = build_store_report(
            storage="sqlite",
            phase1_ops=["GET /", "GET /api/sessions"],
            cold_turn={"first_token_ms": 140.6, "total_ms": 230.2},
            warm_turn={"first_token_ms": 22.8, "total_ms": 48.4},
            post_idle_turn={"first_token_ms": 135.4, "total_ms": 220.8},
            worker_pids={"cold": 2001, "warm": 2001, "post_idle": 2002},
            idle_reclaim_ms=1680.6,
        )

        summary = summarize_suite([json_report, sqlite_report])

        self.assertEqual(summary["stores"], ["json", "sqlite"])
        self.assertEqual(summary["cold_first_token_median_ms"], 130.5)
        self.assertEqual(summary["warm_first_token_median_ms"], 20.5)
        self.assertEqual(summary["post_idle_first_token_median_ms"], 125.5)
        self.assertEqual(summary["idle_reclaim_median_ms"], 1650.5)
        self.assertTrue(summary["all_zero_node_local"])
        self.assertTrue(summary["all_warm_reused"])
        self.assertTrue(summary["all_idle_recycled"])

        with self.assertRaises(ValueError):
            build_store_report(
                storage="json",
                phase1_ops=["GET /"],
                cold_turn={"first_token_ms": 10.0, "total_ms": 20.0},
                warm_turn={"first_token_ms": 5.0, "total_ms": 10.0},
                post_idle_turn={"first_token_ms": 10.0, "total_ms": 20.0},
                worker_pids={"cold": 1001, "warm": 1001, "post_idle": 1001},
                idle_reclaim_ms=1600.0,
            )

    def test_rollback_parity_assertion_catches_title_pin_or_history_drift(self):
        sessions = [
            {"id": "seed", "title": "Renamed", "pinned": True, "archived": True, "turns": 1},
            {"id": "chat", "title": "Standalone", "pinned": False, "archived": False, "turns": 3},
        ]
        records = {
            "seed": {
                "id": "seed",
                "title": "Renamed",
                "titleEdited": True,
                "pinned": True,
                "archived": True,
                "messages": [{"id": "m-0", "role": "user", "parts": []}],
            },
            "chat": {
                "id": "chat",
                "title": "Standalone",
                "messages": [{"id": "u-1", "role": "user", "parts": []}],
            },
        }

        assert_rollback_parity(sessions, list(sessions), records, dict(records))

        drifted_seed = dict(records["seed"], pinned=False)
        with self.assertRaisesRegex(ValueError, "seed"):
            assert_rollback_parity(
                sessions,
                sessions,
                records,
                {"seed": drifted_seed, "chat": records["chat"]},
            )

        with self.assertRaisesRegex(ValueError, "session list"):
            assert_rollback_parity(sessions, sessions[:1], records, records)
