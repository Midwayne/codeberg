"""Observe the real UI and verify both replies against the JSON store."""

import json
import math
import time
from contextlib import contextmanager
from pathlib import Path

from .runtime_peak import monitor
from .runtime_fixture import PROJECT, TITLE, browser_url, fixture, launch


def open_chat(page, url, count, verify=None):
    with page.expect_response(lambda r: r.url == url + "/api/sessions") as listing:
        page.goto(url, wait_until="domcontentloaded")

    row = page.get_by_title(TITLE, exact=True)
    row.wait_for(state="visible")
    page.wait_for_function("window.runtimeMarks.row > 0")

    response = listing.value
    sessions = response.json()
    if response.request.headers.get("x-codeberg-project") != PROJECT:
        raise ValueError("unexpected selected project")
    if len(sessions) != count or sessions[0]["id"] != "seed":
        raise ValueError("wrong sidebar count or order")

    page.get_by_role("dialog").wait_for()
    page.keyboard.press("Escape")
    with page.expect_response("**/api/sessions/seed*") as opened:
        row.click()

    record = opened.value.json()
    if record["title"] != TITLE:
        raise ValueError("wrong chat opened")

    if verify:
        verify(record)

    page.locator('#chat-sidebar button[aria-current="true"]').wait_for()
    marks = page.evaluate("window.runtimeMarks.startup()")
    if not all(value is not None and math.isfinite(value) for value in marks.values()):
        raise ValueError("missing browser milestone")

    return marks


def verify_reply(chat, run_id, expected_count):
    saved = json.loads(chat.read_text())
    if saved.get("serverRunId") != run_id or not saved.get("respondedAt"):
        raise ValueError("run was not saved")

    messages = saved["messages"]
    if len(messages) != expected_count or messages[-1]["role"] != "assistant":
        raise ValueError("incorrect persisted conversation")

    text = "".join(
        part["text"] for part in messages[-1]["parts"] if part["type"] == "text"
    )
    if not text:
        raise ValueError("assistant text missing")

    return text


def streamed_text(body):
    events = (
        json.loads(line[6:])
        for line in body.splitlines()
        if line.startswith(b"data: {")
    )
    return "".join(event["delta"] for event in events if event["type"] == "text-delta")


def answer(page, url, chat, expected_count):
    composer = page.locator("textarea:visible").first
    composer.fill("chunk")
    with page.expect_response(url + "/api/chat") as pending:
        composer.press("Enter")

    response = pending.value
    run_id = response.headers.get("x-codeberg-run")
    if not response.ok or not run_id:
        raise ValueError("chat stream failed")

    body = response.body()
    saved = verify_reply(chat, run_id, expected_count)
    complete = page.evaluate("performance.now()")
    if streamed_text(body) != saved:
        raise ValueError("stream and saved answer differ")

    page.wait_for_function("window.runtimeMarks.turns.at(-1)?.token > 0")
    turn = page.evaluate("window.runtimeMarks.turns.at(-1)")
    if not turn["submit"] <= turn["headers"] <= turn["token"] <= complete:
        raise ValueError("inconsistent stream milestones")

    turn["saved"] = complete
    return run_id, turn


def navigation_offset(page, elapsed):
    # Align browser timestamps to the midpoint of a driver round trip.
    before = elapsed()
    now = page.evaluate("performance.now()")
    return (before + elapsed()) / 2 - now


def measure(page, url, chat, chats, inputs, elapsed):
    marks = open_chat(page, url, chats)
    first_id, first = answer(page, url, chat, inputs + 2)
    last_id, warm = answer(page, url, chat, inputs + 4)
    if first_id == last_id:
        raise ValueError("second turn reused the first run")

    offset = navigation_offset(page, elapsed)
    times = {key: value + offset for key, value in marks.items()}
    times["launch_to_token"] = offset + first["token"]

    for label, turn in (("first", first), ("warm", warm)):
        for event in ("headers", "token", "saved"):
            times[f"{label}_{event}"] = turn[event] - turn["submit"]

    return last_id, times


@contextmanager
def launched_page(browser, binary, root, home, memory=None):
    page = browser.new_page()
    page.add_init_script(path=Path(__file__).with_name("runtime_marks.js"))
    log = home / "launcher.log"
    times = {}

    def elapsed():
        return (time.monotonic_ns() - start) / 1_000_000

    def check_ready():
        if "healthy_proxy" not in times and b"Ready at " in log.read_bytes():
            times["healthy_proxy"] = elapsed()

    with log.open("wb") as output:
        start = time.monotonic_ns()
        process = launch(binary, home, root=root, log=output)
        try:
            with monitor(process.pid, memory):
                url = browser_url(process, home, check_ready)
                times["handoff"] = elapsed()
                yield page, url, elapsed, times
        finally:
            process.terminate()
            status = process.wait(timeout=30)
            page.close()

    if status or "healthy_proxy" not in times:
        raise ValueError("launcher lifecycle failed")


def trial(browser, binary, root, home, chats, inputs):
    chat = fixture(home, chats, inputs)
    with launched_page(browser, binary, root, home) as (page, url, elapsed, times):
        last_id, observed = measure(page, url, chat, chats, inputs, elapsed)
        times.update(observed)

    verify_reply(chat, last_id, inputs + 4)
    return {key: round(value, 2) for key, value in times.items()}
