"""Check disabled capture, stale review rows and approved exports across projects."""

import hashlib
import json

from .runtime_api import events, read, request, running, submission
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT
from .runtime_projects import selected
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports
from .runtime_worker_trace import PRELOAD, workers

BASE = "/api/learning"
REPORT = "evaluation-" + "a" * 24


def candidate(folder, number, **changes):
    name = f"sft-{number:024x}"
    row = dict(
        id=name,
        kind="sft",
        state="candidate",
        extraction_version=0,
        extracted_at="2026-01-01T00:00:00.000Z",
        source_revision="obsolete",
        source_interaction_id="missing",
        query=f"example {number}",
        repositories=[],
        feedback=[],
        payload={"answer": "synthetic"},
        confidence="unverified",
        provenance="agent_inferred",
    )
    row.update(changes)
    (folder / f"{name}.json").write_text(json.dumps(row))
    return name


def review(url, ids):
    data = read(url, BASE + "/review")
    rows = data["candidates"]
    if {row["id"] for row in rows} != ids or any(
        row["state"] != "stale" for row in rows
    ):
        raise ValueError("stale review candidates were lost or promoted")
    if data["stats"]["ready"] or data["stats"]["total"] != len(ids):
        raise ValueError("review totals changed")


def seed_evaluation(root):
    events = root / "events"
    events.mkdir(parents=True)
    (root / "settings.json").write_text('{"enabled":false}')

    attempt = dict(attempt_id="synthetic", interaction_id="approved")
    event = dict(
        type="attempt_recorded", attempt=attempt, timestamp="2026-01-01T00:00:00.000Z"
    )
    (events / "2026-01-01.jsonl").write_text(json.dumps(event) + "\n")

    folder = root / "datasets" / "eval"
    folder.mkdir(parents=True)
    revision = hashlib.sha256(b'{"attempts":["synthetic"],"feedback":[]}').hexdigest()
    candidate(
        folder,
        100,
        state="eval",
        query="approved example",
        source_interaction_id="approved",
        source_revision=revision,
        extraction_version=2,
    )
    candidate(folder, 101, state="eval")

    reports = root / "evaluations" / "reports"
    reports.mkdir(parents=True)
    model = {"model": "demo:reviewer"}
    report = dict(
        id=REPORT,
        status="completed",
        updated_at=event["timestamp"],
        configuration={"candidate": model, "judge": model},
    )
    (reports / f"{REPORT}.json").write_text(json.dumps(report))


def replay(launcher, root, home, storage, owner):
    prepare(home, 1, 1)
    seed_evaluation(home / "projects" / OTHER / "learning")
    learning = home / "projects" / PROJECT / "learning"
    folder = learning / "datasets" / "candidates"
    folder.mkdir(parents=True)
    (learning / "settings.json").write_text('{"enabled":false}')
    ids = {candidate(folder, i) for i in range(63)}

    with running(launcher, root, home, preload=PRELOAD) as url:
        check_ports(url, launcher, web_owner=owner)
        if read(url, BASE + "/settings")["enabled"]:
            raise ValueError("disabled capture was not restored")
        with request(
            url, BASE + "/export?type=eval", headers=selected(OTHER)
        ) as response:
            rows = [json.loads(line) for line in response]
            if [row["query"] for row in rows] != ["approved example"]:
                raise ValueError("missing approved export or stale data included")

        reports = read(url, BASE + "/evaluations", headers=selected(OTHER))["reports"]
        detail = read(url, BASE + "/evaluations/" + REPORT, headers=selected(OTHER))
        if reports != [detail] or detail.get("self_graded") is not True:
            raise ValueError("saved evaluation lost its self-grading flag")

        initial = workers(home)
        review(url, ids)
        small = workers(home)
        ids.add(candidate(folder, 63))
        review(url, ids)
        large = workers(home)
        (folder / "partial.json").write_text("{")
        review(url, ids)

        if read(url, BASE + "/review", headers=selected(OTHER))["candidates"]:
            raise ValueError("another project saw review candidates")
        if read(url, BASE + "/evaluations") != {"reports": [], "jobs": []}:
            raise ValueError("unexpected evaluations")
        for kind in ("openai-chat", "eval"):
            with request(url, BASE + "/export?type=" + kind) as response:
                if response.read():
                    raise ValueError("export included stale candidates")

        with request(
            url, "/api/chat", method="POST", body=submission("disabled", "plain")
        ) as response:
            if "finish" not in [event["type"] for event in events(response)]:
                raise ValueError("demo turn failed")
        review(url, ids)

    if any(path.stat().st_size for path in (learning / "events").glob("*.jsonl")):
        raise ValueError("disabled capture persisted training events")
    return f"worker starts for 63 rows +{small-initial}, 64 rows +{large-small}"


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
