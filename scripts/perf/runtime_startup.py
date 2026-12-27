"""Check launcher selection with disposable installations and project stores."""

import argparse
import os
import shlex
import shutil
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch
from urllib.parse import urlsplit

import psutil

from .runtime_api import read, running, request
from .runtime_fixture import ROOT, launch
from .runtime_matrix import prepare, verify_home


def installation(binary, root, directory, probe):
    launcher = directory / "bin/codeberg"
    launcher.parent.mkdir()
    shutil.copy2(binary, launcher)

    payload = directory / "libexec"
    payload.mkdir()
    (payload / "agent").symlink_to(root / "agent", target_is_directory=True)
    daemon = payload / "core/build/bin/codeberg-d"
    daemon.parent.mkdir(parents=True)
    real = shlex.quote(str(root / "target/release/codeberg-d"))

    daemon.write_text(f"""#!/bin/sh
case "$1" in
  --capabilities) {probe} ;;
  --agent-worker) touch "$HOME/unexpected-worker"; exit 1 ;;
  *) exec {real} "$@" ;;
esac
""")
    daemon.chmod(0o700)
    return launcher


def check_ports(url, launcher, web_owner="node"):
    processes = [p for p in psutil.Process().children() if p.exe() == str(launcher)]
    (parent,) = processes
    args = parent.cmdline()
    daemon = int(args[args.index("--port") + 1])
    web = urlsplit(url).port
    expected = {daemon: ["codeberg-d"], web: [web_owner]}
    owners = {daemon: [], web: []}

    for process in [parent, *parent.children()]:
        try:
            if process.status() == psutil.STATUS_ZOMBIE:
                continue

            for connection in process.net_connections(kind="tcp"):
                port = connection.laddr.port
                if connection.status == psutil.CONN_LISTEN and port in owners:
                    owners[port].append(Path(process.exe()).name)
        except psutil.NoSuchProcess:
            continue

    if owners != expected:
        raise ValueError(f"unexpected listener owners {owners}")


def missing_node(launcher, root, home):
    path = home / "empty"
    path.mkdir()

    with patch.dict(os.environ, PATH=str(path)), (home / "log").open("wb") as log:
        process = launch(launcher, home, root=root, log=log)
        try:
            status = process.wait(timeout=10)
        finally:
            process.terminate()
            process.wait(timeout=10)

    if not status or b"node not found" not in (home / "log").read_bytes().lower():
        raise ValueError("missing Node should fail before startup")


def scenario(launcher, root, home, storage, disabled, error):
    store = prepare(storage, home, root, 1, 1)
    with running(launcher, root, home, worker_off=disabled) as url:
        check_ports(url, launcher)
        if error:
            with request(url, "/api/sessions", status=503) as response:
                text = response.read().decode()
                if error.lower() not in text.lower() or "private-output" in text:
                    raise ValueError("missing or unsafe recovery message")
        elif read(url, "/api/sessions/seed")["id"] != "seed":
            raise ValueError("failed to read JSON without worker")

    if (home / "unexpected-worker").exists():
        raise ValueError("worker started without a valid handshake")

    verify_home(storage, home, store)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()
    root = args.root.resolve()
    older = """echo '{"backend":"rust"}'"""
    failed = "echo private-output >&2; exit 1"

    for probe, storage, disabled, error in [
        (older, None, False, None),
        (older, "json", True, None),
        (older, "sqlite", True, "Export"),
        (older, "sqlite", False, "update codeberg-d"),
        (failed, "sqlite", False, "update codeberg-d"),
    ]:
        with TemporaryDirectory() as package, TemporaryDirectory() as directory:
            launcher = installation(args.launcher, root, Path(package), probe)
            home = Path(directory)
            if storage:
                scenario(launcher, root, home, storage, disabled, error)
            else:
                missing_node(launcher, root, home)

    print("Launcher selection and rollback passed")


if __name__ == "__main__":
    main()
