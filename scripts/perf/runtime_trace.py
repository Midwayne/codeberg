"""Capture a synthetic Linux browser journey for R0-1. No timing claims."""

import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[2]
PROJECT = "p-0000000000000001"
TITLE = "Synthetic row"


def fixture(home):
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
    chat = sessions / "seed.json"
    chat.write_text(
        json.dumps(
            {
                "id": "seed",
                "title": TITLE,
                "titleEdited": True,
                "createdAt": 1,
                "updatedAt": 1,
                "messages": [],
            }
        )
    )
    return chat


def ports():
    with socket.socket() as daemon, socket.socket() as web:
        for sock in (daemon, web):
            sock.bind(("127.0.0.1", 0))

        return str(daemon.getsockname()[1]), str(web.getsockname()[1])


def launch(binary, home):
    # Take over the normal browser handoff without touching the desktop profile.
    opener = home / "xdg-open"
    opener.write_text('#!/bin/sh\nprintf "%s" "$1" > "$HOME/url"\n')
    opener.chmod(0o700)

    env = {
        "PATH": f"{home}:{os.environ['PATH']}",
        "HOME": str(home),
        "NODE_OPTIONS": "--import=" + Path(__file__).with_suffix(".mjs").as_uri(),
        "CODEBERG_DEMO_AGENT": "1",
        "CODEBERG_DEMO_DELAY_MS": "0",
    }
    daemon, web = ports()
    return subprocess.Popen(
        [
            binary,
            "run",
            "--repo",
            str(ROOT),
            "--home",
            str(home),
            "--no-vector",
            "--model",
            "demo:agent",
            "--port",
            daemon,
            "--web-port",
            web,
        ],
        env=env,
        stdout=sys.stderr,
        stdin=subprocess.DEVNULL,
    )


def browser_url(process, home):
    for _ in range(300):
        if process.poll() is not None:
            raise RuntimeError("launcher exited before browser handoff")

        marker = home / "url"
        if marker.exists() and marker.stat().st_size:
            return marker.read_text()

        time.sleep(0.05)

    raise TimeoutError("missing browser handoff")


def visit(page, url, events):
    page.on("request", lambda request: events.append(request))
    with page.expect_response(lambda r: r.url == url + "/api/sessions") as listing:
        page.goto(url, wait_until="domcontentloaded")

    row = page.get_by_text(TITLE, exact=True).first
    row.wait_for(state="visible")
    events.append("row-visible")

    response = listing.value
    assert response.request.headers["x-codeberg-project"] == PROJECT
    assert [item["id"] for item in response.json()] == ["seed"]

    # The first visit shows the release notes above the sidebar.
    page.get_by_role("dialog").wait_for()
    page.keyboard.press("Escape")
    with page.expect_response(
        lambda r: urlsplit(r.url).path == "/api/sessions/seed"
    ) as opened:
        row.click()

    assert opened.value.json()["title"] == TITLE
    events.append("chat-open")

    composer = page.locator("textarea:visible").first
    composer.fill("chunk")
    with page.expect_response(lambda r: r.url == url + "/api/chat") as answer:
        composer.press("Enter")

    response = answer.value
    assert response.ok and response.headers.get("x-codeberg-run")
    assert b'"text-delta"' in response.body()
    page.get_by_role("heading", name="Demo answer").wait_for()
    events.append("answer-visible")
    return response.headers["x-codeberg-run"]


def describe(event):
    if isinstance(event, str):
        return event

    path = urlsplit(event.url).path
    path = re.sub(r"^/api/(sessions|chat)/[^/]+(?=/|$)", r"/api/\1/:id", path)
    response = event.response()
    return f"{event.method} {path} {response.status if response else 'aborted'}"


def capture(binary, home, browser):
    chat = fixture(home)
    events = ["launch"]
    process = launch(binary, home)
    try:
        url = browser_url(process, home)
        events.append("web-ready")
        page = browser.new_page()
        run_id = visit(page, url, events)
        lines = [describe(event) for event in events.copy()]
        page.close()
    finally:
        process.terminate()
        code = process.wait(timeout=30)

    if code != 0:
        raise RuntimeError(f"launcher exited with {code}")

    lines.extend(["shutdown", f"exit {code}"])
    saved = json.loads(chat.read_text())
    assert saved["serverRunId"] == run_id and saved["respondedAt"]
    assert saved["messages"][-1]["role"] == "assistant"
    lines.append("answer-persisted")
    lines.extend(["", "Node dispatch order"])
    lines.extend((home / "node.trace").read_text().splitlines())
    return lines


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp, sync_playwright() as playwright:
        chromium = playwright.chromium.launch(executable_path=shutil.which("chromium"))
        print(*capture(sys.argv[1], Path(tmp), chromium), sep="\n")
        chromium.close()
