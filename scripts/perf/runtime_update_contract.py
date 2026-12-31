"""Compare an offline Rust response filter with synthetic launcher replies."""

import json
import subprocess
from functools import partial
from pathlib import Path

from .runtime_api import read, request, running
from .runtime_session_cases import run_matrix, stack_parser
from .runtime_startup import check_ports
from .runtime_updates import UPDATE

MARKER = "synthetic-control-marker"
BASE = "http://127.0.0.1:1"
IDLE = dict(state="idle", current="fixture", automatic=True)


def cases():
    for state in (
        "unsupported",
        "idle",
        "checking",
        "current",
        "available",
        "downloading",
        "ready",
        "error",
    ):
        yield 200, json.dumps(IDLE | dict(state=state)), 200

    full = dict(
        latest="v2",
        next="v3",
        progress=0.25,
        checking=False,
        notesUrl="https://github.com/Midwayne/codeberg/releases/tag/v2",
        checkedAt="2026-01-01",
        command="codeberg update",
        message="Available",
        private=dict(token=MARKER),
    )
    yield 200, json.dumps(IDLE | full), 200

    for invalid in (
        dict(state="unknown"),
        dict(current=False),
        dict(automatic=1),
        dict(progress=None),
        dict(progress=True),
        dict(progress=-1),
        dict(progress=1.1),
        dict(notesUrl="https://example.invalid/"),
        dict(checking=1),
        dict(next=[]),
        dict(latest=MARKER),
        dict(message=f"Failed at {BASE}"),
    ):
        yield 200, json.dumps(IDLE | invalid), 503

    encoded = json.dumps(IDLE | dict(message="á"), ensure_ascii=False)
    padded = encoded + " " * (65536 - len(encoded.encode()))
    yield 200, padded, 200
    yield 200, padded + " ", 503
    yield 200, "\ufeff" + encoded, 200
    yield 409, " " * 65536 + "changed", 503
    yield 200, "{", 503
    yield 500, MARKER, 503
    for message in (
        "  Changed  ",
        "\ufeffChanged\ufeff",
        "\x85Changed\x85",
        " ",
        MARKER,
        BASE,
        "😀" * 100,
        "😀" * 101,
    ):
        yield 409, message, 409


def compare(reader, url, home, code, body, expected):
    fixture = dict(code=code, body=body)
    payload = json.dumps(fixture)
    (home / "bridge-reply.json").write_text(payload)

    with request(url, UPDATE, status=expected) as response:
        if response.headers.get("Cache-Control") != "no-store":
            raise ValueError("update status must not be cached")
        public = json.load(response)

    result = subprocess.run(
        [reader], input=payload, text=True, capture_output=True, check=True, timeout=5
    )
    for value in (public, result.stdout, result.stderr):
        if MARKER in str(value) or BASE in str(value):
            raise ValueError("private fixture value in output")

    if json.loads(result.stdout) != dict(status=expected, body=public):
        raise ValueError("offline status or response differs from the listener")


def replay(launcher, root, home, storage, owner, *, reader):
    preload = Path(__file__).with_name("runtime_updates.mjs")
    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        if read(url, UPDATE) != IDLE or not (home / "control-log").exists():
            raise ValueError("synthetic launcher unavailable")

        for count, case in enumerate(cases(), 1):
            compare(reader, url, home, *case)

        if (home / "control-log").read_text().splitlines() != ["GET /"] * (count + 1):
            raise ValueError("unexpected bridge dispatch")

    return f"{count} responses matched"


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--reader", required=True, type=Path)
    args = parser.parse_args()
    run_matrix(args, partial(replay, reader=args.reader.resolve()), ("json",))
