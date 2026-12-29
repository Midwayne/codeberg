"""Check MCP scope, edits and watcher counts without starting a tool."""

import json
from pathlib import Path

import psutil

from .runtime_api import read, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT
from .runtime_projects import selected
from .runtime_session_cases import run_cases, until
from .runtime_startup import check_ports


def configure(directory, **servers):
    directory.mkdir(parents=True, exist_ok=True)
    config = directory / "mcp.json"
    config.write_text(json.dumps({"mcpServers": servers}))
    return config


def watches():
    if not Path("/proc/self/fdinfo").is_dir():
        raise RuntimeError("watch accounting requires Linux procfs")

    result = {}
    for process in psutil.Process().children(recursive=True):
        folder = Path("/proc") / str(process.pid) / "fdinfo"
        if not folder.is_dir():
            continue

        count = 0
        for info in folder.iterdir():
            try:
                count += info.read_text().count("inotify wd:")
            except FileNotFoundError:
                continue

        if count:
            result[process.pid] = count

    return result


def replay(launcher, root, home, storage, owner):
    prepare(home, 1, 1)
    repo_dir = home / "sample" / ".cursor"
    repo_dir.mkdir()

    tool = home / "unused"
    tool.write_text('#!/bin/sh\ntouch "$HOME/started"\n')
    tool.chmod(0o700)
    command = {"command": str(tool)}
    configure(home, shared=command)
    project = home / "projects" / PROJECT
    config = configure(project, shared={"type": "invalid"})

    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)

        def listing(key, scope, kind="stdio", enabled=True, warning=False):
            data = read(url, "/api/extensions", headers=selected(key))
            expected = dict(name="shared", kind=kind, enabled=enabled, scope=scope)
            if data["mcps"] != [expected] or bool(data["warnings"]) != warning:
                raise ValueError(f"expected {expected}, got {data}")

        listing(PROJECT, "global", warning=True)
        listing(OTHER, "global")

        configure(project, shared={"url": "http://127.0.0.1:1/mcp"})
        listing(PROJECT, "project", "http")

        configure(project, shared={"disabled": True})
        listing(PROJECT, "global")

        config.unlink()
        (project / "mcp-disabled.json").write_text('{"disabled":["shared"]}')
        listing(PROJECT, "global", enabled=False)

        repo = configure(repo_dir, shared=command)
        listing(PROJECT, "repository", enabled=False)
        repo.unlink()
        listing(OTHER, "global")
        # Let the daemon register the pre-existing root and its subdirectory.
        until(lambda: sum(watches().values()) >= 2)
        before = watches()

        for _ in range(10):
            listing(OTHER, "global")
            listing(PROJECT, "global", enabled=False)

        after = watches()
        if after != before:
            raise ValueError(f"watch count changed across reads: {before} -> {after}")

    if (home / "started").exists():
        raise ValueError("settings started a configured tool")
    return f"{sum(before.values())} persistent watches"


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
