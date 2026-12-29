"""Count Rust helper launches in a traced synthetic home."""

from pathlib import Path

PRELOAD = Path(__file__).with_name("runtime_trace.mjs")


def workers(home):
    records = (home / "node.trace").read_text().splitlines()
    return records.count("node → codeberg-d --agent-worker")
