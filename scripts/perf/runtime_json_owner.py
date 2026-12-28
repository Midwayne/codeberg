"""Check recovery, edit serialization and cleanup at JSON publication."""

import argparse
import json
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, request, running
from .runtime_browse import OTHER
from .runtime_fixture import ROOT, message
from .runtime_pages import ITEM
from .runtime_projects import selected
from .runtime_row_recovery import interrupted
from .runtime_session_cleanup import CLEANUP, POLICY, blocked
from .runtime_startup import check_ports


def events(home):
    path = home / "writer.log"
    lines = path.read_text().splitlines() if path.exists() else []
    if len({line.split()[0] for line in lines}) > 1:
        raise ValueError("multiple JSON writers in one project")
    return [line.split()[1] for line in lines]


def wait_for_publication(home):
    for _ in range(200):
        if "waiting" in events(home):
            return
        time.sleep(0.01)
    raise ValueError("JSON publication bypassed the observed writer")


def overlap(home, url):
    hold = home / "hold-publication"
    hold.touch()
    with ThreadPoolExecutor(max_workers=2) as pool:
        try:
            pin = pool.submit(read, url, ITEM, method="PATCH", body={"pinned": True})
            wait_for_publication(home)
            archive = pool.submit(
                read, url, ITEM, method="PATCH", body={"archived": True}
            )
            blocked(url)
            read(
                url,
                ITEM,
                method="PATCH",
                body={"pinned": True},
                headers=selected(OTHER),
            )

            if archive.done() or events(home).count("waiting") != 1:
                raise ValueError("second write passed an unpublished pin")
        finally:
            hold.unlink()

        if pin.result() != {"ok": True} or archive.result() != {"ok": True}:
            raise ValueError("queued edit failed")


def replay(launcher, root, home, listener):
    store = interrupted(home)
    old = {
        "id": "old",
        "title": "Inactive",
        "createdAt": 1,
        "updatedAt": 1,
        "messages": [],
    }
    (store / "old.json").write_text(json.dumps(old))
    config = home / "config"
    config.write_text(f"CODEBERG_WEB_RUNTIME={listener}\n")
    preload = Path(__file__).with_suffix(".mjs")
    with running(launcher, root, home, preload=preload) as url:
        check_ports(
            url, launcher, web_owner="node" if listener == "node" else "codeberg-d"
        )
        read(url, ITEM, method="PATCH", body={"title": "Recovered"})
        if events(home) != ["published", "published"]:
            raise ValueError(f"expected recovery then rename: {events(home)}")

        overlap(home, url)
        record = read(url, ITEM)
        if (
            record["title"] != "Recovered"
            or not record["pinned"]
            or not record["archived"]
        ):
            raise ValueError("overlapping edit lost")
        if record["messages"] != [message(i) for i in range(3)]:
            raise ValueError("first edit missed journal recovery")

        result = read(url, CLEANUP, method="POST", body=POLICY)
        if result["deletedChatIds"] != ["old"]:
            raise ValueError("cleanup did not remove the unpinned fixture")

        with request(url, ITEM, method="DELETE", status=204):
            pass
        expected = [
            "published",
            "published",
            "waiting",
            "published",
            "published",
            "cleaned",
            "deleted",
        ]
        if events(home) != expected:
            raise ValueError(f"unexpected writer events: {events(home)}")

    config.write_text("CODEBERG_WEB_RUNTIME=node\n")
    with running(launcher, root, home) as url:
        if read(url, "/api/sessions"):
            raise ValueError("deleted chats reappeared on restart")

        with request(url, ITEM, status=404):
            pass
        if not read(url, ITEM, headers=selected(OTHER))["pinned"]:
            raise ValueError("unrelated edit was lost")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()
    for listener in ("node", "rust"):
        with TemporaryDirectory() as temp:
            replay(args.launcher.resolve(), args.root.resolve(), Path(temp), listener)
        print(listener, "passed")
