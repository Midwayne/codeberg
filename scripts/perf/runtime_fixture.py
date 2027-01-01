"""Shared synthetic data and isolated Linux launcher for browser measurements."""

import json
import os
import socket
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PROJECT = "p-0000000000000001"
TITLE = "Synthetic row"


def fixture(home, chats=1, inputs=0):
    root = home / "sample"
    root.mkdir()
    (root / "sample.py").write_text("chunk = 1\n")

    project = {
        "id": PROJECT,
        "name": "Sample",
        "directory": str(root),
        "roots": [{"key": "sample", "root": str(root)}],
    }
    catalog = {
        "version": 1,
        "defaultId": PROJECT,
        "legacyId": "",
        "projects": [project],
    }
    (home / "projects.json").write_text(json.dumps(catalog))

    sessions = home / "projects" / PROJECT / "web-sessions"
    sessions.mkdir(parents=True)
    for index in range(chats):
        key = "seed" if index == 0 else f"chat-{index}"
        record = {
            "id": key,
            "title": TITLE if index == 0 else f"Sample {index}",
            "titleEdited": True,
            "createdAt": 1,
            "updatedAt": chats - index,
            "messages": [message(turn) for turn in range(inputs)],
        }
        (sessions / f"{key}.json").write_text(json.dumps(record))

    return sessions / "seed.json"


def message(turn):
    return {
        "id": f"m-{turn}",
        "role": "assistant" if turn % 2 else "user",
        "parts": [{"type": "text", "text": f"Synthetic history {turn}"}],
    }


def ports():
    with socket.socket() as daemon, socket.socket() as web:
        for sock in (daemon, web):
            sock.bind(("127.0.0.1", 0))

        return str(daemon.getsockname()[1]), str(web.getsockname()[1])


def launch(
    binary,
    home,
    *,
    root=ROOT,
    preload=None,
    log=None,
    delay_ms=0,
    worker_off=False,
    demo=True,
    web_root=None,
):
    # Take over the normal browser handoff without touching the desktop profile.
    opener = home / "xdg-open"
    opener.write_text('#!/bin/sh\nprintf "%s" "$1" > "$HOME/url"\n')
    opener.chmod(0o700)

    env = {
        "PATH": f"{home}:{os.environ['PATH']}",
        "HOME": str(home),
    }
    model = []
    if demo:
        env["CODEBERG_DEMO_AGENT"] = "1"
        env["CODEBERG_DEMO_DELAY_MS"] = str(delay_ms)
        model = ["--model", "demo:agent"]

    if web_root is not None:
        env["CODEBERG_WEB_ROOT"] = web_root

    if worker_off:
        env["CODEBERG_AGENT_WORKER"] = "off"

    if preload:
        env["NODE_OPTIONS"] = "--import=" + preload.as_uri()

    daemon, web = ports()
    return subprocess.Popen(
        [
            binary,
            "run",
            "--repo",
            str(root),
            "--home",
            str(home),
            "--no-vector",
            *model,
            "--port",
            daemon,
            "--web-port",
            web,
        ],
        env=env,
        stdout=log or sys.stderr,
        stderr=log,
        stdin=subprocess.DEVNULL,
    )


def browser_url(process, home, on_poll=lambda: None):
    for _ in range(3000):
        on_poll()
        if process.poll() is not None:
            raise RuntimeError("launcher exited before browser handoff")

        marker = home / "url"
        if marker.exists() and marker.stat().st_size:
            return marker.read_text()

        time.sleep(0.005)

    raise TimeoutError("missing browser handoff")
