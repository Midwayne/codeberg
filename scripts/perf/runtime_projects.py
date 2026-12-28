"""Verify local project reads, catalog freshness and upgrade boundaries."""

import argparse
import os
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, request, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT, ROOT, browser_url, launch
from .runtime_matrix import prepare as prepare_store, verify_home
from .runtime_shell import application, paused_agent


def selected(key):
    return {"X-Codeberg-Project": key}


def selections(url):
    def tab(key):
        headers = selected(key)
        session = read(url, "/api/sessions/seed", headers=headers)
        health = read(url, "/api/project/status", headers=headers)
        return session["title"], health["repos"][0]["key"]

    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(tab, [PROJECT, OTHER]))

    if results != [("Synthetic row", "sample"), ("Independent", "other")]:
        raise ValueError("project selection changed across tabs")


def mutations(url, api, home):
    root = home / "extra"
    root.mkdir()
    body = {"root": str(root), "name": "New"}
    project = read(url, "/api/projects", method="POST", body=body, status=201)
    key = project["id"]
    route = "/api/projects/" + key
    renamed = read(url, route, method="PATCH", body={"name": "Renamed"})
    if renamed["name"] != "Renamed":
        raise ValueError("rename failed")

    if not read(url, "/api/project/retry", method="POST", headers=selected(key))["ok"]:
        raise ValueError("retry failed")

    read(url, route, method="DELETE", body={"mode": "index"})
    with request(url, "/api/project/status", status=404, headers=selected(key)):
        pass

    # A second client bypasses Node. The next forwarded selection must
    # reconcile its generation even without a browser catalog refresh.
    external = home / "external"
    external.mkdir()
    added = read(
        api, "/projects", method="POST", body={"root": str(external)}, status=201
    )
    headers = selected(added["id"]) | {"X-Codeberg-Catalog-Generation": "0"}
    if read(url, "/api/sessions", headers=headers) != []:
        raise ValueError("stale project selection")

    return added["id"]


def projects(launcher, root, home):
    prepare(home, 2, 1)
    with application(launcher, root, home, None) as (url, process):
        args = process.cmdline()
        api = "http://127.0.0.1:" + args[args.index("--port") + 1]
        selections(url)

        with paused_agent(process):
            if len(read(url, "/api/projects")["projects"]) != 2:
                raise ValueError("catalog depended on Node")
            if read(url, "/api/project/status")["repos"][0]["key"] != "sample":
                raise ValueError("status depended on Node")

        added = mutations(url, api, home)

    with running(launcher, root, home, demo=False) as url:
        ids = [entry["id"] for entry in read(url, "/api/projects")["projects"]]
        if ids != [PROJECT, OTHER, added]:
            raise ValueError("restart lost the catalog change")
        selections(url)


def migration(launcher, root, home):
    store = prepare_store("legacy", home, root, 1, 1)
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    lock = home / ".project-migration.lock"
    lock.write_text(str(os.getpid()))

    with (home / "launcher.log").open("wb") as log:
        process = launch(launcher, home, root=root, log=log, demo=False)
        try:
            port = process.args[process.args.index("--web-port") + 1]
            url = "http://127.0.0.1:" + port
            for _ in range(200):
                try:
                    read(url, "/api/projects")
                    break
                except OSError:
                    time.sleep(0.05)
            else:
                raise TimeoutError("project catalog unavailable during upgrade")

            time.sleep(1)
            if (home / "url").exists() or not (
                home / "web-sessions/seed.json"
            ).exists():
                raise ValueError("launcher bypassed the active migration lock")

            lock.unlink()
            browser_url(process, home)
            verify_home("legacy", home, store)
        finally:
            process.terminate()
            process.wait(timeout=30)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    for check in (projects, migration):
        with TemporaryDirectory() as directory:
            check(args.launcher.resolve(), args.root.resolve(), Path(directory))

    print("Project selections, mutations, restart and migration lock passed")


if __name__ == "__main__":
    main()
