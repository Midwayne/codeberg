"""Exercise real model saves, concurrent partial updates and recovery on fresh homes."""

import argparse
import json
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Event

from .runtime_api import read, request, running
from .runtime_fixture import ROOT, fixture
from .runtime_model_cases import MODELS
from .runtime_setup import MARKER

CHAT = {"key": "openai:sample", "effort": "low"}
ALIAS = {"key": "openai:alias", "effort": "high"}
BASE = {"chat": CHAT, "learning": ALIAS}
ROUTE = "/api/models"


def save(url, changes):
    return read(url, ROUTE, method="PUT", body=BASE | changes)


def watch(path, done):
    count = 0
    while not done.wait(0.001):
        document = json.loads(path.read_bytes())
        if document.get("extension") != MARKER:
            raise ValueError("reader observed a partial or overwritten document")
        count += 1
    return count


def concurrent(url, path):
    roles = {
        "summary": ALIAS,
        "judge": {"enabled": False, "model": ALIAS},
        "subagents": {"enabled": True, "model": CHAT},
        "decisions": None,
    }

    done = Event()
    with ThreadPoolExecutor(max_workers=5) as pool:
        observer = pool.submit(watch, path, done)
        try:
            changes = [{key: value} for key, value in roles.items()]
            list(pool.map(lambda change: save(url, change), changes))
        finally:
            done.set()

        if not observer.result():
            raise ValueError("no concurrent file samples")

    result = read(url, ROUTE)
    if any(result[key] != value for key, value in (BASE | roles).items()):
        raise ValueError("a partial save erased another role")
    if MARKER in json.dumps(result):
        raise ValueError("private fields returned")
    return result


def rejected(url, path, status, body):
    before = path.read_bytes()
    with request(url, ROUTE, method="PUT", body=body, status=status) as response:
        if MARKER.encode() in response.read():
            raise ValueError("private fields returned in failure")
    if path.read_bytes() != before:
        raise ValueError("rejected save changed the document")


def replay(binary, root, home, mode):
    fixture(home)
    config = home / "config"
    credentials = f"OPENAI_API_KEY={MARKER}\n"
    config.write_text(credentials + f"CODEBERG_WEB_RUNTIME={mode}\n")
    (home / "models.yml").write_text(MODELS)
    path = home / "model-settings.json"
    path.write_text(json.dumps({"extension": MARKER, "chat": {"extra": 1}}))

    with running(binary, root, home, demo=False) as url:
        rejected(url, path, 400, BASE | {"chat": {**CHAT, "effort": "high"}})
        result = concurrent(url, path)
        saved = json.loads(path.read_bytes())
        if saved["chat"].get("extra") != 1 or path.stat().st_mode & 0o077:
            raise ValueError("extension or file permissions changed")

        path.write_text(MARKER)
        rejected(url, path, 500, BASE)
        path.write_text(json.dumps(saved))
        repaired = save(url, {"summary": None, "extension": "ignored"})
        if (
            repaired["summary"] is not None
            or json.loads(path.read_bytes())["extension"] != MARKER
        ):
            raise ValueError("repair or explicit reset failed")

    config.write_text(credentials + "CODEBERG_WEB_RUNTIME=node\n")
    with running(binary, root, home, demo=False) as url:
        if read(url, ROUTE) != repaired:
            raise ValueError("model choices changed on restart")

    return result, repaired, json.loads(path.read_bytes())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    results = []
    for mode in ("node", "rust"):
        with TemporaryDirectory() as home:
            results.append(
                replay(args.launcher.resolve(), args.root.resolve(), Path(home), mode)
            )
    if results[0] != results[1]:
        raise ValueError("direct and Rust-fronted model saves diverged")

    print("Concurrent saves, rejected writes, repair and Node restart matched")


if __name__ == "__main__":
    main()
