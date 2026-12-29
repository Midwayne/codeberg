"""Replay a shared synthetic usage ledger across projects, pages and restart."""

import csv
import json
from datetime import datetime, timezone
from io import StringIO
from urllib.parse import urlencode

from .runtime_api import read, request, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT
from .runtime_projects import selected
from .runtime_session_cases import run_cases
from .runtime_session_rollback import contents
from .runtime_startup import check_ports

ROUTE = "/api/settings/usage"
KINDS = ("chat", "learning", "decisions", "browser")
WINDOW = {"start": "2024-02-29", "end": "2024-03-02"}


def row(index, date):
    timestamp = datetime.fromisoformat(date).replace(tzinfo=timezone.utc)
    return {
        "id": str(index),
        "timestamp": int(timestamp.timestamp() * 1000),
        "model": ("alpha", "Beta", "Å", "é", "e\u0301", "ß", "BETA")[index % 7],
        "key": "demo",
        "kind": KINDS[index % 4],
        "project": (PROJECT, OTHER)[index % 2],
        "projectName": ("=sample", 'other, "project"')[index % 2],
        "inputTokens": None if index % 3 == 0 else 10,
        "outputTokens": 4,
        "cacheReadTokens": None if index % 2 else 2,
        "cacheWriteTokens": 1,
        "costUsd": None if index % 5 == 0 else 0.125,
    }


def ledger(home):
    prepare(home, 1, 1)
    directory = home / "usage"
    directory.mkdir()
    leap = [row(i, "2024-02-29") for i in range(14)]
    march = [row(i, "2024-03-01T23:59:59.999") for i in range(14, 28)]
    for month, rows in (
        ("02", [row(28, "2024-02-28T23:59:59.999"), *leap]),
        ("03", [*march, row(29, "2024-03-02")]),
    ):
        path = directory / f"2024-{month}.jsonl"
        path.write_text("\n".join(map(json.dumps, rows)))

    return march + leap


def check_report(report, rows, page):
    start = (page - 1) * 25
    if report["records"] != rows[start : start + 25]:
        raise ValueError("usage order, scope or page changed")

    if report["page"] != page or report["pageSize"] != 25 or report["failedWrites"]:
        raise ValueError("wrong page metadata or accounting health")

    total = report["totals"]
    if total["requests"] != len(rows) or total["costUsd"] != sum(
        row["costUsd"] or 0 for row in rows
    ):
        raise ValueError("usage totals changed")

    if total["unpricedRequests"] != sum(row["costUsd"] is None for row in rows):
        raise ValueError("missing price treated as free")

    if total["unreportedRequests"] != sum(r["inputTokens"] is None for r in rows):
        raise ValueError("unreported tokens counted as reported")

    if total["unreportedCacheRequests"] != sum(
        r["cacheReadTokens"] is None for r in rows
    ):
        raise ValueError("missing cache usage counted as reported")

    for group in ("kinds", "models", "daily"):
        buckets = report[group]
        if group == "kinds":
            buckets = buckets.values()
        if sum(bucket["requests"] for bucket in buckets) != len(rows):
            raise ValueError(f"unbalanced {group} totals")


def check_export(url, rows, project):
    query = urlencode(dict(WINDOW, format="csv", page=2))
    with request(url, f"{ROUTE}?{query}", headers=selected(project)) as response:
        exported = list(csv.reader(StringIO(response.read().decode())))

    header, *data = exported
    if len(header) != 9 or len(data) != len(rows):
        raise ValueError("export was paginated or lost columns")

    for record, fields in zip(rows, data, strict=True):
        name = record["projectName"]
        safe = "'" + name if name.startswith("=") else name
        if fields[1:4] != [safe, record["kind"], record["model"]]:
            raise ValueError("export changed order, project escaping or model")


def reports(url, rows, project):
    results = {}
    pages = [("all", page) for page in range(1, 4)]
    pages.extend((kind, 1) for kind in KINDS)
    for kind, page in pages:
        query = urlencode(dict(WINDOW, kind=kind, page=page))
        report = read(url, f"{ROUTE}?{query}", headers=selected(project))
        expected = [r for r in rows if kind == "all" or r["kind"] == kind]
        check_report(report, expected, page)
        results[kind, page] = report

    check_export(url, rows, project)
    for invalid in ("start=2023-02-29", "page=0", "start=2023-01-01&end=2024-02-29"):
        with request(url, f"{ROUTE}?{invalid}", status=400):
            pass
    return results


def replay(launcher, root, home, storage, owner):
    rows = ledger(home)
    before = contents(home / "usage")
    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        original = reports(url, rows, PROJECT)

    with running(launcher, root, home) as url:
        if reports(url, rows, OTHER) != original:
            raise ValueError("usage changed across project and process restart")

    if contents(home / "usage") != before:
        raise ValueError("reading usage changed the ledger")

    return original


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
