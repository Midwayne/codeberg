"""Verify standalone Rust browser runtime: zero-Node local ops, lazy worker, idle reclaim, and rollback."""

import argparse
import json
import re
import statistics
import time
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

import psutil

from .runtime_api import events, read, request
from .runtime_contract import STREAM, check_headers, run_id
from .runtime_fixture import PROJECT, ROOT, TITLE, browser_url, fixture, launch
from .runtime_matrix import sqlite_store

NODE_BINARY_RE = re.compile(r"^(?:node(?:\d+(?:\.\d+)*)?|nodejs)(?:\.exe)?$")
DEFAULT_IDLE_MS = 1500
DEFAULT_STORES = ("json", "sqlite")
RENAMED_TITLE = "Standalone renamed"


@dataclass(frozen=True)
class ProcessInfo:
    pid: int
    ppid: int
    name: str
    exe: str
    cmdline: tuple[str, ...]


def is_node_process(proc: ProcessInfo) -> bool:
    candidates = [proc.name.lower()]
    if proc.exe:
        candidates.append(Path(proc.exe).name.lower())

    return any(NODE_BINARY_RE.fullmatch(candidate) for candidate in candidates)


def is_execution_worker(proc: ProcessInfo) -> bool:
    if not is_node_process(proc):
        return False

    return any(Path(arg).name == "execution.js" for arg in proc.cmdline)


def collect_descendants(root_pid: int) -> list[ProcessInfo]:
    root = psutil.Process(root_pid)
    descendants: list[ProcessInfo] = []

    for child in root.children(recursive=True):
        try:
            if child.status() == psutil.STATUS_ZOMBIE:
                continue

            descendants.append(
                ProcessInfo(
                    pid=child.pid,
                    ppid=child.ppid(),
                    name=child.name(),
                    exe=child.exe(),
                    cmdline=tuple(child.cmdline()),
                )
            )
        except (psutil.NoSuchProcess, psutil.AccessDenied, ProcessLookupError, FileNotFoundError):
            continue

    return descendants


def collect_stack_descendants(launcher_pid: int, daemon_pid: int | None = None) -> list[ProcessInfo]:
    seen: dict[int, ProcessInfo] = {}

    for root_pid in (launcher_pid, daemon_pid):
        if root_pid is None:
            continue

        try:
            for proc in collect_descendants(root_pid):
                seen[proc.pid] = proc
        except (psutil.NoSuchProcess, psutil.AccessDenied, ProcessLookupError):
            if root_pid == launcher_pid:
                raise

    return list(seen.values())


def find_daemon_process(descendants) -> ProcessInfo:
    daemons = [
        proc
        for proc in descendants
        if proc.name == "codeberg-d" or (proc.exe and Path(proc.exe).name == "codeberg-d")
    ]

    if len(daemons) != 1:
        raise ValueError(f"expected exactly 1 codeberg-d process, found {len(daemons)}: {daemons}")

    return daemons[0]


def find_node_processes(descendants) -> list[ProcessInfo]:
    return [proc for proc in descendants if is_node_process(proc)]


def is_descendant_of(proc: ProcessInfo, ancestor_pid: int, descendants) -> bool:
    parent_by_pid = {item.pid: item.ppid for item in descendants}
    current = proc.ppid
    visited = {proc.pid}

    while current and current not in visited:
        if current == ancestor_pid:
            return True

        visited.add(current)
        current = parent_by_pid.get(current, 0)

    return False


def assert_zero_node_processes(descendants, step: str) -> None:
    nodes = find_node_processes(descendants)
    if nodes:
        summary = ", ".join(f"pid={item.pid} cmd={list(item.cmdline)}" for item in nodes)
        raise AssertionError(f"unexpected node process during {step}: {summary}")


def assert_single_execution_worker(descendants, daemon_pid: int, step: str) -> ProcessInfo:
    nodes = find_node_processes(descendants)
    if len(nodes) != 1:
        summary = ", ".join(f"pid={item.pid} cmd={list(item.cmdline)}" for item in nodes)
        raise AssertionError(f"expected 1 execution node worker at {step}, found {len(nodes)}: {summary}")

    worker = nodes[0]
    if not is_execution_worker(worker):
        raise AssertionError(f"node child at {step} is not execution.js: {worker}")

    if not is_descendant_of(worker, daemon_pid, descendants):
        raise AssertionError(
            f"execution worker pid={worker.pid} at {step} is not under daemon pid={daemon_pid}"
        )

    return worker


def verify_port_owners(launcher_pid: int, daemon_port: int, web_port: int, expected_web_owner: str) -> None:
    parent = psutil.Process(launcher_pid)
    expected = {daemon_port: ["codeberg-d"], web_port: [expected_web_owner]}
    owners = {daemon_port: [], web_port: []}

    for proc in [parent, *parent.children(recursive=True)]:
        try:
            if proc.status() == psutil.STATUS_ZOMBIE:
                continue

            for conn in proc.net_connections(kind="tcp"):
                port = conn.laddr.port
                if conn.status == psutil.CONN_LISTEN and port in owners:
                    owners[port].append(Path(proc.exe()).name)
        except (psutil.NoSuchProcess, psutil.AccessDenied, ProcessLookupError):
            continue

    if owners != expected:
        raise ValueError(f"unexpected listener owners {owners}, expected {expected}")


def summarize_timings(samples: dict[str, float]) -> dict[str, float]:
    rounded: dict[str, float] = {}

    for key, value in samples.items():
        if value < 0:
            raise ValueError(f"negative timing for {key}: {value}")
        rounded[key] = round(float(value), 2)

    return rounded


def validate_completed_stream(recorded: list[dict]) -> None:
    if not recorded:
        raise ValueError("SSE stream contained no chunks")

    types = []
    for chunk in recorded:
        if not isinstance(chunk, dict) or not isinstance(chunk.get("type"), str):
            raise ValueError(f"invalid UIMessageChunk: {chunk!r}")
        types.append(chunk["type"])

    if types[0] != "start" or types[-1] != "finish":
        raise ValueError(f"completed stream must start with 'start' and end with 'finish': {types}")

    if "text-delta" not in types:
        raise ValueError(f"completed stream missing text-delta chunk: {types}")


def validate_stopped_stream(recorded: list[dict]) -> None:
    if not recorded:
        raise ValueError("stopped stream contained no chunks")

    types = [chunk.get("type") for chunk in recorded if isinstance(chunk, dict)]
    if not types or types[-1] != "abort":
        raise ValueError(f"stopped stream did not end with abort: {types}")


def measure_turn_stream(response, started_at: float) -> tuple[str, list[dict], dict[str, float]]:
    identifier = run_id(response)
    recorded: list[dict] = []
    first_event_ms: float | None = None
    first_token_ms: float | None = None

    for chunk in events(response):
        now_ms = (time.monotonic() - started_at) * 1000.0
        if first_event_ms is None:
            first_event_ms = now_ms

        kind = chunk.get("type") if isinstance(chunk, dict) else None
        if first_token_ms is None and kind in ("text-delta", "reasoning-delta"):
            first_token_ms = now_ms

        recorded.append(chunk)

    total_ms = (time.monotonic() - started_at) * 1000.0
    if first_token_ms is None:
        first_token_ms = first_event_ms if first_event_ms is not None else total_ms

    timings = summarize_timings(
        {
            "first_event_ms": first_event_ms or total_ms,
            "first_token_ms": first_token_ms,
            "total_ms": total_ms,
        }
    )

    return identifier, recorded, timings


def build_store_report(
    *,
    storage: str,
    phase1_ops: list[str],
    cold_turn: dict[str, float],
    warm_turn: dict[str, float],
    post_idle_turn: dict[str, float],
    worker_pids: dict[str, int],
    idle_reclaim_ms: float,
) -> dict:
    if not phase1_ops:
        raise ValueError("phase 1 recorded no verified zero-node operations")

    cold_pid = worker_pids["cold"]
    warm_pid = worker_pids["warm"]
    post_idle_pid = worker_pids["post_idle"]

    if warm_pid != cold_pid:
        raise ValueError(f"warm follow-up did not reuse worker PID ({cold_pid} vs {warm_pid})")

    if post_idle_pid == cold_pid:
        raise ValueError(f"post-idle turn reused unreclaimed worker PID {cold_pid}")

    return {
        "storage": storage,
        "phase1_zero_node_ops": len(phase1_ops),
        "cold_turn": summarize_timings(cold_turn),
        "warm_turn": summarize_timings(warm_turn),
        "post_idle_turn": summarize_timings(post_idle_turn),
        "worker_pids": dict(worker_pids),
        "worker_reused": warm_pid == cold_pid,
        "worker_recycled": post_idle_pid != cold_pid,
        "idle_reclaim_ms": round(float(idle_reclaim_ms), 2),
    }


def summarize_suite(reports: list[dict]) -> dict:
    if not reports:
        raise ValueError("cannot summarize empty standalone suite")

    return {
        "stores": [item["storage"] for item in reports],
        "cold_first_token_median_ms": round(
            statistics.median(item["cold_turn"]["first_token_ms"] for item in reports), 2
        ),
        "warm_first_token_median_ms": round(
            statistics.median(item["warm_turn"]["first_token_ms"] for item in reports), 2
        ),
        "post_idle_first_token_median_ms": round(
            statistics.median(item["post_idle_turn"]["first_token_ms"] for item in reports), 2
        ),
        "idle_reclaim_median_ms": round(
            statistics.median(item["idle_reclaim_ms"] for item in reports), 2
        ),
        "all_zero_node_local": all(item["phase1_zero_node_ops"] > 0 for item in reports),
        "all_warm_reused": all(item["worker_reused"] for item in reports),
        "all_idle_recycled": all(item["worker_recycled"] for item in reports),
        "reports": reports,
    }


def assert_rollback_parity(
    before_sessions: list[dict],
    after_sessions: list[dict],
    before_records: dict[str, dict],
    after_records: dict[str, dict],
) -> None:
    if after_sessions != before_sessions:
        raise ValueError(
            f"session list changed after rollback: before={before_sessions!r} after={after_sessions!r}"
        )

    if set(after_records) != set(before_records):
        raise ValueError(
            f"session record keys changed after rollback: {sorted(before_records)} vs {sorted(after_records)}"
        )

    for chat_id, expected in before_records.items():
        actual = after_records[chat_id]
        if actual != expected:
            raise ValueError(f"saved session {chat_id!r} diverged after rollback")


def prepare_home(root: Path, home: Path, storage: str, idle_ms: int) -> Path:
    seed_path = fixture(home, chats=2, inputs=2)
    store = seed_path.parent

    if storage == "sqlite":
        sqlite_store(root, home, store)

    config_lines = [
        "CODEBERG_WEB_RUNTIME=standalone",
        f"CODEBERG_EXECUTION_IDLE_MS={idle_ms}",
    ]
    (home / "config").write_text("\n".join(config_lines) + "\n")

    return store


@contextmanager
def launched_stack(launcher: Path, root: Path, home: Path, **options):
    (home / "url").unlink(missing_ok=True)
    log_path = home / "launcher.log"

    with log_path.open("ab") as log:
        process = launch(launcher, home, root=root, log=log, **options)
        daemon_port = int(process.args[process.args.index("--port") + 1])

        try:
            url = browser_url(process, home)
            yield process, url, daemon_port
        finally:
            process.terminate()
            exit_code = process.wait(timeout=30)
            if exit_code:
                tail = log_path.read_text(errors="replace")[-2000:]
                raise RuntimeError(f"nonzero launcher exit ({exit_code}):\n{tail}")


def chat_payload(chat_id: str, request_id: str, messages: list[dict]) -> dict:
    return {"id": chat_id, "requestId": request_id, "messages": messages}


def user_message(message_id: str, text: str) -> dict:
    return {"id": message_id, "role": "user", "parts": [{"type": "text", "text": text}]}


def wait_for_session_messages(
    url: str,
    chat_id: str,
    min_messages: int,
    *,
    expected_run_id: str | None = None,
    seconds: float = 10.0,
) -> dict:
    deadline = time.monotonic() + seconds

    while time.monotonic() < deadline:
        with request(url, f"/api/sessions/{chat_id}", status=200) as response:
            record = json.load(response)

        has_messages = len(record.get("messages", [])) >= min_messages
        run_matches = expected_run_id is None or record.get("serverRunId") == expected_run_id
        if has_messages and run_matches:
            return record

        time.sleep(0.025)

    raise TimeoutError(
        f"session {chat_id!r} did not persist {min_messages} messages (run={expected_run_id})"
    )


def _pid_is_live(pid: int) -> bool:
    try:
        return psutil.Process(pid).status() != psutil.STATUS_ZOMBIE
    except (psutil.NoSuchProcess, psutil.AccessDenied, ProcessLookupError):
        return False


def wait_for_idle_reclamation(
    launcher_pid: int,
    daemon_pid: int,
    old_pid: int,
    seconds: float = 6.0,
) -> float:
    started = time.monotonic()
    deadline = started + seconds

    while time.monotonic() < deadline:
        descendants = collect_stack_descendants(launcher_pid, daemon_pid)
        nodes = find_node_processes(descendants)
        if not nodes and not _pid_is_live(old_pid):
            return (time.monotonic() - started) * 1000.0

        time.sleep(0.05)

    remaining = find_node_processes(collect_stack_descendants(launcher_pid, daemon_pid))
    raise TimeoutError(f"execution worker pid={old_pid} was not reclaimed within {seconds}s: {remaining}")


def run_phase1_zero_node(url: str, daemon_port: int, launcher_pid: int) -> tuple[int, list[str]]:
    web_port = urlsplit(url).port
    verify_port_owners(launcher_pid, daemon_port, web_port, expected_web_owner="codeberg-d")

    descendants = collect_descendants(launcher_pid)
    daemon = find_daemon_process(descendants)
    assert_zero_node_processes(collect_stack_descendants(launcher_pid, daemon.pid), "startup")

    verified: list[str] = []
    origin = {"Origin": url}

    def check_zero(label: str) -> None:
        assert_zero_node_processes(collect_stack_descendants(launcher_pid, daemon.pid), label)
        verified.append(label)

    for page_path in ("/", "/docs"):
        with request(url, page_path, status=200) as response:
            body = response.read().decode("utf-8", errors="replace")
            if "<" not in body:
                raise ValueError(f"{page_path} did not return HTML")
        check_zero(f"GET {page_path}")

    projects = read(url, "/api/projects")
    if not any(item.get("id") == PROJECT for item in projects.get("projects", [])):
        raise ValueError(f"project {PROJECT} missing from /api/projects")
    check_zero("GET /api/projects")

    status = read(url, "/api/project/status")
    if not isinstance(status, dict):
        raise ValueError("unexpected /api/project/status payload")
    check_zero("GET /api/project/status")

    setup = read(url, "/api/setup")
    if "ready" not in setup:
        raise ValueError("unexpected /api/setup payload")
    check_zero("GET /api/setup")

    meta = read(url, "/api/meta")
    if not isinstance(meta.get("title"), str):
        raise ValueError("unexpected /api/meta payload")
    check_zero("GET /api/meta")

    read(url, "/api/commands")
    check_zero("GET /api/commands")

    sessions = read(url, "/api/sessions")
    if not any(row.get("id") == "seed" for row in sessions):
        raise ValueError("seed session missing from /api/sessions")
    check_zero("GET /api/sessions")

    seed_page = read(url, "/api/sessions/seed?offset=0&limit=10")
    if seed_page.get("id") != "seed" or seed_page.get("title") != TITLE or len(seed_page.get("messages", [])) != 2:
        raise ValueError(f"unexpected /api/sessions/seed page: {seed_page}")
    check_zero("GET /api/sessions/seed?offset=0&limit=10")

    hits = read(url, "/api/chat-search?q=Synthetic&scope=all")
    if not hits:
        raise ValueError("expected matches for Synthetic in /api/chat-search")
    check_zero("GET /api/chat-search?q=Synthetic&scope=all")

    for label, patch_body in (
        ("PATCH /api/sessions/seed (rename)", {"title": RENAMED_TITLE}),
        ("PATCH /api/sessions/seed (pin)", {"pinned": True}),
        ("PATCH /api/sessions/seed (archive)", {"archived": True}),
    ):
        ack = read(url, "/api/sessions/seed", method="PATCH", body=patch_body, headers=origin)
        if ack != {"ok": True}:
            raise ValueError(f"{label} returned {ack!r}")
        check_zero(label)

    updated_seed = read(url, "/api/sessions/seed")
    if (
        updated_seed.get("title") != RENAMED_TITLE
        or not updated_seed.get("pinned")
        or not updated_seed.get("archived")
    ):
        raise ValueError(f"session PATCH edits did not stick: {updated_seed}")
    check_zero("GET /api/sessions/seed (verify edits)")

    for local_path in (
        "/api/extensions",
        "/api/settings/themes",
        "/api/settings/usage",
        "/api/learning",
        "/api/schedules",
    ):
        read(url, local_path)
        check_zero(f"GET {local_path}")

    daemon_url = f"http://127.0.0.1:{daemon_port}"
    grep_body = {"name": "grep", "args": {"pattern": "chunk", "literal": True, "limit": 5}}
    grep_result = read(daemon_url, "/tools/call", method="POST", body=grep_body)
    if "sample.py" not in json.dumps(grep_result):
        raise ValueError(f"daemon grep did not find sample.py: {grep_result}")
    check_zero("POST /tools/call (grep)")

    return daemon.pid, verified


def run_phase2_lazy_and_warm(url: str, launcher_pid: int, daemon_pid: int) -> dict:
    origin = {"Origin": url}
    chat_id = "standalone-chat"

    turn1_body = chat_payload(chat_id, "turn-1", [user_message("u-1", "plain cold standalone check")])
    started = time.monotonic()
    with request(url, "/api/chat", method="POST", body=turn1_body, headers=origin) as response:
        turn1_run_id, turn1_events, cold_timings = measure_turn_stream(response, started)

    validate_completed_stream(turn1_events)
    persisted_1 = wait_for_session_messages(url, chat_id, 2, expected_run_id=turn1_run_id)
    worker_1 = assert_single_execution_worker(
        collect_stack_descendants(launcher_pid, daemon_pid), daemon_pid, "after cold turn"
    )

    turn2_messages = [*persisted_1["messages"], user_message("u-2", "plain warm follow-up check")]
    turn2_body = chat_payload(chat_id, "turn-2", turn2_messages)
    started = time.monotonic()
    with request(url, "/api/chat", method="POST", body=turn2_body, headers=origin) as response:
        turn2_run_id, turn2_events, warm_timings = measure_turn_stream(response, started)

    validate_completed_stream(turn2_events)
    wait_for_session_messages(url, chat_id, 4, expected_run_id=turn2_run_id)
    worker_warm = assert_single_execution_worker(
        collect_stack_descendants(launcher_pid, daemon_pid), daemon_pid, "after warm follow-up"
    )
    if worker_warm.pid != worker_1.pid:
        raise AssertionError(f"expected warm worker PID {worker_1.pid}, got {worker_warm.pid}")

    cursor = min(2, max(1, len(turn2_events) - 1))
    replay_path = f"/api/chat/{chat_id}/stream?runId={turn2_run_id}&after={cursor}"
    with request(url, replay_path, status=200) as response:
        check_headers(
            response.headers,
            STREAM | {"x-codeberg-run": turn2_run_id, "x-codeberg-status": "completed"},
        )
        if list(events(response)) != turn2_events[cursor:]:
            raise ValueError("cursor replay diverged on standalone stream")

    stop_chat_id = "standalone-stop"
    stop_body = chat_payload(stop_chat_id, "stop-1", [user_message("s-1", "think before answering")])
    with request(url, "/api/chat", method="POST", body=stop_body, headers=origin) as response:
        stop_run_id = run_id(response)
        ack = read(
            url,
            f"/api/chat/{stop_chat_id}/stop",
            method="POST",
            body={"runId": stop_run_id},
            headers=origin,
        )
        if ack != {"ok": True}:
            raise ValueError(f"unexpected stop ack: {ack}")

        stop_events = list(events(response))

    validate_stopped_stream(stop_events)
    stop_status = read(url, f"/api/chat/{stop_chat_id}/run")
    if stop_status.get("status") != "stopped":
        raise ValueError(f"expected stopped run status, got {stop_status}")

    with request(url, f"/api/chat/{stop_chat_id}/stream?runId={stop_run_id}&after=0", status=200) as response:
        if list(events(response)) != stop_events:
            raise ValueError("stopped stream cursor replay diverged")

    worker_after_stop = assert_single_execution_worker(
        collect_stack_descendants(launcher_pid, daemon_pid), daemon_pid, "after stop"
    )
    if worker_after_stop.pid != worker_1.pid:
        raise AssertionError(
            f"expected worker PID {worker_1.pid} preserved across stop, got {worker_after_stop.pid}"
        )

    return {
        "pid_1": worker_1.pid,
        "warm_pid": worker_warm.pid,
        "cold_turn": cold_timings,
        "warm_turn": warm_timings,
    }


def run_phase3_idle_reclaim(
    url: str,
    launcher_pid: int,
    daemon_pid: int,
    pid_1: int,
    idle_ms: int,
) -> dict:
    wait_seconds = max(6.0, (idle_ms / 1000.0) * 4.0)
    reclaim_ms = wait_for_idle_reclamation(launcher_pid, daemon_pid, pid_1, seconds=wait_seconds)
    assert_zero_node_processes(
        collect_stack_descendants(launcher_pid, daemon_pid), "after idle reclamation"
    )

    chat_id = "standalone-chat"
    persisted_2 = wait_for_session_messages(url, chat_id, 4)
    turn3_messages = [*persisted_2["messages"], user_message("u-3", "plain post-idle recovery check")]
    turn3_body = chat_payload(chat_id, "turn-3", turn3_messages)

    started = time.monotonic()
    with request(url, "/api/chat", method="POST", body=turn3_body, headers={"Origin": url}) as response:
        turn3_run_id, turn3_events, post_idle_timings = measure_turn_stream(response, started)

    validate_completed_stream(turn3_events)
    wait_for_session_messages(url, chat_id, 6, expected_run_id=turn3_run_id)

    worker_2 = assert_single_execution_worker(
        collect_stack_descendants(launcher_pid, daemon_pid), daemon_pid, "after post-idle turn"
    )
    if worker_2.pid == pid_1:
        raise AssertionError(f"expected fresh worker PID after idle reclaim, still got {pid_1}")

    return {
        "idle_reclaim_ms": reclaim_ms,
        "pid_2": worker_2.pid,
        "post_idle_turn": post_idle_timings,
        "turn3_run_id": turn3_run_id,
        "turn3_events": turn3_events,
    }


def run_phase4_rollback(launcher: Path, root: Path, home: Path, snapshot: dict) -> None:
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=node\n")

    with launched_stack(launcher, root, home, delay_ms=10) as (process, url, daemon_port):
        web_port = urlsplit(url).port
        verify_port_owners(process.pid, daemon_port, web_port, expected_web_owner="node")

        after_sessions = read(url, "/api/sessions")
        after_records = {
            chat_id: read(url, f"/api/sessions/{chat_id}")
            for chat_id in snapshot["records"]
        }

        assert_rollback_parity(
            snapshot["sessions"],
            after_sessions,
            snapshot["records"],
            after_records,
        )

        seed = after_records["seed"]
        if seed.get("title") != RENAMED_TITLE or not seed.get("pinned") or not seed.get("archived"):
            raise ValueError(f"seed metadata lost on rollback: {seed}")

        chat = after_records["standalone-chat"]
        if len(chat.get("messages", [])) != 6:
            raise ValueError(f"expected 6 messages after rollback, got {len(chat.get('messages', []))}")

        turn3_events = snapshot["turn3_events"]
        cursor = len(turn3_events) // 2
        replay_path = f"/api/chat/standalone-chat/stream?runId={snapshot['turn3_run_id']}&after={cursor}"
        with request(url, replay_path, status=200) as response:
            if list(events(response)) != turn3_events[cursor:]:
                raise ValueError("stream cursor lost on rollback to node")


def replay_store(launcher: Path, root: Path, home: Path, storage: str, idle_ms: int) -> dict:
    prepare_home(root, home, storage, idle_ms)

    with launched_stack(launcher, root, home, delay_ms=10) as (process, url, daemon_port):
        daemon_pid, phase1_ops = run_phase1_zero_node(url, daemon_port, process.pid)
        phase2 = run_phase2_lazy_and_warm(url, process.pid, daemon_pid)
        phase3 = run_phase3_idle_reclaim(url, process.pid, daemon_pid, phase2["pid_1"], idle_ms)

        snapshot = {
            "sessions": read(url, "/api/sessions"),
            "records": {
                "seed": read(url, "/api/sessions/seed"),
                "standalone-chat": read(url, "/api/sessions/standalone-chat"),
            },
            "turn3_run_id": phase3["turn3_run_id"],
            "turn3_events": phase3["turn3_events"],
        }

    run_phase4_rollback(launcher, root, home, snapshot)

    return build_store_report(
        storage=storage,
        phase1_ops=phase1_ops,
        cold_turn=phase2["cold_turn"],
        warm_turn=phase2["warm_turn"],
        post_idle_turn=phase3["post_idle_turn"],
        worker_pids={
            "cold": phase2["pid_1"],
            "warm": phase2["warm_pid"],
            "post_idle": phase3["pid_2"],
        },
        idle_reclaim_ms=phase3["idle_reclaim_ms"],
    )


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--idle-ms", type=int, default=DEFAULT_IDLE_MS)
    parser.add_argument("--stores", nargs="+", choices=DEFAULT_STORES, default=list(DEFAULT_STORES))
    parser.add_argument("--json-out", type=Path)
    args = parser.parse_args()

    launcher = args.launcher.resolve()
    root = args.root.resolve()
    reports: list[dict] = []

    for storage in args.stores:
        with TemporaryDirectory() as directory:
            report = replay_store(launcher, root, Path(directory), storage, args.idle_ms)
            reports.append(report)
            print(
                f"{storage}: zero-node={report['phase1_zero_node_ops']} ops, "
                f"cold={report['cold_turn']['first_token_ms']}ms, "
                f"warm={report['warm_turn']['first_token_ms']}ms (reused pid {report['worker_pids']['cold']}), "
                f"reclaim={report['idle_reclaim_ms']}ms, "
                f"post-idle={report['post_idle_turn']['first_token_ms']}ms (new pid {report['worker_pids']['post_idle']}), "
                "rollback=ok"
            )

    summary = summarize_suite(reports)
    if args.json_out:
        args.json_out.write_text(json.dumps(summary, indent=2) + "\n")

    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
