"""Capture a synthetic Linux browser journey for R0-1. No timing claims."""

import json
import re
import shutil
import sys
import tempfile
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright

from runtime_fixture import PROJECT, TITLE, browser_url, fixture, launch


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
    process = launch(binary, home, preload=Path(__file__).with_suffix(".mjs"))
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
