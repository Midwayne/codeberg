"""Match isolated Rust retry comparisons with the agent's full and compact requests."""

import json
import subprocess

from .runtime_admission import submit
from .runtime_api import events, read, running, submission
from .runtime_fixture import fixture
from .runtime_matrix import sqlite_store
from .runtime_session_cases import run_cases
from .runtime_session_rollback import contents
from .runtime_startup import check_ports


def complete(url, body):
    with submit(url, body) as response:
        chunks = list(events(response))
        if chunks[-1]["type"] != "finish":
            raise ValueError("demo answer did not finish")
        return response.headers["x-codeberg-run"], chunks


def browser_cases(url):
    first = submission("race", "plain résumé 🔎")
    answer = complete(url, first)
    ids = [message["id"] for message in read(url, "/api/sessions/race")["messages"]]

    compact = submission("race", "plain follow-up")
    compact["messages"][0]["id"] = "question"
    compact.update(requestId="second", history=ids + ["question"])
    follow_up = complete(url, compact)
    if complete(url, first) != answer or complete(url, compact) != follow_up:
        raise ValueError("retry changed the recorded answer")

    changed = [
        submission("race", "plain changed"),
        first | {"trigger": "regenerate-message"},
        compact | {"history": ids},
    ]
    for body in changed:
        with submit(url, body, 409):
            pass
    return [(first, answer[1]), (compact, follow_up[1])], changed


def sent_bytes(body):
    # Match JS array serialization, including the absent trigger's null slot.
    fields = [body["messages"], body.get("trigger")]
    if "history" in body:
        fields.append(body["history"])

    return subprocess.check_output(
        [
            "node",
            "-e",
            "process.stdout.write(JSON.stringify(JSON.parse(require('fs').readFileSync(0, 'utf8'))))",
        ],
        input=json.dumps(fields).encode(),
        timeout=5,
    )


def check_retry(reader, store, body, chunks):
    command = [reader, store, body["id"], body["requestId"]]
    sent = sent_bytes(body)
    expected = "conflict" if chunks is None else "same"

    answer = subprocess.check_output(command, input=sent, timeout=10)
    if answer.decode().strip() != expected:
        raise ValueError("settled retry disagreed with live admission")

    offsets = [0] if chunks is None else [0, 1, len(chunks)]
    for offset in offsets:
        result = subprocess.check_output(
            [*command, str(offset)], input=sent, timeout=10
        )
        suffix = None if chunks is None else chunks[offset:]
        if json.loads(result) != suffix:
            raise ValueError("settled retry returned a different stream suffix")


def replay(launcher, root, home, storage, owner):
    store = fixture(home).parent
    if storage == "sqlite":
        sqlite_store(root, home, store)

    with running(launcher, root, home, delay_ms=2) as url:
        check_ports(url, launcher, web_owner=owner)
        same, changed = browser_cases(url)

    reader = root / "target/release/examples/retry_compare"
    before = contents(store)
    for body, chunks in same:
        check_retry(reader, store, body, chunks)

    for body in changed:
        check_retry(reader, store, body, None)

    if contents(store) != before:
        raise ValueError("comparison modified the session store")


if __name__ == "__main__":
    run_cases(__doc__, replay)
