"""Trace bounded queue discovery and handler startup without a browser request."""

import json
from collections import Counter
from pathlib import Path
from time import monotonic, sleep

from .runtime_api import running
from .runtime_matrix import prepare
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports


def queues(root, home, count):
    prepare("catalog", home, root, 1, 0, projects=count)
    ids = [
        p["id"] for p in json.loads((home / "projects.json").read_text())["projects"]
    ]

    def sessions(project):
        return home / "projects" / project / "web-sessions"

    # The schedule probe fails with ENOTDIR. Later projects must still be restored.
    sessions(ids[1]).mkdir(parents=True)
    (sessions(ids[1]) / ".schedules").write_text("not a directory")

    scheduled, background, both = ids[-3:]
    for project in (scheduled, both):
        folder = sessions(project) / ".schedules"
        folder.mkdir(parents=True)
        (folder / "queue.json").write_text("[]")
    for project in (background, both):
        (sessions(project) / ".jobs").mkdir(parents=True)

    return ids, [scheduled, background, both]


def trace(home):
    path = home / "probes"
    return path.read_text().splitlines() if path.exists() else []


def wait_for(home, event, count):
    deadline = monotonic() + 10
    while monotonic() < deadline:
        lines = trace(home)
        if sum(line.startswith(event + " ") for line in lines) >= count:
            return lines
        sleep(0.02)
    raise TimeoutError(f"missing {event} events")


def verify(lines, ids, expected):
    if [line for line in lines if line.startswith("error ")] != [
        f"error {ids[1]} ENOTDIR"
    ]:
        raise ValueError("missing probe failure or unexpected error")

    outstanding = 0
    for line in lines:
        event = line.split()[0]
        if event == "start":
            outstanding += 1
        elif event == "end":
            outstanding -= 1
        if not 0 <= outstanding <= 128:
            raise ValueError("queue lookup concurrency exceeded the 64-project bound")

    for event in ("start", "end"):
        probes = [line for line in lines if line.startswith(event + " ")]
        wanted = [f"{event} {key} {kind}" for key in ids for kind in ("queue", "jobs")]
        if Counter(probes) != Counter(wanted):
            raise ValueError("missing or repeated queue probes")

    restored = [line.split()[1] for line in lines if line.startswith("restore ")]
    if sorted(restored) != sorted(expected):
        raise ValueError(f"unexpected restored handlers: {restored}")


def observe(launcher, root, home, owner, ids, expected):
    gate = home / "hold-probes"
    gate.touch()
    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        try:
            check_ports(url, launcher, web_owner=owner)
            held = wait_for(home, "start", 128)
            if len(held) != 128:
                raise ValueError("unexpected work while 64 project probes were held")
        finally:
            gate.unlink()

        wait_for(home, "end", 2 * len(ids))
        wait_for(home, "restore", len(expected))

    verify(trace(home), ids, expected)


def replay(launcher, root, home, storage, owner):
    ids, expected = queues(root, home, 100)
    observe(launcher, root, home, owner, ids, expected)


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
