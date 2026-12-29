"""Exercise native directory requests with disposable Linux helpers."""

import json
import shlex
import sys
from contextlib import closing
from http.client import HTTPConnection
from urllib.parse import urlsplit

import psutil

from .runtime_api import read, request, running
from .runtime_session_cases import run_cases, until
from .runtime_startup import check_ports

OPEN = "/api/config/open-directory"
PICK = "/api/projects/pick-directory"
POST = {"method": "POST", "body": {}}


def executable(path, script):
    path.write_text("#!/bin/sh\n" + script + "\n")
    path.chmod(0o700)
    return path


def native_helpers(launcher, home):
    executable(
        home / "zenity",
        r"""
printf '%s\n' "$@" > "$HOME/arguments"
if test -f "$HOME/hold"; then
  echo $$ > "$HOME/picker"
  exec sleep 20
fi
if test -f "$HOME/cancel"; then exit 1; fi
printf '%s\n' "$HOME/selected folder"
""",
    )
    return executable(
        home / "launcher",
        f'export DISPLAY=:synthetic\nexec {shlex.quote(str(launcher))} "$@"',
    )


def open_config(url, home):
    marker = home / "opened"
    opener = home / "xdg-open"
    executable(opener, "exit 2")
    failed = read(url, OPEN, status=503, **POST)
    if failed["path"] != str(home) or not failed["message"]:
        raise ValueError("missing manual recovery path")

    executable(opener, """printf '%s' "$1" > "$HOME/opened" """)
    result = read(url, OPEN, method="POST", body={"path": str(home / "other")})
    if result != {"path": str(home)} or marker.read_text() != str(home):
        raise ValueError("opener used a caller-supplied path")


def cancel_picker(url, home):
    gate = home / "hold"
    gate.touch()
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=5)) as client:
        client.request(
            "POST", PICK, json.dumps({}), {"Content-Type": "application/json"}
        )
        marker = home / "picker"
        until(marker.exists, 5)
        pid = int(marker.read_text())
        with request(url, PICK, status=409, **POST):
            pass

    until(lambda: not psutil.pid_exists(pid), 4)
    gate.unlink()


def replay(launcher, root, home, storage, owner):
    if sys.platform != "linux":
        raise RuntimeError("Linux helper simulation only")
    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        with request(url, PICK, status=501, **POST):
            pass

    binary = native_helpers(launcher, home)
    target = home / "selected folder"
    target.mkdir()
    with running(binary, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        for path in (PICK, OPEN):
            with request(
                url,
                path,
                headers={"Origin": "https://invalid.example"},
                status=403,
                **POST,
            ):
                pass

        if (home / "arguments").exists() or (home / "url").read_text() != url:
            raise ValueError("cross-origin action launched a helper")

        open_config(url, home)
        cancel = home / "cancel"
        cancel.touch()
        if read(url, PICK, **POST) != {"cancelled": True}:
            raise ValueError("native cancellation lost")
        cancel.unlink()
        cancel_picker(url, home)

        picked = read(url, PICK, method="POST", body={"initialPath": str(target)})
        arguments = (home / "arguments").read_text().splitlines()
        if picked != {"path": str(target)} or arguments[-1] != f"--filename={target}/":
            raise ValueError("picker did not preserve the selected directory")


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
