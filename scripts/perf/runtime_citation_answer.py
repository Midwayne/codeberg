"""Measure and verify saved demo turns on a disposable citation fixture."""

import json
from time import perf_counter_ns

from .runtime_api import events, request, submission
from .runtime_contract import run_id
from .runtime_fixture import PROJECT
from .runtime_journey import verify_reply


def chat_path(home):
    return home / "projects" / PROJECT / "web-sessions" / "chat.json"


def answer(url, home, body=None, expected_count=2):
    first = None
    deltas = []
    submitted = perf_counter_ns()
    with request(
        url, "/api/chat", method="POST", body=body or submission("chat", "plain")
    ) as response:
        identifier = run_id(response)
        for event in events(response):
            if event["type"] == "text-delta" and event["delta"]:
                if first is None:
                    first = perf_counter_ns()
                deltas.append(event["delta"])

    text = verify_reply(chat_path(home), identifier, expected_count)
    if first is None or "".join(deltas) != text:
        raise ValueError("stream and saved demo answer differ")

    return submitted, first, perf_counter_ns()


def check_follow_up(before, after):
    if after["serverRunId"] == before["serverRunId"]:
        raise ValueError("second answer reused the first run")

    if after["messages"][:2] != before["messages"]:
        raise ValueError("first turn changed during follow-up")

    if after["messages"][2]["id"] != "question":
        raise ValueError("wrong follow-up question")


def follow_up(url, home):
    path = chat_path(home)
    before = json.loads(path.read_text())
    history = [message["id"] for message in before["messages"]]
    body = submission("chat", "plain follow-up")
    body["messages"][0]["id"] = "question"
    body.update(requestId="second", history=history + ["question"])

    submitted, first, saved = answer(url, home, body, expected_count=4)
    check_follow_up(before, json.loads(path.read_text()))

    return dict(repeat_text=first - submitted, repeat_saved=saved - submitted)
