"""Check simultaneous interactive and scheduled admissions with all tabs closed."""

import json
import time
from concurrent.futures import ThreadPoolExecutor
from urllib.request import Request, urlopen

from .runtime_fixture import PROJECT
from .runtime_processes import sample


def schedule(sessions, due, *, prompt="plain"):
    queue = sessions / ".schedules" / "queue.json"
    queue.parent.mkdir()
    job = {
        "id": "scheduled",
        "chatId": "seed",
        "sourceRunId": "fixture",
        "selection": {
            "key": "demo:agent",
            "model": "demo:agent",
            "effort": "provider-default",
            "contextWindow": 32000,
        },
        "status": "scheduled",
        "prompt": prompt,
        "createdAt": int(time.time() * 1000),
        "dueAt": due,
        "occurrence": 0,
    }
    queue.write_text(json.dumps([job]))
    return queue


def submit(url, chat):
    msg = {
        "id": "question",
        "role": "user",
        "parts": [{"type": "text", "text": "think"}],
    }
    payload = json.dumps({"id": chat, "messages": [msg]}).encode()
    headers = {"Content-Type": "application/json", "X-Codeberg-Project": PROJECT}
    with urlopen(
        Request(url + "/api/chat", data=payload, headers=headers), timeout=45
    ) as response:
        if b'"text-delta"' not in response.read():
            raise ValueError("missing interactive reply")


def overlap(runs, due):
    if len(runs) != 3 or not all(run["status"] == "completed" for run in runs):
        raise ValueError("expected three completed runs")

    interactive = [r for r in runs if r.get("requestId") != "scheduled-0"]
    if len(interactive) != 2:
        raise ValueError("expected exactly one scheduled admission")

    start = max(r["createdAt"] for r in interactive)
    end = min(r["finishedAt"] for r in interactive)
    if not start <= due < end:
        raise ValueError("job was not due during concurrent interactive runs")

    scheduled = next(r for r in runs if r.get("requestId") == "scheduled-0")
    return end - start, scheduled["createdAt"] - due


def busy(url, queue, tree, output):
    due = json.loads(queue.read_text())[0]["dueAt"]
    delay = (due - 1200) / 1000 - time.time()
    if delay < 0:
        raise ValueError("missed planned admission window")

    time.sleep(delay)
    with ThreadPoolExecutor(max_workers=2) as pool:
        tasks = [pool.submit(submit, url, chat) for chat in ("chat-1", "chat-2")]

        def done():
            return (
                all(task.done() for task in tasks)
                and json.loads(queue.read_text())[0]["status"] == "completed"
            )

        result = sample(tree, output, "busy", 45, 0.25, done)
        for task in tasks:
            task.result()
        if not done():
            raise ValueError("queue did not settle")

    directory = queue.parent.parent / ".runs"
    records = [json.loads(file.read_text()) for file in directory.glob("*/*/run.json")]
    result["overlap_ms"], result["late_ms"] = overlap(records, due)
    return result
