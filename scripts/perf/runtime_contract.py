"""Replay the Node browser contract and the private Rust worker protocol."""

import argparse
import json
import re
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import events, read, request, running, submission
from .runtime_browse import OTHER, prepare
from .runtime_fixture import ROOT
from .runtime_protocol import worker

FOREIGN = {"Origin": "https://invalid.example"}
STREAM = {
    "content-type": "text/event-stream",
    "cache-control": "no-cache",
    "x-vercel-ai-ui-message-stream": "v1",
    "x-accel-buffering": "no",
    "x-codeberg-status": "running",
}


def check_headers(actual, expected):
    for name, value in expected.items():
        if actual.get(name) != value:
            raise ValueError(f"unexpected {name} header")


def browser(url):
    def expect(path, status, expected, **options):
        headers = {"cache-control": "no-store"}
        is_json = isinstance(expected, dict)
        if status != 204:
            mime = "application/json" if is_json else "text/plain"
            headers["content-type"] = mime + "; charset=utf-8"

        with request(url, path, status=status, **options) as response:
            check_headers(response.headers, headers)
            actual = json.load(response) if is_json else response.read().decode()
            if actual != expected:
                raise ValueError(f"unexpected response for {path}")

    session = dict(
        id="seed",
        title="Synthetic row",
        titleEdited=True,
        createdAt=1,
        updatedAt=2,
        messages=[],
    )
    expect("/api/sessions/seed?offset=1&limit=1", 200, session)
    expect(
        "/api/sessions/seed",
        200,
        session | {"title": "Independent"},
        headers={"X-Codeberg-Project": OTHER},
    )
    expect(
        "/api/sessions",
        404,
        "project not found",
        headers={"X-Codeberg-Project": "p-0000000000000003"},
    )
    expect("/api/sessions/missing", 404, "not found")
    expect("/api/chat/missing/stream", 204, "")
    expect(
        "/api/chat",
        403,
        "cross-origin chats are not allowed",
        method="POST",
        headers=FOREIGN,
    )
    expect("/api/chat/chat/stop", 405, "method not allowed")
    expect(
        "/api/chat/chat/stop",
        415,
        "application/json required",
        method="POST",
        headers={"Content-Type": "text/plain"},
    )

    with request(
        url, "/api/chat", method="POST", body=submission("cancel", "think")
    ) as response:
        stop = "/api/chat/cancel/stop"
        body = {"runId": run_id(response)}
        expect(
            stop,
            403,
            "cross-origin search stops are not allowed",
            method="POST",
            body=body,
            headers=FOREIGN,
        )
        expect(
            stop, 200, {"ok": True}, method="POST", body=body, headers={"Origin": url}
        )

        types = [event["type"] for event in events(response)]
        if (
            types[-1:] != ["abort"]
            or read(url, "/api/chat/cancel/run")["status"] != "stopped"
        ):
            raise ValueError("stop did not terminate the run")


def run_id(response):
    check_headers(response.headers, STREAM)
    value = response.headers.get("x-codeberg-run", "")
    if not re.fullmatch("[a-f0-9]{32}", value):
        raise ValueError("invalid run id")
    return value


def stream(url):
    with request(
        url, "/api/chat", method="POST", body=submission("chat", "plain")
    ) as response:
        identifier = run_id(response)
        recorded = list(events(response))

    types = []
    for event in recorded:
        kind = event["type"]
        if kind.endswith("-delta") and types[-1:] == [kind]:
            continue

        types.append(kind)

    if types != [
        "start",
        "start-step",
        "reasoning-start",
        "reasoning-delta",
        "reasoning-end",
        "text-start",
        "text-delta",
        "text-end",
        "finish-step",
        "finish",
    ]:
        raise ValueError(f"unexpected event order {types}")

    with request(url, f"/api/chat/chat/stream?runId={identifier}&after=2") as response:
        check_headers(
            response.headers,
            STREAM | {"x-codeberg-run": identifier, "x-codeberg-status": "completed"},
        )
        if list(events(response)) != recorded[2:]:
            raise ValueError("cursor replay diverged")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()
    root = args.root.resolve()

    with TemporaryDirectory() as directory:
        worker(root / "target/release/codeberg-d", directory)

    with TemporaryDirectory() as directory:
        home = Path(directory)
        prepare(home, 2, 1)
        with running(args.launcher.resolve(), root, home, delay_ms=10) as url:
            browser(url)
            stream(url)

    print("Browser and worker contracts passed")


if __name__ == "__main__":
    main()
