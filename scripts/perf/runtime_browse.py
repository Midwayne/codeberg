"""Timed same-origin browser API actions with project isolation checks."""

import json
from pathlib import Path
from statistics import median

from .runtime_fixture import PROJECT, TITLE, fixture
from .runtime_load import concurrent_search, io_counts, stack, start_indexing

OTHER = "p-0000000000000002"


def prepare(home, chats, inputs):
    first = fixture(home, chats, inputs)
    (home / "sample" / "lib.rs").write_text("pub fn chunk() -> usize { 1 }\n")
    root = home / "other"
    root.mkdir()
    (root / "other.py").write_text("other = 2\n")

    catalog = home / "projects.json"
    data = json.loads(catalog.read_text())
    data["projects"].append(
        {
            "id": OTHER,
            "name": "Other",
            "directory": str(root),
            "roots": [{"key": "other", "root": str(root)}],
        }
    )
    catalog.write_text(json.dumps(data))

    other = home / "projects" / OTHER / first.parent.name / first.name
    other.parent.mkdir(parents=True)
    record = json.loads(first.read_text())
    record.update(title="Independent", messages=[])
    other.write_text(json.dumps(record))
    return first, other


def validate_load(states, searches):
    if len(states) < 2 or not all(states) or not searches:
        raise ValueError("indexing or concurrent search did not cover the journey")


def exercise(page, daemon, inputs, chats, row):
    def request(name, path, method="GET", body=None, project=PROJECT):
        state = daemon.health() or {}
        row["indexing"].append(state.get("indexing", False))
        result = page.evaluate(
            "args => window.measureRequest(args)",
            dict(path=path, method=method, body=body, project=project),
        )
        row["ms"][name] = result["elapsed"]
        row["bytes"][name] = result["bytes"]
        return result["data"]

    def check(condition, operation):
        if not condition:
            raise ValueError(f"unexpected {operation} result")

    item = "/api/sessions/seed"
    listing = request("list", "/api/sessions")
    ids = ["seed"] + [f"chat-{i}" for i in range(1, chats)]
    check([s["id"] for s in listing] == ids, "list order")
    opened = request("open", item)
    check(opened["title"] == TITLE and len(opened["messages"]) == inputs, "open")
    page_data = request("page", item + "?offset=1&limit=3")
    check(page_data["messages"] == opened["messages"][1:4], "page")
    hits = request("search", "/api/chat-search?q=Synthetic%20row")
    check([hit["id"] for hit in hits] == ["seed"], "search")

    for action, field, value in (
        ("rename", "title", "Renamed"),
        ("pin", "pinned", True),
        ("archive", "archived", True),
    ):
        request(action, item, "PATCH", {field: value})
        current = request(f"verify_{action}", item)
        check(
            current.get(field) == value and current["messages"] == opened["messages"],
            action,
        )

    sibling = request("switch", item, project=OTHER)
    check(sibling["title"] == "Independent" and not sibling["messages"], "switch")
    original = request("return", item)
    check(
        original["title"] == "Renamed" and original["pinned"] and original["archived"],
        "return",
    )
    request("delete", item, "DELETE")
    remaining = request("after_delete", "/api/sessions")
    check([s["id"] for s in remaining] == ids[1:], "delete")
    row["indexing"].append((daemon.health() or {}).get("indexing", False))


def browse(browser, root, home, chats, inputs):
    first, other = prepare(home, chats, inputs)
    expected = other.read_bytes()
    row = {"ms": {}, "bytes": {}, "indexing": [], "search_ms": []}
    with stack(root, home) as (daemon, web, url):
        page = browser.new_page()
        try:
            page.goto(url + "/api/projects")
            page.add_script_tag(
                path=str(Path(__file__).with_name("runtime_request.js"))
            )
            start_indexing(daemon)
            processes = {"web": web, "daemon": daemon.process}
            before = {key: io_counts(proc) for key, proc in processes.items()}
            with concurrent_search(daemon, row["search_ms"]):
                exercise(page, daemon, inputs, chats, row)

            row["io"] = {
                key: {k: v - before[key][k] for k, v in io_counts(proc).items()}
                for key, proc in processes.items()
            }
        finally:
            page.close()

    validate_load(row["indexing"], row["search_ms"])
    if first.exists() or other.read_bytes() != expected:
        raise ValueError("cross-project mutation or failed deletion")
    row["ms"]["concurrent_search"] = median(row["search_ms"])
    return row
