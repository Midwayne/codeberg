"""Build disposable storage variants and measure through interactive history open."""

import hashlib
import json
import os
import subprocess

from .runtime_fixture import PROJECT, fixture
from .runtime_journey import launched_page, navigation_offset, open_chat

SCENARIOS = (
    "empty",
    "legacy",
    "warm",
    "sqlite",
    "catalog",
    "attachment",
    "corrupt",
    "json",
    "evict",
)
PAYLOAD = "data:text/plain;base64," + "YWFh" * 262144


def sqlite_store(root, home, store):
    original = home / "original"
    store.rename(original)
    convert_store(root, home, "sqlite", original, store)


def convert_store(root, home, storage, source, destination):
    subprocess.run(
        ["node", root / "agent/dist/migrate.js", storage, source, destination],
        env={
            "PATH": os.environ["PATH"],
            "HOME": str(home),
            "CODEBERG_AGENT_WORKER": str(root / "target/release/codeberg-d"),
        },
        check=True,
        stdout=subprocess.DEVNULL,
        timeout=600,
    )


def add_attachment(store):
    path = store / "seed.json"
    record = json.loads(path.read_text())
    digest = hashlib.sha256(PAYLOAD.encode()).hexdigest()
    folder = store / ".blobs" / "seed"
    folder.mkdir(parents=True)
    (folder / f"{digest}.txt").write_text(PAYLOAD)
    record["messages"][0]["parts"].append(
        {
            "type": "file",
            "filename": "sample.txt",
            "mediaType": "text/plain",
            "url": {"$codebergBlob": digest},
        }
    )
    path.write_text(json.dumps(record))


def populate_catalog(home, catalog, count):
    for index in range(2, count + 1):
        key = f"p-{index:016x}"
        directory = home / key
        directory.mkdir()
        catalog["projects"].append(
            {
                "id": key,
                "name": f"Sample {index}",
                "directory": str(directory),
                "roots": [{"key": key, "root": str(directory)}],
            }
        )


def prepare(scenario, home, root, chats, inputs, projects=10000):
    if scenario == "empty":
        return None

    store = fixture(home, chats, inputs).parent
    path = home / "projects.json"
    catalog = json.loads(path.read_text())

    if scenario == "legacy":
        catalog["legacyId"] = PROJECT
        store.rename(home / "web-sessions")
    elif scenario == "sqlite":
        sqlite_store(root, home, store)
    elif scenario == "catalog":
        populate_catalog(home, catalog, projects)
    elif scenario == "attachment":
        add_attachment(store)
    elif scenario == "corrupt":
        (store / "broken.json").write_text("{")
    elif scenario == "evict":
        # Advise only the synthetic files. Never drop host-wide caches.
        for file in store.glob("*.json"):
            with file.open("rb") as stream:
                os.fsync(stream.fileno())
                os.posix_fadvise(stream.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)

    path.write_text(json.dumps(catalog))
    return store


def verify_home(scenario, home, store):
    if scenario == "legacy":
        marker = home / "projects-migrated.json"
        if (home / "web-sessions").exists() or not (store / "seed.json").exists():
            raise ValueError("legacy move incomplete")
        if json.loads(marker.read_text())["projectId"] != PROJECT:
            raise ValueError("wrong migration target")
    elif scenario == "sqlite":
        if not (store / "sessions.sqlite").exists() or any(store.glob("*.json")):
            raise ValueError("expected a SQLite-only store")
    elif scenario == "corrupt" and (store / "broken.json").read_text() != "{":
        raise ValueError("damaged source was overwritten")


def empty(page, url):
    with page.expect_response(url + "/api/projects") as catalog:
        page.goto(url, wait_until="domcontentloaded")

    if catalog.value.json()["projects"]:
        raise ValueError("unexpected project in empty home")

    page.locator("[data-add-project]").click()
    page.get_by_role("dialog").wait_for()
    return {"add_dialog": page.evaluate("performance.now()")}


def history(browser, binary, root, home, chats, inputs, scenario, memory=None):
    store = prepare(scenario, home, root, chats, inputs)

    def verify(record):
        if len(record["messages"]) != inputs:
            raise ValueError("history length mismatch")
        if (
            scenario == "attachment"
            and record["messages"][0]["parts"][-1]["url"] != PAYLOAD
        ):
            raise ValueError("attachment was not restored")

    if scenario == "warm":
        with launched_page(browser, binary, root, home) as (page, url, _, _):
            open_chat(page, url, chats, verify)
        (home / "url").unlink()

    with launched_page(browser, binary, root, home, memory) as (
        page,
        url,
        elapsed,
        times,
    ):
        marks = (
            empty(page, url)
            if scenario == "empty"
            else open_chat(page, url, chats, verify)
        )
        offset = navigation_offset(page, elapsed)
        times.update({name: value + offset for name, value in marks.items()})

    verify_home(scenario, home, store)
    return {name: round(ms, 2) for name, ms in times.items()}
